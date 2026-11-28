#!/usr/bin/env bash
# Hermetic end-to-end test: compile giggleskillagent, whose word-stats skill
# gigglefactory, then send it messages against mock-inference. No
# against mock-inference that the giggle skill runs and matches the spec.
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

# cli <name> <stdin-file> [args...]: run the agent with the mock as upstream;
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

skill_dir="$here/skills/word-stats"
: >"$work/empty"
echo "# checks"

text="the quick brown fox
jumps over the lazy dog"
printf '%s' "$text" | "$skill_dir/scripts/stats.sh" >"$work/script-stats.txt"

code=$(cli message "$work/empty" -m "$text")
[ "$code" = 0 ] || fail "message: exit $code"
jq -n -e --rawfile o "$work/message.out" --rawfile s "$work/script-stats.txt" '$o == ("tool said: " + $s)' >/dev/null \
  || fail "message: stdout $(cat "$work/message.out"), script says $(cat "$work/script-stats.txt")"
pass "the giggle skill's result matches what the spec's scripts/stats.sh prints for the same text"

grep -qF '→ skill {"input":"the quick brown fox\njumps over the lazy dog","name":"word-stats"}' "$work/message.err" \
  || fail "tool start line: $(cat "$work/message.err")"
pass "the model called the skill tool with the text as input"

last_upstream >"$work/upstream.json"
jq -e --rawfile s "$work/script-stats.txt" '
  ([.messages[] | select(.role == "tool")][0].content) as $result
  | $result == $s and ($result | contains("scripts/stats.sh") | not) and ($result | contains("# Word stats") | not)' \
  "$work/upstream.json" >/dev/null || fail "tool result upstream: $(jq -c '[.messages[] | select(.role == "tool")]' "$work/upstream.json")"
pass "the model got the giggle skill's output, not the SKILL.md markdown"

jq -e '.messages[0].content | contains("<name>word-stats</name>\n<description>Count the words, lines and characters in a piece of text.")' \
  "$work/upstream.json" >/dev/null || fail "catalog: $(jq -c '.messages[0]' "$work/upstream.json")"
pass "the catalog entry comes from the embedded spec's frontmatter"

recorded=$(sed -n 's/^spec_hash = "\(.*\)"$/\1/p' "$skill_dir/giggle.toml")
current=$("$factory" spec-hash "$skill_dir")
[ -n "$recorded" ] && [ "$recorded" = "$current" ] || fail "spec hash: recorded $recorded, current $current"
pass "gigglefactory spec-hash matches the sidecar's recorded spec_hash"

"$factory" check "$here" >"$work/check.out" 2>"$work/check.err" || fail "check: $(cat "$work/check.err")"
grep -qxF 'skill word-stats: giggle skill v1 (crate word-stats-giggle-v1)' "$work/check.out" || fail "check: $(cat "$work/check.out")"
! grep -q 'warning' "$work/check.err" || fail "check warned: $(cat "$work/check.err")"
pass "check: the sidecar's default giggle skill v1 is chosen, with no warnings"

copy_project() {
  rm -rf "$work/project"
  mkdir -p "$work/project/skills"
  cp "$here/giggleagent.toml" "$here/instructions.md" "$work/project/"
  cp -R "$skill_dir" "$work/project/skills/"
}

copy_project
sed -i 's|^skills = .*|skills = [{ path = "skills/word-stats", giggle = "spec" }]|' "$work/project/giggleagent.toml"
"$factory" check "$work/project" >"$work/spec.out" 2>&1 || fail "check spec: $(cat "$work/spec.out")"
grep -qxF 'skill word-stats: spec' "$work/spec.out" || fail "check spec: $(cat "$work/spec.out")"
pass "giggle = \"spec\" compiles the markdown in instead"

copy_project
printf '\nAlso report the longest word.\n' >>"$work/project/skills/word-stats/SKILL.md"
"$factory" check "$work/project" >"$work/drift.out" 2>"$work/drift.err" || fail "drift: exit non-zero: $(cat "$work/drift.err")"
grep -q 'warning: giggle skill `word-stats/v1` was written against spec' "$work/drift.err" || fail "drift: $(cat "$work/drift.err")"
pass "editing the spec makes check warn that the giggle skill may no longer match (and still succeed)"

copy_project
sed -i 's|^skills = .*|skills = [{ path = "skills/word-stats", giggle = "v9" }]|' "$work/project/giggleagent.toml"
set +e
"$factory" check "$work/project" >"$work/v9.out" 2>&1
code=$?
set -e
[ "$code" != 0 ] && grep -q 'has no giggle skill `v9`' "$work/v9.out" || fail "unknown giggle skill: exit $code, $(cat "$work/v9.out")"
pass "an unknown giggle skill name is rejected"

echo "# all checks passed"
