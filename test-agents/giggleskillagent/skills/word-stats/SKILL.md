---
name: word-stats
description: Count the words, lines and characters in a piece of text. Use when the user asks for statistics about some text, such as how many words it has.
license: MIT
---

# Word stats

1. Run `scripts/stats.sh` with the text on standard input.
2. Report its output exactly as printed:

```text
words: <count>
lines: <count>
chars: <count>
```

Words are runs of non-whitespace characters, lines are newline characters,
and chars are Unicode characters, as `wc -w`, `wc -l` and `wc -m` count them.
