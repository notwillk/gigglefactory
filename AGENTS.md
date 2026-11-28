# gigglefactory

Work happens inside the devcontainer (`.devcontainer/`). The tools it provides
are moon (the moonrepo CLI), make, gh and git. Assume these are present, not the
host's tools.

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
- **Checking your work:** run `make check quick` as often as you like while
  editing, and `make check pre-commit` before every commit. CI runs `review`
  on pull requests and `pre-merge` after a commit lands on main; run them
  yourself only when you want their extra coverage. The levels, and how to add a check, are in
  [README.md](README.md#checks).
