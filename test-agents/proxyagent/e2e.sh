#!/usr/bin/env bash
# Hermetic end-to-end test: compile proxyagent with gigglefactory, then check it
# against mock-inference. No network or real credentials needed.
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
  INFERENCE_BASE_URL=$2 INFERENCE_API_KEY=$3 GIGGLEAGENT_LISTEN=127.0.0.1:0 \
    "$agent" >"$work/$1.log" 2>&1 &
  pids+=($!)
  agent_url=$(wait_for_url "$work/$1.log")
}

# post <url> <json> [curl args...]: POST JSON; body in $work/body, status echoed.
post() {
  local url=$1 data=$2
  shift 2
  curl -sS -o "$work/body" -w '%{http_code}' -H 'Content-Type: application/json' -d "$data" "$@" "$url"
}

echo "# building"
cargo build --quiet --manifest-path "$root/Cargo.toml" -p gigglefactory -p mock-inference
agent=$("$root/target/debug/gigglefactory" build "$here")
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

hello='{"model":"mock-echo","messages":[{"role":"user","content":"hello"}]}'
echo "# checks"

[ "$(curl -sS "$url_a/healthz")" = ok ] || fail "healthz"
pass "healthz"

status=$(post "$url_a/v1/chat/completions" "$hello")
[ "$status" = 200 ] || fail "chat completion: status $status"
grep -q '"content":"echo: hello"' "$work/body" || fail "chat completion: body $(cat "$work/body")"
pass "chat completion returns echo: hello"

curl -sS -N -D "$work/headers" -o "$work/stream" -H 'Content-Type: application/json' \
  -d '{"model":"mock-echo","stream":true,"messages":[{"role":"user","content":"hello there world"}]}' \
  "$url_a/v1/chat/completions"
grep -qi '^content-type: text/event-stream' "$work/headers" || fail "stream: content-type $(cat "$work/headers")"
chunks=$(grep -c 'chat.completion.chunk' "$work/stream" || true)
[ "$chunks" -ge 3 ] || fail "stream: only $chunks chunks"
[ "$(grep -v '^$' "$work/stream" | tail -n1)" = 'data: [DONE]' ] || fail "stream: does not end with [DONE]"
pass "streamed completion: $chunks chunks, ends with [DONE]"

curl -sS -o "$work/body" "$url_a/v1/models"
grep -q '"id":"mock-echo"' "$work/body" || fail "models: $(cat "$work/body")"
pass "models lists mock-echo"

status=$(post "$url_a/v1/chat/completions" "$hello" -H 'Authorization: Bearer key-bad')
[ "$status" = 200 ] || fail "client Authorization leaked upstream: status $status"
pass "client Authorization header is replaced by the agent's key"

status=$(post "$url_b/v1/chat/completions" "$hello")
[ "$status" = 200 ] || fail "second accepted key: status $status"
pass "agent with key-b is accepted"

status=$(post "$url_bad/v1/chat/completions" "$hello")
[ "$status" = 401 ] || fail "bad key: status $status"
grep -q invalid_api_key "$work/body" || fail "bad key: body $(cat "$work/body")"
pass "agent with a bad key gets the upstream 401"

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
