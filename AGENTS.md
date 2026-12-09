# gigglefactory

Work happens inside the devcontainer (`.devcontainer/`). The tools it provides
are moon (the moonrepo CLI), make, gh, git and openspec (the OpenSpec CLI, with
its agent skills installed globally, bash completions, and telemetry off).
Assume these are present, not the host's tools. The project's OpenSpec config
and specs are in [openspec/](openspec/).

- **Designing or building any part of gigglefactory** (compiler, layers,
  skills, plugins): read [docs/design/overview.md](docs/design/overview.md)
  first, then [docs/status.md](docs/status.md) for what is built, stubbed or
  deferred and what comes next. Use the names defined in
  [docs/design/glossary.md](docs/design/glossary.md), such as *giggle skill*
  and *giggleagent*. When your change builds, stubs or defers part of the
  design, update `docs/status.md` in the same commit.
- **Adding, upgrading or removing a tool in the dev environment:** read
  [.devcontainer/AGENTS.md](.devcontainer/AGENTS.md) first. Tools are
  installed by Rulesy rules, not by the image or by extra Dev Container
  features.
- **Referencing another part of the repo:** stay inside moon project
  boundaries; never reach into another project with `../`.
  - **Another project:** reference it by its moon project id, and add it to
    your project's `dependsOn` in `moon.yml`. For example, an agent manifest
    includes a shared crate with `{ project = "audit-log" }`.
  - **Shared files:** use workspace-root paths: `$MOON_WORKSPACE_ROOT` in task
    scripts, `/path` in moon `inputs`, and `[workspace.dependencies]` with
    `<crate>.workspace = true` in Cargo.
  - Paths inside your own project, such as a crate's
    `include_bytes!("../spec/SKILL.md")`, are fine.
- **A moon task misbehaves** (stale cache, inheritance not applying, wrong
  inputs or outputs, CI differing from local): use the vendored `debug-task`
  skill ([.claude/skills/debug-task](.claude/skills/debug-task/SKILL.md),
  moonrepo's own; see [.claude/skills/README.md](.claude/skills/README.md)).
- **Checking your work:** run `make check quick` as often as you like while
  editing, and `make check pre-commit` before every commit. CI runs `review`
  on pull requests and `pre-merge` after a commit lands on main; run them
  yourself only when you want their extra coverage. The levels, and how to add a check, are in
  [README.md](README.md#checks).
