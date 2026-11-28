# gigglefactory
Playground for making agents

gigglefactory compiles a set of skills into a giggleagent: a single binary
that is an AI agent, served by default as an OpenAI-compatible API. See the
[design docs](docs/README.md).

## Checks

Run checks with `make check <level>`:

| Command | When to run it |
| --- | --- |
| `make check quick` | While editing. Fast checks only, such as formatters. |
| `make check pre-commit` | Before committing, or before calling work done. |
| `make check review` | On a pull request (CI). |
| `make check pre-merge` | In the merge queue. |

Each level includes every level above it, so `pre-merge` runs everything.

The Makefile only picks the level; the checks are moon tasks. `make check
<level>` runs `moon run :check-<level>`, and the `check-*` tasks are defined in
[.moon/tasks/all.yml](.moon/tasks/all.yml), which every moon project inherits.
Each level is a no-op that depends on the level below it.

To add a check, define it as a moon task (in `.moon/tasks/all.yml` or in a
project's `moon.yml`), then add it to the `deps` of the lowest level that
should run it. A formatter belongs in `check-quick`; a slow integration suite
belongs in `check-review` or `check-pre-merge`.
