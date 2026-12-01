# Shared helpers for test agents' hermetic e2e scripts. Each e2e.sh does:
#
#   set -euo pipefail
#   source "$MOON_WORKSPACE_ROOT/test-agents/e2e-lib.sh"
#
# Run an e2e test through moon (`moon run <agent>:e2e`): moon sets the
# workspace and project roots, and the task's deps build the binaries used
# here (bin/<agent> via <agent>:build; gigglefactory and mock-inference via
# root:build). No network or real credentials needed. Paths are from the
# workspace root or the agent's own project, never `../` across projects.

if [ -z "${MOON_WORKSPACE_ROOT:-}" ] || [ -z "${MOON_PROJECT_ROOT:-}" ]; then
  echo "FAIL: run this through moon: moon run <agent>:e2e" >&2
  exit 1
fi
root=$MOON_WORKSPACE_ROOT
here=$MOON_PROJECT_ROOT
# Scratch space inside the agent's own project (gitignored .giggle/), so
# temporary agent projects are still inside the moon workspace.
mkdir -p "$here/.giggle"
work=$(mktemp -d "$here/.giggle/e2e.XXXXXX")
pids=()

cleanup() {
  for pid in "${pids[@]}"; do kill "$pid" 2>/dev/null || true; done
  wait 2>/dev/null || true
  rm -rf -- "$work"
}
trap cleanup EXIT

# fail <message>: report, dump every $work/*.log, exit 1.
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

# The binaries under test. Each agent is named after its directory.
factory="$root/target/debug/gigglefactory"
mock="$root/target/debug/mock-inference"
agent="$here/bin/$(basename "$here")"
for bin in "$factory" "$mock" "$agent"; do
  [ -x "$bin" ] || fail "missing $bin: run \`moon run $(basename "$here"):e2e\` (it builds first)"
done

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

# start_mock <keys>: start mock-inference accepting the comma-separated keys;
# sets $mock_url. upstream_requests authenticates with the first key.
start_mock() {
  mock_key=${1%%,*}
  "$mock" --listen 127.0.0.1:0 --keys "$1" >"$work/mock.log" 2>&1 &
  pids+=($!)
  mock_url=$(wait_for_url "$work/mock.log")
}

# Every request body mock-inference has received, oldest first; the most
# recent one; and how many there are.
upstream_requests() {
  curl -sS -H "Authorization: Bearer $mock_key" "$mock_url/_mock/requests"
}
last_upstream() { upstream_requests | jq '.[-1]'; }
upstream_count() { upstream_requests | jq length; }

# post <url> <json> [curl args...]: POST JSON; body in $work/body, status echoed.
post() {
  local url=$1 data=$2
  shift 2
  curl -sS -o "$work/body" -w '%{http_code}' -H 'Content-Type: application/json' -d "$data" "$@" "$url"
}

# cli <name> <stdin-file> [args...]: run the agent (CLI UX) with the mock as
# upstream, using $KEY (default key-a); stdout -> $work/<name>.out,
# stderr -> $work/<name>.err, exit code echoed.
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
