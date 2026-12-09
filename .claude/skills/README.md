# Vendored agent skills

Skills that coding agents (Claude Code and other Agent Skills clients) use
in this repository, copied unmodified from their upstream.

| Skill | Upstream | Commit | License |
|---|---|---|---|
| [debug-task](debug-task/SKILL.md) | [moonrepo/moon `skills/debug-task`](https://github.com/moonrepo/moon/tree/a393ac1d41334d6c07d98a66f4a5174a7fd80e8f/skills/debug-task) | `a393ac1d41334d6c07d98a66f4a5174a7fd80e8f` | MIT (moonrepo, Inc.) |

`debug-task` is moonrepo's official skill for diagnosing moon tasks
(inheritance, cache, inputs and outputs, CI differences). Upstream installs it
with `npx skills add moonrepo/moon --skill debug-task`; the devcontainer has
no Node, so it's vendored here instead.

To update, re-fetch every file at a new commit and check that the blobs
match upstream:

```bash
sha=<commit>
for f in SKILL.md references/cache-issues.md references/config-mistakes.md references/decision-tree.md references/environment-debug.md; do
  gh api "repos/moonrepo/moon/contents/skills/debug-task/$f?ref=$sha" -q .content | base64 -d >".claude/skills/debug-task/$f"
done
```

List the upstream directory first (`gh api "repos/moonrepo/moon/contents/skills/debug-task?ref=$sha"`)
in case files were added or removed, then update the commit in the table.
