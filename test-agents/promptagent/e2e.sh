#!/usr/bin/env bash
# Hermetic end-to-end test: compile promptagent with gigglefactory, then check
# against mock-inference that its system prompt reaches the model and that
# the OpenAI-compatible server behaves. No network or real credentials.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
source "$here/../e2e-lib.sh"

# start_agent <name> <api-key>: starts a promptagent; sets $agent_url.
start_agent() {
  INFERENCE_BASE_URL="$mock_url/v1" INFERENCE_API_KEY=$2 INFERENCE_MODEL=upstream-model \
    GIGGLEAGENT_LISTEN=127.0.0.1:0 "$agent" >"$work/$1.log" 2>&1 &
  pids+=($!)
  agent_url=$(wait_for_url "$work/$1.log")
}

start_mock key-a

start_agent agent "key-a"
url=$agent_url
start_agent agent-bad "key-bad"
url_bad=$agent_url

instructions="$here/instructions.md"
echo "# checks"

status=$(post "$url/v1/chat/completions" '{"model":"promptagent","messages":[{"role":"user","content":"hello"}]}')
[ "$status" = 200 ] || fail "chat completion: status $status, body $(cat "$work/body")"
[ "$(jq -r '.choices[0].message.content' "$work/body")" = "echo: hello" ] || fail "chat completion: $(cat "$work/body")"
[ "$(jq -r '.model' "$work/body")" = promptagent ] || fail "response model: $(cat "$work/body")"
pass "chat completion returns echo: hello as model promptagent"

last_upstream >"$work/upstream.json"
jq -e --rawfile instr "$instructions" \
  '.messages[0] == {role: "system", content: $instr} and ([.messages[] | select(.role == "system")] | length) == 1' \
  "$work/upstream.json" >/dev/null || fail "upstream system prompt: $(cat "$work/upstream.json")"
pass "instructions.md reaches the model unmodified as the system message"

[ "$(jq -r '.model' "$work/upstream.json")" = upstream-model ] || fail "upstream model: $(jq -c .model "$work/upstream.json")"
pass "upstream model comes from INFERENCE_MODEL"

status=$(post "$url/v1/chat/completions" '{"messages":[{"role":"system","content":"Use French."},{"role":"user","content":"hi"}]}')
[ "$status" = 200 ] || fail "client system message: status $status"
last_upstream >"$work/upstream.json"
jq -e --rawfile instr "$instructions" \
  '.messages[0].content == (($instr | sub("\\s+$"; "")) + "\n\nUse French.") and ([.messages[] | select(.role == "system")] | length) == 1' \
  "$work/upstream.json" >/dev/null || fail "append mode: $(jq -c '.messages' "$work/upstream.json")"
pass "client system message is appended after the instructions"

curl -sS -N -D "$work/headers" -o "$work/stream" -H 'Content-Type: application/json' \
  -d '{"stream":true,"messages":[{"role":"user","content":"hello there"}]}' \
  "$url/v1/chat/completions"
grep -qi '^content-type: text/event-stream' "$work/headers" || fail "stream: content-type $(cat "$work/headers")"
chunks=$(grep -c 'chat.completion.chunk' "$work/stream" || true)
[ "$chunks" -ge 3 ] || fail "stream: only $chunks chunks"
text=$(grep '^data: {' "$work/stream" | sed 's/^data: //' | jq -rj '.choices[0].delta.content // empty')
[ "$text" = "echo: hello there" ] || fail "stream: reassembled '$text'"
grep '^data: {' "$work/stream" | sed 's/^data: //' | jq -se 'any(.[]; (.usage.total_tokens // 0) > 0)' >/dev/null \
  || fail "stream: no usage"
[ "$(grep -v '^$' "$work/stream" | tail -n1)" = 'data: [DONE]' ] || fail "stream: does not end with [DONE]"
pass "streamed completion: $chunks chunks reassemble to 'echo: hello there', with usage, ending in [DONE]"

curl -sS -o "$work/body" "$url/v1/models"
jq -e '.data | map(.id) == ["promptagent"]' "$work/body" >/dev/null || fail "models: $(cat "$work/body")"
pass "models lists promptagent"

status=$(post "$url_bad/v1/chat/completions" '{"messages":[{"role":"user","content":"hello"}]}')
[ "$status" = 502 ] || fail "bad key: status $status"
jq -e '.error.message | contains("401")' "$work/body" >/dev/null || fail "bad key: body $(cat "$work/body")"
pass "upstream 401 becomes a 502 that names the 401"

set +e
env -i INFERENCE_BASE_URL="$mock_url/v1" INFERENCE_API_KEY=key-a "$agent" >"$work/nomodel.out" 2>&1
code=$?
set -e
[ "$code" = 2 ] && grep -q 'missing required environment variable INFERENCE_MODEL' "$work/nomodel.out" \
  || fail "missing INFERENCE_MODEL: exit $code, output $(cat "$work/nomodel.out")"
pass "missing INFERENCE_MODEL exits 2 with a clear message"

mkdir "$work/ignore-project"
cp "$instructions" "$work/ignore-project/"
sed 's/^client_system_prompt = .*/client_system_prompt = "ignore"/' "$here/giggleagent.toml" >"$work/ignore-project/giggleagent.toml"
set +e
"$factory" build "$work/ignore-project" >"$work/ignore.out" 2>&1
code=$?
set -e
[ "$code" != 0 ] && grep -q 'not implemented yet' "$work/ignore.out" \
  || fail "client_system_prompt = ignore: exit $code, output $(cat "$work/ignore.out")"
pass "client_system_prompt = \"ignore\" is rejected as not implemented yet"

echo "# all checks passed"
