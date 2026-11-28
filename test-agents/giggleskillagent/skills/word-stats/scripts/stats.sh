#!/usr/bin/env bash
# Word, line and character counts for the text on stdin, as `wc` counts them.
set -euo pipefail
export LC_ALL=C.UTF-8
text=$(cat; printf x)
text=${text%x}
printf 'words: %d\nlines: %d\nchars: %d\n' \
  "$(printf '%s' "$text" | wc -w)" \
  "$(printf '%s' "$text" | wc -l)" \
  "$(printf '%s' "$text" | wc -m)"
