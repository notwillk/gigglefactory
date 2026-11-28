#!/usr/bin/env bash
# Hermetic end-to-end test: compile cliagent (CLI UX adapter only) with
# gigglefactory, then send it messages against mock-inference. No
# network or real credentials.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
work=$(mktemp -d)
pids=()

cleanup() {
  for pid in "${pids[@]}"; do kill "$pid" 2>/dev/null || true; done
  wait 2>/dev/null || true
  rm -rf -- "$work"
}
trap cleanup EXIT

fail() {
  echo "FAIL: $*" >&2
  for log in "$work"/*.log "$work"/*.out "$work"/*.err; do
    [ -e "$log" ] || continue
    echo "--- $(basename "$log")" >&2
    cat "$log" >&2
  done
  exit 1
}
pass() { echo "ok - $*"; }

# Prints the base URL from a server's "listening on http://..." log line.
wait_for_url() {
  local log=$1
  for _ in $(seq 100); do
    if url=$(grep -oE 'listening on http://[0-9.]+:[0-9]+' "$log" 2>/dev/null | head -n1) && [ -n "$url" ]; then
      echo "${url#listening on }"
      return 0
    fi
    sleep 0.1
  done
  fail "server did not start: $(basename "$log")"
}

# cli <name> <stdin-file> [args...]: run cliagent with the mock as upstream;
# stdout -> $work/<name>.out, stderr -> $work/<name>.err, exit code echoed.
cli() {
  local name=$1 input=$2
  shift 2
  set +e
  INFERENCE_BASE_URL="$mock_url/v1" INFERENCE_API_KEY=${KEY:-key-a} INFERENCE_MODEL=upstream-model \
    "$agent" "$@" <"$input" >"$work/$name.out" 2>"$work/$name.err"
  local code=$?
  set -e
  echo "$code"
}

last_upstream() {
  curl -sS -H 'Authorization: Bearer key-a' "$mock_url/_mock/requests" | jq '.[-1]'
}

echo "# building"
cargo build --quiet --manifest-path "$root/Cargo.toml" -p gigglefactory -p mock-inference
factory="$root/target/debug/gigglefactory"
agent=$("$factory" build "$here")
mock="$root/target/debug/mock-inference"

"$mock" --listen 127.0.0.1:0 --keys key-a >"$work/mock.log" 2>&1 &
pids+=($!)
mock_url=$(wait_for_url "$work/mock.log")

skill_md="$root/test-agents/skillagent/skills/pirate-voice/SKILL.md"
awk 'f >= 2 { print } /^---$/ { f++ }' "$skill_md" | sed '/./,$!d' >"$work/skill-body.md"
: >"$work/empty"
echo "# checks"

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
