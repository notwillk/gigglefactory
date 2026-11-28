#!/usr/bin/env bash
# Hermetic end-to-end test: compile skillagent (a static skill) with
# gigglefactory, then check against mock-inference that the skill catalog
# and `skill` tool reach the model, the tool loop runs the skill, and the
# compiler validates skills. No network or real credentials.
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
  for log in "$work"/*.log; do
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

# start_agent <name> [agent args...]: starts a skillagent; sets $agent_url.
start_agent() {
  local name=$1
  shift
  INFERENCE_BASE_URL="$mock_url/v1" INFERENCE_API_KEY=key-a INFERENCE_MODEL=upstream-model \
    GIGGLEAGENT_LISTEN=127.0.0.1:0 "$agent" "$@" >"$work/$name.log" 2>&1 &
  pids+=($!)
  agent_url=$(wait_for_url "$work/$name.log")
}

# post <url> <json>: POST JSON; body in $work/body, status echoed.
post() {
  curl -sS -o "$work/body" -w '%{http_code}' -H 'Content-Type: application/json' -d "$2" "$1"
}

upstream_requests() {
  curl -sS -H 'Authorization: Bearer key-a' "$mock_url/_mock/requests"
}

echo "# building"
cargo build --quiet --manifest-path "$root/Cargo.toml" -p gigglefactory -p mock-inference
factory="$root/target/debug/gigglefactory"
agent=$("$factory" build "$here")
mock="$root/target/debug/mock-inference"

"$mock" --listen 127.0.0.1:0 --keys key-a >"$work/mock.log" 2>&1 &
pids+=($!)
mock_url=$(wait_for_url "$work/mock.log")

start_agent agent
url=$agent_url
start_agent agent-one-turn --max-turns 1
url_one_turn=$agent_url

# The SKILL.md body the `skill` tool should return: everything after the
# frontmatter, leading blank lines removed.
skill_md="$here/skills/pirate-voice/SKILL.md"
awk 'f >= 2 { print } /^---$/ { f++ }' "$skill_md" | sed '/./,$!d' >"$work/skill-body.md"
echo "# checks"

status=$(post "$url/v1/chat/completions" '{"messages":[{"role":"user","content":"talk like a pirate"}]}')
[ "$status" = 200 ] || fail "chat completion: status $status, body $(cat "$work/body")"
jq -e --rawfile b "$work/skill-body.md" '.choices[0].message.content == ("tool said: " + $b)' "$work/body" >/dev/null \
  || fail "reply: $(cat "$work/body")"
grep -q 'SKILL-BODY-MARKER' "$work/body" || fail "reply lacks the skill body marker"
! grep -q 'description:' "$work/body" || fail "reply contains SKILL.md frontmatter"
pass "the model's skill call returns the SKILL.md body (no frontmatter) and the agent answers with it"

upstream_requests >"$work/upstream.json"
jq '.[-2]' "$work/upstream.json" >"$work/first.json"
jq '.[-1]' "$work/upstream.json" >"$work/second.json"
jq -e '.messages[0].role == "system"
  and (.messages[0].content | startswith("You are skillagent, a gigglefactory test agent.\nUse your skills when they fit the request.\n\n"))
  and (.messages[0].content | contains("<available_skills>\n<skill>\n<name>pirate-voice</name>\n<description>Answer in the voice of a pirate."))' \
  "$work/first.json" >/dev/null || fail "first upstream system prompt: $(jq -c '.messages[0]' "$work/first.json")"
pass "system prompt is the instructions followed by the <available_skills> catalog"

jq -e '[.tools[].function.name] == ["skill"] and .tools[0].function.parameters.properties.name.enum == ["pirate-voice"]' \
  "$work/first.json" >/dev/null || fail "first upstream tools: $(jq -c '.tools' "$work/first.json")"
pass "the skill tool is offered with the catalog's names as its enum"

jq -e --rawfile b "$work/skill-body.md" '
  (.messages | map(select(.role == "assistant"))[0].tool_calls[0]) as $call
  | (.messages | map(select(.role == "tool"))[0]) as $result
  | $call.function.name == "skill"
    and ($call.function.arguments | fromjson) == {name: "pirate-voice"}
    and $result.tool_call_id == $call.id
    and $result.content == $b' \
  "$work/second.json" >/dev/null || fail "second upstream request: $(jq -c '.messages[1:]' "$work/second.json")"
pass "second turn replays the tool call and sends the skill body as the tool result"

curl -sS -N -o "$work/stream" -H 'Content-Type: application/json' \
  -d '{"stream":true,"messages":[{"role":"user","content":"talk like a pirate"}]}' \
  "$url/v1/chat/completions"
grep '^data: {' "$work/stream" | sed 's/^data: //' >"$work/chunks.jsonl"
roles=$(jq -s '[.[] | select(.choices[0].delta.role == "assistant")] | length' "$work/chunks.jsonl")
[ "$roles" = 1 ] || fail "stream: $roles role chunks"
jq -rsj '[.[] | .choices[0].delta.content // empty] | join("")' "$work/chunks.jsonl" >"$work/streamed.txt"
jq -n -e --rawfile s "$work/streamed.txt" --rawfile b "$work/skill-body.md" '$s == ("tool said: " + $b)' >/dev/null \
  || fail "stream: reassembled $(cat "$work/streamed.txt")"
jq -se 'any(.[]; (.usage.total_tokens // 0) > 0)' "$work/chunks.jsonl" >/dev/null || fail "stream: no usage"
[ "$(grep -v '^$' "$work/stream" | tail -n1)" = 'data: [DONE]' ] || fail "stream: does not end with [DONE]"
pass "streamed run across two turns: one role chunk, the same text, usage, [DONE]"

status=$(post "$url_one_turn/v1/chat/completions" '{"messages":[{"role":"user","content":"talk like a pirate"}]}')
[ "$status" = 502 ] || fail "--max-turns 1: status $status, body $(cat "$work/body")"
jq -e '.error.message | contains("stopped after 1 turns")' "$work/body" >/dev/null || fail "--max-turns 1: $(cat "$work/body")"
pass "--max-turns 1 stops the tool loop with a 502 naming the limit"

set +e
INFERENCE_BASE_URL="$mock_url/v1" INFERENCE_API_KEY=key-a INFERENCE_MODEL=upstream-model \
  "$agent" -m "talk like a pirate" </dev/null >"$work/run.out" 2>"$work/run.log"
code=$?
set -e
[ "$code" = 0 ] || fail "run: exit $code"
jq -n -e --rawfile o "$work/run.out" --rawfile b "$work/skill-body.md" '$o == ("tool said: " + $b)' >/dev/null \
  || fail "run: stdout $(cat "$work/run.out")"
pass "with ux = [openai, cli], skillagent -m \"message\" answers on the command line while no arguments still serves"

copy_project() {
  rm -rf "$work/project"
  cp -R "$here" "$work/project"
  rm -rf "$work/project/.giggle" "$work/project/bin"
}

copy_project
sed -i 's/^name: pirate-voice$/name: other-name/' "$work/project/skills/pirate-voice/SKILL.md"
set +e
"$factory" build "$work/project" >"$work/mismatch.out" 2>&1
code=$?
set -e
[ "$code" != 0 ] && grep -q 'does not match its directory' "$work/mismatch.out" \
  || fail "name mismatch: exit $code, output $(cat "$work/mismatch.out")"
pass "the compiler rejects a skill whose name does not match its directory"

copy_project
rm "$work/project/skills/pirate-voice/SKILL.md"
set +e
"$factory" build "$work/project" >"$work/missing.out" 2>&1
code=$?
set -e
[ "$code" != 0 ] && grep -q 'SKILL.md' "$work/missing.out" \
  || fail "missing SKILL.md: exit $code, output $(cat "$work/missing.out")"
pass "the compiler rejects a skill without SKILL.md"

echo "# all checks passed"
