//! Plugins: operator middleware compiled into a giggleagent
//! (docs/design/plugins.md). Modeled on pi's hooks: the agent core's
//! `prepare_request`, `before_tool_call` and `after_tool_call`
//! ([`AgentHooks`]), plus `on_event` notifications for every [`AgentEvent`]
//! (pi's extension events such as `agent_start` and `tool_execution_end`).
//!
//! A plugin crate depends on `giggle-harness` and exports
//! `pub fn plugin() -> Result<Arc<dyn Plugin>, String>`, reading its own
//! configuration from environment variables; an `Err` stops the giggleagent
//! at startup.

use giggle_core::{
    AfterToolCallResult, AgentEvent, AgentHooks, AgentToolResult, BeforeToolCallResult, BoxFuture,
    PrepareRequestContext, ToolCallContext,
};
use giggle_inference::Context;
use std::sync::Arc;

/// A plugin. Every hook defaults to "no change".
pub trait Plugin: Send + Sync {
    /// The plugin's name, as listed in the manifest's `plugins`.
    fn name(&self) -> &str;

    /// Every event of every run, before the UX adapter sees it. Notification
    /// only.
    fn on_event(&self, _event: AgentEvent) -> BoxFuture<()> {
        Box::pin(async {})
    }

    /// See [`AgentHooks::prepare_request`].
    fn prepare_request(&self, _ctx: PrepareRequestContext) -> BoxFuture<Option<Context>> {
        Box::pin(async { None })
    }

    /// See [`AgentHooks::before_tool_call`].
    fn before_tool_call(&self, _ctx: ToolCallContext) -> BoxFuture<Option<BeforeToolCallResult>> {
        Box::pin(async { None })
    }

    /// See [`AgentHooks::after_tool_call`].
    fn after_tool_call(
        &self,
        _ctx: ToolCallContext,
        _result: AgentToolResult,
    ) -> BoxFuture<Option<AfterToolCallResult>> {
        Box::pin(async { None })
    }
}

/// The giggleagent's plugins in manifest order, composed into one set of
/// [`AgentHooks`] the way pi composes extensions (load order):
///
/// - `prepare_request` and `after_tool_call` chain: each plugin sees the
///   latest context or result;
/// - `before_tool_call`: the first block wins and later plugins aren't asked;
/// - `on_event`: each plugin in order, awaited.
#[derive(Clone, Default)]
pub struct PluginChain {
    plugins: Arc<Vec<Arc<dyn Plugin>>>,
}

impl PluginChain {
    pub fn new(plugins: Vec<Arc<dyn Plugin>>) -> Self {
        Self {
            plugins: Arc::new(plugins),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.plugins.is_empty()
    }

    pub fn names(&self) -> Vec<&str> {
        self.plugins.iter().map(|p| p.name()).collect()
    }

    /// Deliver one event to every plugin, in order.
    pub fn notify(&self, event: &AgentEvent) -> BoxFuture<()> {
        let plugins = self.plugins.clone();
        let event = event.clone();
        Box::pin(async move {
            for plugin in plugins.iter() {
                plugin.on_event(event.clone()).await;
            }
        })
    }
}

impl AgentHooks for PluginChain {
    fn prepare_request(&self, ctx: PrepareRequestContext) -> BoxFuture<Option<Context>> {
        let plugins = self.plugins.clone();
        Box::pin(async move {
            let turn = ctx.turn;
            let mut context = ctx.context;
            let mut changed = false;
            for plugin in plugins.iter() {
                let ctx = PrepareRequestContext {
                    turn,
                    context: context.clone(),
                };
                if let Some(replaced) = plugin.prepare_request(ctx).await {
                    context = replaced;
                    changed = true;
                }
            }
            changed.then_some(context)
        })
    }

    fn before_tool_call(&self, ctx: ToolCallContext) -> BoxFuture<Option<BeforeToolCallResult>> {
        let plugins = self.plugins.clone();
        Box::pin(async move {
            for plugin in plugins.iter() {
                if let Some(decision) = plugin.before_tool_call(ctx.clone()).await
                    && decision.block
                {
                    return Some(decision);
                }
            }
            None
        })
    }

    fn after_tool_call(
        &self,
        ctx: ToolCallContext,
        result: AgentToolResult,
    ) -> BoxFuture<Option<AfterToolCallResult>> {
        let plugins = self.plugins.clone();
        Box::pin(async move {
            let mut current = result;
            let mut changed = false;
            for plugin in plugins.iter() {
                if let Some(patch) = plugin.after_tool_call(ctx.clone(), current.clone()).await {
                    current = patch.apply(current);
                    changed = true;
                }
            }
            changed.then_some(AfterToolCallResult {
                content: Some(current.content),
                is_error: Some(current.is_error),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use giggle_inference::Content;
    use serde_json::Map;
    use std::sync::Mutex;

    /// Records what it sees into a shared log, and optionally blocks or
    /// appends to results.
    struct Probe {
        name: &'static str,
        block: bool,
        suffix: Option<&'static str>,
        log: Arc<Mutex<Vec<String>>>,
    }

    impl Plugin for Probe {
        fn name(&self) -> &str {
            self.name
        }
        fn on_event(&self, event: AgentEvent) -> BoxFuture<()> {
            let kind = serde_json::to_value(&event).unwrap()["type"]
                .as_str()
                .unwrap()
                .to_string();
            self.log
                .lock()
                .unwrap()
                .push(format!("{}:{kind}", self.name));
            Box::pin(async {})
        }
        fn before_tool_call(
            &self,
            _ctx: ToolCallContext,
        ) -> BoxFuture<Option<BeforeToolCallResult>> {
            self.log
                .lock()
                .unwrap()
                .push(format!("{}:before", self.name));
            let decision = self.block.then(|| BeforeToolCallResult {
                block: true,
                reason: Some(format!("blocked by {}", self.name)),
            });
            Box::pin(async move { decision })
        }
        fn after_tool_call(
            &self,
            _ctx: ToolCallContext,
            result: AgentToolResult,
        ) -> BoxFuture<Option<AfterToolCallResult>> {
            let patch = self.suffix.map(|suffix| {
                let Content::Text { text } = &result.content[0] else {
                    panic!("not text");
                };
                AfterToolCallResult {
                    content: Some(vec![Content::Text {
                        text: format!("{text}{suffix}"),
                    }]),
                    is_error: None,
                }
            });
            Box::pin(async move { patch })
        }
    }

    fn probe(
        name: &'static str,
        block: bool,
        suffix: Option<&'static str>,
        log: &Arc<Mutex<Vec<String>>>,
    ) -> Arc<dyn Plugin> {
        Arc::new(Probe {
            name,
            block,
            suffix,
            log: log.clone(),
        })
    }

    fn call() -> ToolCallContext {
        ToolCallContext {
            tool_call_id: "c1".into(),
            tool_name: "skill".into(),
            args: Map::new(),
        }
    }

    #[tokio::test]
    async fn first_block_wins() {
        let log = Arc::default();
        let chain = PluginChain::new(vec![
            probe("a", false, None, &log),
            probe("b", true, None, &log),
            probe("c", true, None, &log),
        ]);
        let decision = chain.before_tool_call(call()).await.unwrap();
        assert_eq!(decision.reason.as_deref(), Some("blocked by b"));
        assert_eq!(*log.lock().unwrap(), ["a:before", "b:before"]);
    }

    #[tokio::test]
    async fn no_block_means_none() {
        let log = Arc::default();
        let chain = PluginChain::new(vec![probe("a", false, None, &log)]);
        assert_eq!(chain.before_tool_call(call()).await, None);
    }

    #[tokio::test]
    async fn after_tool_call_patches_chain_in_order() {
        let log = Arc::default();
        let chain = PluginChain::new(vec![
            probe("a", false, Some(" +a"), &log),
            probe("b", false, None, &log),
            probe("c", false, Some(" +c"), &log),
        ]);
        let patch = chain
            .after_tool_call(call(), AgentToolResult::text("out"))
            .await
            .unwrap();
        assert_eq!(
            patch.apply(AgentToolResult::text("out")),
            AgentToolResult::text("out +a +c")
        );
        let untouched = PluginChain::new(vec![probe("b", false, None, &log)]);
        assert_eq!(
            untouched
                .after_tool_call(call(), AgentToolResult::text("out"))
                .await,
            None
        );
    }

    #[tokio::test]
    async fn events_reach_plugins_in_order() {
        let log = Arc::default();
        let chain = PluginChain::new(vec![
            probe("a", false, None, &log),
            probe("b", false, None, &log),
        ]);
        chain.notify(&AgentEvent::AgentStart).await;
        chain.notify(&AgentEvent::TurnStart).await;
        assert_eq!(
            *log.lock().unwrap(),
            [
                "a:agent_start",
                "b:agent_start",
                "a:turn_start",
                "b:turn_start"
            ]
        );
    }
}
