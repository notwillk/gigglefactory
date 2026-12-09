#!/usr/bin/env bash
# Hermetic end-to-end test: pluginagent compiles in two plugins, one of each
# form: audit-log, a plugin crate by moon project id (observes every agent
# event, as JSONL), and tool-policy, an inline plugin in
# plugins/tool_policy.rs (blocks denied tools). Checked against
# mock-inference, which calls the `skill` tool. No network or real credentials.
set -euo pipefail

source "$MOON_WORKSPACE_ROOT/test-agents/e2e-lib.sh"

start_mock key-a

# A declared dependsOn project, read from the workspace root.
skill_md="$root/skills/pirate-voice/spec/SKILL.md"
awk 'f >= 2 { print } /^---$/ { f++ }' "$skill_md" | sed '/./,$!d' >"$work/skill-body.md"
: >"$work/empty"

# The event types an audit log recorded, one per line.
types() { jq -r '.type' "$1"; }

echo "# checks"

"$factory" check "$here" >"$work/check.out" || fail "check: $(cat "$work/check.out")"
grep -qx 'plugins: audit-log (crate giggle-plugin-audit-log), tool_policy (file plugins/tool_policy.rs)' \
  "$work/check.out" || fail "check summary: $(cat "$work/check.out")"
pass "check lists the plugins in manifest order: a crate by moon project, then an inline file"

export AUDIT_LOG_PATH="$work/allowed.jsonl"
code=$(cli allowed "$work/empty" -m "talk like a pirate")
[ "$code" = 0 ] || fail "allowed: exit $code, stderr $(cat "$work/allowed.err")"
jq -n -e --rawfile o "$work/allowed.out" --rawfile b "$work/skill-body.md" '$o == ("tool said: " + $b)' >/dev/null \
  || fail "allowed: stdout $(cat "$work/allowed.out")"
pass "with no deny list, the skill tool runs as usual"

expected="agent_start
turn_start
message_start
message_end
message_start
message_end
tool_execution_start
tool_execution_end
message_start
message_end
turn_end
turn_start
message_start
message_end
turn_end
agent_end"
[ "$(types "$AUDIT_LOG_PATH")" = "$expected" ] || fail "audit log types: $(types "$AUDIT_LOG_PATH" | tr '\n' ' ')"
jq -e -s 'map(select(.type == "tool_execution_end")) | .[0] | .toolName == "skill" and .isError == false' \
  "$AUDIT_LOG_PATH" >/dev/null || fail "audit log tool end: $(cat "$AUDIT_LOG_PATH")"
pass "audit-log records every event of the run as JSONL, in order (no streaming deltas)"

export AUDIT_LOG_PATH="$work/denied.jsonl" TOOL_POLICY_DENY=skill
code=$(cli denied "$work/empty" -m "talk like a pirate")
[ "$code" = 0 ] || fail "denied: exit $code, stderr $(cat "$work/denied.err")"
denial='`skill` is denied by tool-policy'
[ "$(cat "$work/denied.out")" = "tool said: $denial" ] || fail "denied: stdout $(cat "$work/denied.out")"
last_upstream | jq -e --arg d "$denial" \
  '[.messages[] | select(.role == "tool") | .content | if type == "string" then . else map(.text) | join("") end] == [$d]' \
  >/dev/null || fail "denied: upstream tool result $(last_upstream | jq -c .messages)"
pass "TOOL_POLICY_DENY=skill blocks the call; the model gets the reason as the tool result"

jq -e -s 'map(select(.type == "tool_execution_end")) | .[0] | .isError == true and (.result.content[0].text | contains("denied"))' \
  "$AUDIT_LOG_PATH" >/dev/null || fail "audit log of a blocked call: $(cat "$AUDIT_LOG_PATH")"
pass "audit-log still observes the blocked call (tool_execution_end, isError: true)"
unset TOOL_POLICY_DENY

unset AUDIT_LOG_PATH
code=$(cli nolog "$work/empty" -m "hi")
[ "$code" = 2 ] && grep -qx 'pluginagent: plugin audit-log: missing required environment variable AUDIT_LOG_PATH' "$work/nolog.err" \
  || fail "missing AUDIT_LOG_PATH: exit $code, stderr $(cat "$work/nolog.err")"
pass "a plugin that can't start stops the agent (exit 2) with a clear message"

# bad_plugins <plugins-toml> <expected-error-regex>: `check` on a temporary
# project with that `plugins` list must fail with that error.
bad_plugins() {
  rm -rf "$work/project"
  mkdir "$work/project"
  printf '[agent]\nname = "bad"\nplugins = %s\n' "$1" >"$work/project/giggleagent.toml"
  set +e
  "$factory" check "$work/project" >"$work/plugins.out" 2>&1
  local code=$?
  set -e
  [ "$code" != 0 ] && grep -qE "$2" "$work/plugins.out" || fail "plugins = $1: exit $code, $(cat "$work/plugins.out")"
}
bad_plugins '[{ project = "nope" }]' 'no moon project `nope`'
bad_plugins '[{ file = "plugins/missing.rs" }]' 'not found'
bad_plugins '["audit-log"]' 'not a bare name'
bad_plugins '[{ project = "audit-log" }, { project = "audit-log" }]' 'more than once'
bad_plugins '[{ path = "plugins/x" }]' 'unknown field|did not match any variant'
pass "the compiler rejects an unknown project, a missing file, a bare name, a duplicate, and a path"

echo "# all checks passed"
