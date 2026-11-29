#!/usr/bin/env bash
# Hermetic end-to-end test: compile proxyagent (a giggleagent with no
# instructions and no skills) with gigglefactory, then check it against
# mock-inference. Each request should be one pass through the loop: one model
# call, no tools, no system prompt of its own. No network or real credentials.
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

# start_agent <name> <base-url> <api-key>: starts a proxyagent; sets $agent_url.
start_agent() {
  INFERENCE_BASE_URL=$2 INFERENCE_API_KEY=$3 INFERENCE_MODEL=mock-echo \
    GIGGLEAGENT_LISTEN=127.0.0.1:0 "$agent" >"$work/$1.log" 2>&1 &
  pids+=($!)
  agent_url=$(wait_for_url "$work/$1.log")
}

# post <url> <json> [curl args...]: POST JSON; body in $work/body, status echoed.
post() {
  local url=$1 data=$2
  shift 2
  curl -sS -o "$work/body" -w '%{http_code}' -H 'Content-Type: application/json' -d "$data" "$@" "$url"
}

# Every request body mock-inference has received, oldest first.
upstream_requests() {
  curl -sS -H 'Authorization: Bearer key-a' "$mock_url/_mock/requests"
}
upstream_count() { upstream_requests | jq length; }

echo "# building"
cargo build --quiet --manifest-path "$root/Cargo.toml" -p gigglefactory -p mock-inference
factory="$root/target/debug/gigglefactory"
agent=$("$factory" build "$here")
mock="$root/target/debug/mock-inference"

"$mock" --listen 127.0.0.1:0 --keys key-a,key-b >"$work/mock.log" 2>&1 &
pids+=($!)
mock_url=$(wait_for_url "$work/mock.log")
upstream="$mock_url/v1"

start_agent agent-a "$upstream" key-a
url_a=$agent_url
start_agent agent-b "$upstream" key-b
url_b=$agent_url
start_agent agent-bad "$upstream" key-bad
url_bad=$agent_url
start_agent agent-down "http://127.0.0.1:1/v1" key-a
url_down=$agent_url

hello='{"model":"proxyagent","messages":[{"role":"user","content":"hello"}]}'
echo "# checks"

"$factory" check "$here" >"$work/check.out" || fail "check: $(cat "$work/check.out")"
grep -qx 'instructions: none' "$work/check.out" || fail "check summary: $(cat "$work/check.out")"
pass "check reports no instructions and no skills"

[ "$(curl -sS "$url_a/healthz")" = ok ] || fail "healthz"
pass "healthz"

before=$(upstream_count)
status=$(post "$url_a/v1/chat/completions" "$hello")
[ "$status" = 200 ] || fail "chat completion: status $status, body $(cat "$work/body")"
jq -e '.choices[0].message.content == "echo: hello"' "$work/body" >/dev/null \
  || fail "chat completion: body $(cat "$work/body")"
pass "chat completion returns echo: hello"

[ "$(upstream_count)" = $((before + 1)) ] || fail "upstream calls: $(upstream_requests)"
pass "one request is one upstream model call (a single turn)"

upstream_requests | jq '.[-1]' >"$work/upstream.json"
jq -e '(has("tools") | not) or (.tools | length) == 0' "$work/upstream.json" >/dev/null \
  || fail "tools offered upstream: $(cat "$work/upstream.json")"
pass "no tools are offered upstream"

jq -e '.messages == [{role: "user", content: "hello"}]' "$work/upstream.json" >/dev/null \
  || fail "upstream messages: $(jq -c .messages "$work/upstream.json")"
pass "no system message of its own: upstream sees only the user message"

[ "$(jq -r '.model' "$work/upstream.json")" = mock-echo ] || fail "upstream model: $(jq -c .model "$work/upstream.json")"
pass "upstream model comes from INFERENCE_MODEL"

status=$(post "$url_a/v1/chat/completions" '{"messages":[{"role":"system","content":"Use French."},{"role":"user","content":"hi"}]}')
[ "$status" = 200 ] || fail "client system message: status $status"
upstream_requests | jq '.[-1]' >"$work/upstream.json"
jq -e '.messages[0] == {role: "system", content: "Use French."} and ([.messages[] | select(.role == "system")] | length) == 1' \
  "$work/upstream.json" >/dev/null || fail "client system message upstream: $(jq -c .messages "$work/upstream.json")"
pass "a client's system message reaches upstream unmodified"

curl -sS -N -D "$work/headers" -o "$work/stream" -H 'Content-Type: application/json' \
  -d '{"stream":true,"messages":[{"role":"user","content":"hello there world"}]}' \
  "$url_a/v1/chat/completions"
grep -qi '^content-type: text/event-stream' "$work/headers" || fail "stream: content-type $(cat "$work/headers")"
chunks=$(grep -c 'chat.completion.chunk' "$work/stream" || true)
[ "$chunks" -ge 3 ] || fail "stream: only $chunks chunks"
[ "$(grep -v '^$' "$work/stream" | tail -n1)" = 'data: [DONE]' ] || fail "stream: does not end with [DONE]"
pass "streamed completion: $chunks chunks, ends with [DONE]"

curl -sS -o "$work/body" "$url_a/v1/models"
jq -e '[.data[].id] == ["proxyagent"]' "$work/body" >/dev/null || fail "models: $(cat "$work/body")"
pass "models lists proxyagent"

status=$(post "$url_a/v1/chat/completions" "$hello" -H 'Authorization: Bearer key-bad')
[ "$status" = 200 ] || fail "client Authorization leaked upstream: status $status"
pass "client Authorization header is ignored; the agent's key is used"

status=$(post "$url_b/v1/chat/completions" "$hello")
[ "$status" = 200 ] || fail "second accepted key: status $status"
pass "agent with key-b is accepted"

status=$(post "$url_bad/v1/chat/completions" "$hello")
[ "$status" = 502 ] || fail "bad key: status $status"
jq -e '.error.message | contains("401")' "$work/body" >/dev/null || fail "bad key: body $(cat "$work/body")"
pass "upstream 401 becomes a 502 that names the 401"

status=$(post "$mock_url/v1/chat/completions" "$hello")
[ "$status" = 401 ] || fail "mock without key: status $status"
pass "mock rejects a request with no key"

status=$(post "$url_down/v1/chat/completions" "$hello")
[ "$status" = 502 ] || fail "unreachable upstream: status $status"
pass "unreachable upstream gives 502"

set +e
env -i "$agent" >"$work/noenv.out" 2>&1
code=$?
set -e
[ "$code" = 2 ] && grep -q 'missing required environment variable INFERENCE_BASE_URL' "$work/noenv.out" \
  || fail "missing env: exit $code, output $(cat "$work/noenv.out")"
pass "missing env vars exit 2 with a clear message"

echo "# all checks passed"
