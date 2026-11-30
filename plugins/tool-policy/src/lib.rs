//! Core plugin `tool-policy`: blocks calls to the tools in a deny list. A
//! blocked call doesn't run; the model gets an error result saying why.
//!
//! Configuration: `TOOL_POLICY_DENY` (optional), comma-separated tool names.
//! Unset or empty allows every tool.

use giggle_harness::{BeforeToolCallResult, BoxFuture, Plugin, ToolCallContext};
use std::collections::HashSet;
use std::sync::Arc;

const DENY_VAR: &str = "TOOL_POLICY_DENY";

/// The plugin constructor the compiler calls.
pub fn plugin() -> Result<Arc<dyn Plugin>, String> {
    let deny = std::env::var(DENY_VAR).unwrap_or_default();
    Ok(Arc::new(ToolPolicy::new(&deny)))
}

pub struct ToolPolicy {
    deny: HashSet<String>,
}

impl ToolPolicy {
    /// From a comma-separated deny list (blank entries ignored).
    pub fn new(deny: &str) -> Self {
        Self {
            deny: deny
                .split(',')
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(String::from)
                .collect(),
        }
    }
}

impl Plugin for ToolPolicy {
    fn name(&self) -> &str {
        "tool-policy"
    }

    fn before_tool_call(&self, ctx: ToolCallContext) -> BoxFuture<Option<BeforeToolCallResult>> {
        let decision = self
            .deny
            .contains(&ctx.tool_name)
            .then(|| BeforeToolCallResult {
                block: true,
                reason: Some(format!("`{}` is denied by tool-policy", ctx.tool_name)),
            });
        Box::pin(async move { decision })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(tool: &str) -> ToolCallContext {
        ToolCallContext {
            tool_call_id: "c1".into(),
            tool_name: tool.into(),
            args: Default::default(),
        }
    }

    #[tokio::test]
    async fn blocks_only_denied_tools() {
        let policy = ToolPolicy::new(" skill , ,shell");
        let blocked = policy.before_tool_call(call("skill")).await.unwrap();
        assert!(blocked.block);
        assert_eq!(
            blocked.reason.as_deref(),
            Some("`skill` is denied by tool-policy")
        );
        assert!(policy.before_tool_call(call("shell")).await.is_some());
        assert!(policy.before_tool_call(call("read")).await.is_none());
    }

    #[tokio::test]
    async fn empty_list_allows_everything() {
        assert!(
            ToolPolicy::new("")
                .before_tool_call(call("skill"))
                .await
                .is_none()
        );
    }
}
