#!/usr/bin/env bash
# Hermetic end-to-end test: cliagent (CLI UX adapter only, with the
# pirate-voice skill crate), sent messages against mock-inference. No network
# or real credentials.
set -euo pipefail

source "$MOON_WORKSPACE_ROOT/test-agents/e2e-lib.sh"

start_mock key-a

# A declared dependsOn project, read from the workspace root.
skill_md="$root/skills/pirate-voice/spec/SKILL.md"
awk 'f >= 2 { print } /^---$/ { f++ }' "$skill_md" | sed '/./,$!d' >"$work/skill-body.md"
: >"$work/empty"
echo "# checks"

"$factory" check "$here" >"$work/check.out" || fail "check: $(cat "$work/check.out")"
grep -qx 'skill pirate-voice: project pirate-voice (crate skill-pirate-voice)' "$work/check.out" \
  || fail "check summary: $(cat "$work/check.out")"
pass "pirate-voice comes from its skill crate, the moon project pirate-voice"

code=$(cli message "$work/empty" -m "talk like a pirate")
[ "$code" = 0 ] || fail "message: exit $code"
jq -n -e --rawfile o "$work/message.out" --rawfile b "$work/skill-body.md" '$o == ("tool said: " + $b)' >/dev/null \
  || fail "message: stdout $(cat "$work/message.out")"
grep -qxF '→ skill {"input":"talk like a pirate","name":"pirate-voice"}' "$work/message.err" || fail "message: no tool start line"
grep -qE '^← skill ok \([0-9]+ chars\)$' "$work/message.err" || fail "message: no tool end line"
pass "cliagent -m \"message\": waits for the reply on stdout; skill call and result on stderr"

echo hello >"$work/hello.in"
code=$(cli stdin "$work/hello.in" --message -)
[ "$code" = 0 ] || fail "stdin: exit $code"
[ "$(last_upstream | jq -r '[.messages[] | select(.role == "user")] | last | .content')" = hello ] \
  || fail "stdin: upstream $(last_upstream | jq -c .messages)"
pass "cliagent --message - reads the message from stdin"

code=$(cli dashes "$work/empty" -m "-v is not a flag here")
[ "$code" = 0 ] || fail "message starting with -: exit $code"
[ "$(last_upstream | jq -r '[.messages[] | select(.role == "user")] | last | .content')" = "-v is not a flag here" ] \
  || fail "message starting with -: upstream $(last_upstream | jq -c .messages)"
pass "a message that starts with - is still sent as the message"

code=$(cli serve "$work/empty" serve)
[ "$code" = 2 ] || fail "serve: exit $code"
pass "serve is rejected without the openai adapter (exit 2)"

code=$(cli noargs "$work/empty")
[ "$code" = 2 ] && grep -q 'Usage: cliagent \[OPTIONS\]' "$work/noargs.out" || fail "no arguments: exit $code"
pass "no --message prints usage and exits 2"

code=$(KEY=key-bad cli badkey "$work/empty" -m "hi")
[ "$code" = 1 ] && grep -q '401' "$work/badkey.err" || fail "bad key: exit $code"
pass "a model error exits 1 with the error on stderr"

code=$(cli oneturn "$work/empty" --max-turns 1 -m "talk like a pirate")
[ "$code" = 1 ] && grep -q 'stopped after 1 turns' "$work/oneturn.err" || fail "--max-turns 1: exit $code"
pass "--max-turns 1 exits 1 at the turn cap"

for ux in '["nope"]' '[]'; do
  rm -rf "$work/project"
  mkdir "$work/project"
  cp "$here/instructions.md" "$work/project/"
  sed "s|^ux = .*|ux = $ux|; s|^skills = .*||" "$here/giggleagent.toml" >"$work/project/giggleagent.toml"
  set +e
  "$factory" build "$work/project" >"$work/ux.out" 2>&1
  code=$?
  set -e
  [ "$code" != 0 ] && grep -qE 'unknown ux adapter|at least one adapter' "$work/ux.out" \
    || fail "ux = $ux: exit $code"
done
pass "the compiler rejects an unknown ux adapter and an empty ux list"

echo "# all checks passed"
