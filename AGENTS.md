# gigglefactory

Work happens inside the devcontainer (`.devcontainer/`). The tools it provides
are moon (the moonrepo CLI), make, gh and git. Assume these are present, not the
host's tools.

- **Designing or building any part of gigglefactory** (compiler, layers,
  skills, plugins): read [docs/design/overview.md](docs/design/overview.md)
  first, and use the names defined in
  [docs/design/glossary.md](docs/design/glossary.md), such as *giggle skill*
  and *giggleagent*.
- **Adding, upgrading or removing a tool in the dev environment:** read
  [.devcontainer/AGENTS.md](.devcontainer/AGENTS.md) first. Tools are
  installed by Rulesy rules, not by the image or by extra Dev Container
  features.
- **Checking your work:** run `make check quick` while editing and
  `make check pre-commit` before you commit or say the work is done. The
  levels, and how to add a check, are in [README.md](README.md#checks).
