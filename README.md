# gigglefactory
Playground for making agents

gigglefactory compiles a set of skills into a giggleagent: a single binary
that is an AI agent, served by default as an OpenAI-compatible API. See the
[design docs](docs/README.md).

## Checks

Run checks with `make check <level>`:

| Command | When to run it | What it adds |
| --- | --- | --- |
| `make check quick` | Optional, ad hoc while editing. Fast checks only, such as formatters. | `root:format` (`cargo fmt --all --check`) |
| `make check pre-commit` | Before every commit (agents run it before committing). | `root:lint` (clippy), `root:test`, `root:build`, `proxyagent:build`, `promptagent:build`, `skillagent:build`, `cliagent:build`, `giggleskillagent:build`, `pluginagent:build` |
| `make check review` | On every pull request (CI: [review.yml](.github/workflows/review.yml)). | `proxyagent:e2e`, `promptagent:e2e`, `skillagent:e2e`, `cliagent:e2e`, `giggleskillagent:e2e`, `pluginagent:e2e` |
| `make check pre-merge` | After a commit lands on main (CI: [pre-merge.yml](.github/workflows/pre-merge.yml)); a stand-in until the merge queue is enabled. | Nothing yet |

Each level includes every level above it, so `pre-merge` runs everything.

Rust tasks run once for the whole Cargo workspace from the `root` moon project
([moon.yml](moon.yml)), following moonrepo's Rust guidance; per-crate tasks would
contend for cargo's build lock.

The Makefile only picks the level; the checks are moon tasks. `make check
<level>` runs `moon run :check-<level>`, and the `check-*` tasks are defined in
[.moon/tasks/all.yml](.moon/tasks/all.yml), which every moon project inherits.
Each level is a no-op that depends on the level below it.

To add a check, define it as a moon task (in `.moon/tasks/all.yml` or in a
project's `moon.yml`), then add it to the `deps` of the lowest level that
should run it. In a project's `moon.yml`, listing `deps` under a `check-*`
task adds them to the inherited ones, as the existing projects do. Test
agents get their `build` and `e2e` checks from
[.moon/tasks/test-agent.yml](.moon/tasks/test-agent.yml), inherited through
the `test-agent` tag. A
formatter belongs in `check-quick`; a slow integration suite belongs in
`check-review` or `check-pre-merge`.

## Dev environment

The devcontainer's tools are installed by Rulesy rules in
[.devcontainer/](.devcontainer/AGENTS.md). The container applies them when
it is created and each time it starts. To run them by hand:

| Command | What it does |
| --- | --- |
| `make devcontainer check` | Reports which rules fail. Changes nothing. |
| `make devcontainer fix` | Runs the fix for each failing rule. This is what the container runs on create and start. |

## Agent skills

Coding agents get moonrepo's official
[`debug-task`](.claude/skills/debug-task/SKILL.md) skill for diagnosing moon
tasks, vendored unmodified at a pinned commit. Where it comes from and how to
update it are in [.claude/skills/README.md](.claude/skills/README.md).
