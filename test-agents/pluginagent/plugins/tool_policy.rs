//! Inline plugin `tool-policy` (compiled into pluginagent from this file, by
//! `plugins = [{ file = "plugins/tool_policy.rs" }]`): blocks calls to the
//! tools in a deny list. A blocked call doesn't run; the model gets an error
//! result saying why.
//!
//! Configuration: `TOOL_POLICY_DENY` (optional), comma-separated tool names.
//! Unset or empty allows every tool.
//!
//! An inline plugin can use `giggle_harness` and std (the generated crate's
//! dependencies); one that needs other crates should be a plugin crate.

use giggle_harness::{BeforeToolCallResult, BoxFuture, Plugin, ToolCallContext};
use std::collections::HashSet;
use std::sync::Arc;

const DENY_VAR: &str = "TOOL_POLICY_DENY";

/// The plugin constructor the compiler calls.
pub fn plugin() -> Result<Arc<dyn Plugin>, String> {
    let deny = std::env::var(DENY_VAR).unwrap_or_default();
    Ok(Arc::new(ToolPolicy {
        deny: deny
            .split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(String::from)
            .collect(),
    }))
}

struct ToolPolicy {
    deny: HashSet<String>,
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
