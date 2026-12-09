## Why

The baseline specs in `openspec/specs/` were written from every behavioral
statement in `docs/` (built or only planned), then cross-checked against the
code and tests on `main`. Where docs, code and tests disagree, the specs keep
what the docs say and this change records the gap instead of guessing which
side is right.

## What Changes

Nothing changes yet. `tasks.md` lists one remediation task per discrepancy,
grouped by capability and kind. Each task names the requirement, where the
docs, code and tests stand, and the decision still to make:

- **not implemented**: documented, absent in code (implement, or change the
  spec).
- **contradiction**: code or tests behave differently from the docs.
- **untested**: built, but no unit or e2e test covers it (add a test).
- **doc conflict**: two docs disagree (reconcile the docs, then the spec).
- **undocumented**: observable code behavior no doc states; it is flagged,
  not specced (document it and add it to the spec, or change the code).

Resolving a task may need code changes, new tests, doc edits, or spec deltas;
when a task changes a requirement, that task's own change should carry the
delta.

## Capabilities

### New Capabilities

None. The baseline specs already exist.

### Modified Capabilities

None yet (`skip_specs: true`). Tasks may modify any of: `inference-client`,
`agent-core`, `harness`, `skills`, `plugins`, `compiler`, `ux-adapters`,
`ux-openai-server`, `ux-cli`.

## Impact

Spans every layer: `crates/giggle-inference`, `crates/giggle-core`,
`crates/giggle-harness`, `crates/giggle-embed`, `crates/gigglefactory` and its
templates, `crates/giggle-ux-openai`, `crates/giggle-ux-cli`,
`plugins/audit-log`, `skills/pirate-voice`, the test agents, and `docs/`.
