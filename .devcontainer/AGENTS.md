# Devcontainer tooling

Every tool in the container is installed by [Rulesy](https://github.com/notwillk/rulesy),
not by the image or by extra Dev Container features. When the container is
created, and again each time it starts, it runs:

```bash
/usr/local/bin/rulesy --config=.devcontainer/rulesy.yaml check --fix --non-interactive
```

From the repo root, `make devcontainer fix` runs that same command, and
`make devcontainer check` runs it without `--fix`, which only reports.

`rulesy.yaml` is the entry point. It only includes one `<area>.rulesy.yaml`
file for each area.

## Adding a tool

1. **Choose the file.** If the tool belongs to an existing area, add a rule to
   that area's file. Otherwise create `<area>.rulesy.yaml` and add a
   `- remote: <area>.rulesy.yaml` line to `rulesy.yaml`. Includes run in the
   order they are listed, so put the new line after any area it depends on.
2. **Write the rule.** Give it a `name`, a `check`, a `fix`, and a `timeout`
   if the install is slow. `moon.rulesy.yaml` shows a pinned download,
   `github.rulesy.yaml` shows an apt repository, and `openspec.rulesy.yaml`
   shows an upstream install script pinned by checksum, plus per-user setup
   (skills, shell completions) that runs as `vscode` without `sudo`.
   - The `check` decides whether the tool is present. Rulesy runs it on every
     container start, so keep it fast and free of side effects. Where you can,
     compare against the exact version string, as the moon rule does.
   - The `fix` must be safe to run again, and it can't prompt for input.
     Begin it with `set -euo pipefail`. For root access use `sudo -n`; the
     `vscode` user has passwordless sudo.
   - Rulesy re-runs the `check` after the `fix`. A tool installed outside
     `PATH` still fails that check.
3. **Pin it.** Set a fixed version, and verify any download against a
   SHA-256 checksum with `sha256sum --check`. If the binary differs by
   architecture, cover both `x86_64` and `aarch64`. When you upgrade, change
   the version and the checksum in both the `check` and the `fix`.
4. **Choose the severity.** If the tool is required, leave the default so a
   failure fails provisioning. If it is optional, or needs something only a
   person can do (logging in, entering credentials), use `severity: warn`
   with a `hint` that gives the exact command to run.
5. **Add prerequisites.** If the `fix` needs a command that isn't installed
   yet, add a rule for it to `prerequisites.rulesy.yaml`. Rules there are
   preconditions, so they run before every other area.

Rulesy runs each command with Bash, from the directory of the file that
defines it. It rejects fields it doesn't recognise. The config format is
documented in the
[Rulesy README](https://github.com/notwillk/rulesy/blob/main/products/rulesy/README.md#configuration).

## Done when

Run these in a container (`devcontainer up --workspace-folder .`, then
`devcontainer exec --workspace-folder . bash -c '…'`):

- With the tool removed, `make devcontainer fix` shows the rule's ⚠️, then a
  ✅ for the fix, and exits 0.
- A second run with `make devcontainer check` shows ✅ for every rule except
  expected `warn` rules, and runs no fix.

If `devcontainer.json` or its features change, commit the regenerated
`devcontainer-lock.json` along with your other changes.
