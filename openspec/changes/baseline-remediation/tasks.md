# Baseline remediation tasks

One task per discrepancy between the baseline specs (written from `docs/`) and
the code and tests on `main`. Each task says where the docs, code and tests
stand, and ends with the decision to make; it does not pick the answer.

Kinds: **not implemented** (documented, absent in code) · **contradiction**
(code or tests differ from the docs) · **untested** (built, no test) · **doc
conflict** (docs disagree) · **undocumented** (code behavior no doc states;
flagged, not specced). "Spec:" names the requirement in
`openspec/specs/<capability>/spec.md`.

## 1. Spec hygiene (cross-capability)

- [ ] 1.1 **Client system prompt modes are specced three times.** Spec: harness "Replace mode", "Ignore mode", "Append is the default client system prompt mode"; ux-openai-server "Append client system messages", "Replace client system mode", "Ignore client system mode"; compiler "Client system prompt mode". Decide: which capability owns the runtime behavior (harness?) and keep only the manifest surface in compiler and the request handling in ux-openai-server.
- [ ] 1.2 **Path containment, unique names, sidecar validity and spec drift are specced in both skills and compiler.** Spec: skills "Path skills stay inside the agent project", "Unique skill names", "Sidecar must be well formed", "Spec drift is a warning"; compiler "Path skills stay inside the agent project", "Skill names are unique", "Sidecar manifest must be valid", "Spec drift warning". Decide: one owner per behavior.
- [ ] 1.3 **The step limit is specced in agent-core and compiler.** Spec: agent-core "Default step limit", compiler "Default turn limit", harness "Run-time turn limit override". Decide: one owner, and one name (step vs turn, see 2.17).

## 2. inference-client and agent-core

### Not implemented
- [ ] 2.1 **inference-client "Generation settings"**: docs list model id, max output tokens, temperature and reasoning effort (docs/design/inference-client.md:16-19). Code has no reasoning effort (crates/giggle-inference/src/types.rs:183-187); `openai_compatible_from_env` never sets max_tokens or temperature (crates/giggle-inference/src/lib.rs:117-120). Tests: model id only (crates/giggle-inference/src/openai_completions.rs:496, test-agents/proxyagent/e2e.sh:59-60). Decide: implement reasoning effort and a way to set the others; add tests.
- [ ] 2.2 **inference-client "Message content parts"**: images and reasoning are designed (docs/design/inference-client.md:19-20) but dropped on the wire (crates/giggle-inference/src/openai_completions.rs:120-156); status.md:60-61 says "not yet". Tests: none. Decide: implement.
- [ ] 2.3 **inference-client "Reasoning deltas"**: docs/design/inference-client.md:21-23; Thinking* events exist (crates/giggle-inference/src/event.rs:19-73) but the decoder never emits them (crates/giggle-inference/src/openai_completions.rs:262-373). Tests: none. Decide: implement.
- [ ] 2.4 **inference-client "Cached and reasoning token accounting"**: docs/design/inference-client.md:45-46; cached tokens are read (crates/giggle-inference/src/openai_completions.rs:366) but Usage has no reasoning tokens (crates/giggle-inference/src/types.rs:161-167). Tests: none for either. Decide: implement reasoning tokens; add a cached-token test.
- [ ] 2.5 **inference-client "Final stop reason"**: docs include refusal (docs/design/inference-client.md:23-24); StopReason has none (crates/giggle-inference/src/types.rs:172-178), and any unknown finish_reason, including `content_filter`, maps to Stop (crates/giggle-inference/src/openai_completions.rs:410-414). Tests: length and tool use only. Decide: implement refusal and decide what `content_filter` maps to.
- [ ] 2.6 **inference-client "Opaque provider data carried through"**: docs/design/inference-client.md:26-30; only an unused `thinking_signature` exists (crates/giggle-inference/src/types.rs:137). Tests: none. Decide: implement.
- [ ] 2.7 **inference-client "Anthropic Messages adapter"**: named a first candidate (docs/design/inference-client.md:31-34) but left open at :94-95; status.md:62-63 "not yet". Code: only openai_completions (crates/giggle-inference/src/lib.rs:9-11). Decide: implement, or settle the open question and change the spec.
- [ ] 2.8 **inference-client "Adapter selected for the model"**: docs/design/inference-client.md:84; Endpoint is hard-wired to OpenAiCompletions (crates/giggle-inference/src/lib.rs:69-73, 106-107). Tests: none. Decide: implement (with the provider/model registry, status.md:62-63).
- [ ] 2.9 **inference-client "Model capabilities"**: docs/design/inference-client.md:35-38, 64-65; context_window/max_tokens are always None (crates/giggle-inference/src/lib.rs:114-115), no capability query. Decide: implement.
- [ ] 2.10 **inference-client "Error categories" and "Retryable errors marked"**: docs/design/inference-client.md:39-41; errors are free text only, ErrorReason is Aborted|Error (crates/giggle-inference/src/event.rs:85-88). Tests: only "message contains 401" / unreachable gives 502 (test-agents/proxyagent/e2e.sh:90-101). Decide: implement.
- [ ] 2.11 **inference-client "Retry with backoff" and "Retry-after hint honored"**: docs/design/inference-client.md:42-44, 89; one attempt only (crates/giggle-inference/src/openai_completions.rs:160-176). Decide: implement (fallback across providers is open at :101-102).
- [ ] 2.12 **inference-client "Token estimation before a call"**: docs/design/inference-client.md:46-47; status.md:64-65 "not yet". Code: none. Decide: implement.
- [ ] 2.13 **agent-core "Tool input validated against its schema"**: docs/design/agent-core.md:22-24; only unparseable JSON is rejected (crates/giggle-core/src/lib.rs:486-491). Tests: none in core for either path. Decide: implement schema validation; add a test for invalid JSON.
- [ ] 2.14 **agent-core "Per-tool timeout"**: docs/design/agent-core.md:25-26 (default open at :105); tools are awaited with no timeout (crates/giggle-core/src/lib.rs:492-512). Decide: implement, and choose the default.
- [ ] 2.15 **agent-core "Tool progress events"**: docs/design/agent-core.md:30 (open at :101-102); status.md:96 "not yet". Code: none. Decide: implement.
- [ ] 2.16 **agent-core "Stop at the token budget"**: docs/design/agent-core.md:37-39 (also plugins.md:157-158, budgets as a plugin). Code: none. Decide: core limit or a plugin that can end a run.
- [ ] 2.18 **agent-core "Interception after each model call"**: docs/design/agent-core.md:40-42; AgentHooks has prepare_request, before_tool_call, after_tool_call only (crates/giggle-core/src/lib.rs:130-152); status.md:99 lists finishTurn/prepareNextTurn "not yet". Decide: implement, or change the spec if pi's hooks cover it.
- [ ] 2.19 **Abort, across layers.** Specs: inference-client "Cancellation"; agent-core "Abort stops the model request", "Abort signals running tools", "Aborted runs finish with the aborted stop reason", "Aborted runs return their messages". Docs: one cancellation signal per run, stopping requests at once and signalling tools with a grace period (docs/design/agent-core.md:32-36, 61-64; docs/design/inference-client.md:48, 63-64). Code: abort is dropping the event stream only; the producer notices on its next send (crates/giggle-core/src/lib.rs:239-249; crates/giggle-inference/src/openai_completions.rs:160, 177-190); tools are not signalled and are still awaited (crates/giggle-core/src/lib.rs:445-458); StopReason::Aborted and ErrorReason::Aborted are never produced; agent_end can't reach a dropped consumer. Tests: none. Decide: implement a signal (or accept stream-drop, see 2.20), plus the open question on keeping a partial assistant message (docs/design/agent-core.md:99-100).

### Contradictions
- [ ] 2.21 **inference-client "Message content parts"**: docs make "tool result" a content part (docs/design/inference-client.md:19-20); code makes it a message role, ToolResultMessage (crates/giggle-inference/src/types.rs:114-120), as pi does. Tests: types.rs:202-225 lock in the role shape. Decide: change the spec or the code.
- [ ] 2.22 **agent-core "Tool failure becomes a tool result"**: docs/design/agent-core.md:26-27; tools are only asked to return errors (crates/giggle-core/src/lib.rs:73-76), and a panic kills the run task (:452-457) with no agent_end. Tests: error results only. Decide: does "failure" include panics?
- [ ] 2.23 **agent-core "Run finished event carries the stop reason"**: docs/design/agent-core.md:31; agent_end carries only messages (crates/giggle-core/src/lib.rs:232-234); the UX reads the stop reason off the last message (crates/giggle-ux-openai/src/lib.rs:302-316). Decide: change the spec or add the field.

### Doc conflicts
- [ ] 2.17 **"Turn" means two things.** Glossary: a step is one model call plus tools, a turn is one user input containing one run (docs/design/glossary.md:99-101, 115-117). status.md:70-73, 82-84, plugins.md:24-25 and the pi event names use "turn" for a step (`turn_start`, `turn_end`, `max_turns`, "stopped after N turns"); test-agents/pluginagent/e2e.sh:34-51 sees two turn_start events in one run. This also clashes with the planned harness turn hooks (3.13). Decide: reconcile the glossary with the pi event names.
- [ ] 2.20 **Cancellation signal vs dropping the stream**: docs/design/agent-core.md:32, 61-64 and inference-client.md:48 describe a signal; docs/status.md:360 says abort is by dropping the stream. Decide: which is the contract (then 2.19).
- [ ] 2.24 **agent-core "Parallel-safe tools run concurrently"**: design runs only parallel-safe tools concurrently (docs/design/agent-core.md:23-25); status.md:76-78 and the code run every batch in parallel, and one Sequential tool serializes the whole batch (crates/giggle-core/src/lib.rs:441-458; tests :820-868). Decide: opt-in (design) or opt-out (pi, as built).

### Untested
- [ ] 2.25 **inference-client "Non-streaming calls are the collected stream"**: `complete()` exists (crates/giggle-inference/src/lib.rs:38-65) but nothing calls or tests it.
- [ ] 2.26 **agent-core "Run returns the messages it added"**: agent_end.messages (crates/giggle-core/src/lib.rs:261-367) is never asserted (tests :748-818 check the event kind only).
- [ ] 2.27 **agent-core "Tool execution end events in call order"**: status.md:364; crates/giggle-core/src/lib.rs:460-469; no test with calls finishing out of order.
- [ ] 2.28 **agent-core "Step finished event"**: turn_end's usage and toolResults (crates/giggle-core/src/lib.rs:227-230, 331-362) are never asserted.
- [ ] 2.29 **Default step limit of 16**: agent-core "Default step limit", compiler "Default turn limit"; crates/giggle-core/src/lib.rs:23, crates/gigglefactory/src/main.rs:122, 250-253. Every test sets the limit explicitly, and a manifest `max_turns` (skillagent sets 8) is never shown to take effect.
- [ ] 2.30 **agent-core "Tool interception skipped for unknown tools and invalid arguments"**: status.md:90-91; crates/giggle-core/src/lib.rs:486-520; only unknown tools are tested (:1026-1037).

### Undocumented
- [ ] 2.31 **INFERENCE_* parsing**: empty or whitespace-only values count as missing, and a trailing `/` is trimmed from INFERENCE_BASE_URL (crates/giggle-inference/src/lib.rs:98-103; tests :128-153). Decide: document it.
- [ ] 2.32 **Failed empty assistant messages are left out on replay** (crates/giggle-inference/src/openai_completions.rs:71-78). Tests: none. Decide: document and test.
- [ ] 2.33 **A stream closed without `[DONE]` finishes normally** (crates/giggle-inference/src/openai_completions.rs:218-219). Tests: none. Decide: document and test.
- [ ] 2.34 **A stream with neither done nor error becomes stop reason error** (crates/giggle-inference/src/lib.rs:62-64; crates/giggle-core/src/lib.rs:408-413). Tests: none.
- [ ] 2.35 **A model failure before the stream starts still gets message_start/message_end** (crates/giggle-core/src/lib.rs:414-421; test :1063-1073). Decide: document it.
- [ ] 2.36 **A block with no reason gives the text "blocked"** (crates/giggle-core/src/lib.rs:505). Tests: none.
- [ ] 2.37 **At the step cap, the last message's tool calls are not run** (crates/giggle-core/src/lib.rs:314-321; covered indirectly by :890-906). Decide: document it.

## 3. harness

### Not implemented
- [ ] 3.1 **"Replace mode" and "Ignore mode"** (also compiler "Client system prompt mode", ux-openai-server "Replace client system mode" / "Ignore client system mode"): named in docs/design/ux.md:92-96 and compiler.md:23; ClientSystemPrompt has only Append (crates/giggle-harness/src/lib.rs:230-235) and the compiler rejects the others (crates/gigglefactory/src/main.rs:220-226). Tests: rejection only (test-agents/promptagent/e2e.sh:80-89). Decide: implement (after 3.17 defines them).
- [ ] 3.2 **"Tools for each run"**: docs/design/harness.md:26-28 (core skills' tools, the activation tool, active skills' tools); only the `skill` tool exists (crates/giggle-harness/src/lib.rs:327-333). Decide: implement with core skills and skills that bring tools.
- [ ] 3.3 **Sessions: "Session lifecycle", "Session state", "One run per turn", "Pluggable session storage", "Session interface for UX adapters"**: docs/design/harness.md:16-23, 70-72, 92-102; docs/design/ux.md:36-37. Code: AgentDefinition::run is stateless (crates/giggle-harness/src/lib.rs:256-271); status.md:154-155. Decide: implement (default storage open at harness.md:123-124).
- [ ] 3.4 **"Context assembly"**: docs/design/harness.md:24-26; only instructions and catalog (crates/giggle-harness/src/lib.rs:301-316). Decide: implement with sessions.
- [ ] 3.5 **"Lifecycle hook points"**: session, turn, model-call, tool-call, compaction and error hooks for plugins and active giggle skills (docs/design/harness.md:29-35); only on_event plus model/tool hooks for plugins exist (crates/giggle-harness/src/plugin.rs:20-48). Decide: implement.
- [ ] 3.6 **"Turn hooks bracket the run"**: docs/design/harness.md:92-102; core turn events are per model call (see 2.17). Decide: implement with sessions.
- [ ] 3.7 **Compaction: "Compaction near the context window", "Default compaction strategy", "Swappable compaction strategy", "Compaction hooks"**: docs/design/harness.md:31-32, 38-44; plugins.md:39-41. Code: none. Decide: implement.
- [ ] 3.8 **"Structured spans" and "Default log output"**: docs/design/harness.md:45-48; servers write ad hoc eprintln! lines (status.md:156-157, 337). Decide: implement (status.md next step 3).
- [ ] 3.9 **"Build-time and run-time configuration merge"** (also compiler "Run-time deployment settings"): environment variables or a config file, including log level and limits (docs/design/harness.md:49-52; compiler.md:90-94). Code: INFERENCE_* env vars and a `--max-turns` flag only (crates/gigglefactory/templates/agent/main.rs.tmpl:55-66; crates/giggle-ux-openai/src/lib.rs:61-64). Decide: implement, or drop the config file from the docs.
- [ ] 3.10 **"Turn cancellation"** (also ux-adapters "Cancellation becomes an abort", ux-cli "Cancellation aborts the turn"): docs/design/harness.md:53-55; ux.md:19, 107-108. Code: stream drop only; no CLI Ctrl+C handling (status.md:190). Decide: implement (depends on 2.20).
- [ ] 3.11 **"Second input during a running turn"**: reject, queue or abort (docs/design/harness.md:55-56; default open at :125-126). Code: none. Decide: implement and choose the default.

### Doc conflicts
- [ ] 3.12 **"Run-time turn limit override"**: limits come from env or a config file (docs/design/harness.md:49-52) vs a `--max-turns` flag (docs/status.md:143, 270-271; crates/gigglefactory/templates/agent/main.rs.tmpl:66). Tests: test-agents/skillagent/e2e.sh:77-80; test-agents/cliagent/e2e.sh:55-57. Decide: is a flag acceptable run-time configuration?
- [ ] 3.17 **Replace and ignore are never defined**: docs/design/ux.md:92-96 and compiler.md:23 name them; only append is described. The specs read replace as "client text replaces the agent prompt" and ignore as "client text is dropped". Decide: define both, including replace with no client text and whether replace keeps the skill catalog.

### Undocumented
- [ ] 3.13 **Several client system texts are joined with a blank line** (crates/giggle-harness/src/lib.rs:280-287; test :465-471). Docs (status.md:210-213) give no separator. Decide: document it.
- [ ] 3.14 **With skills but no instructions, the prompt starts with a blank line before the skills note** (crates/giggle-harness/src/lib.rs:303-311). Tests: none. Decide: accept and test, or trim.

## 4. skills

### Not implemented
- [ ] 4.1 **"Spec skill references and assets" and "Spec skill scripts"**: docs/design/skills.md:153-160; the tool returns only the body (status.md:146-148). Decide: implement (status.md next step 1; sandboxing open at skills.md:282).
- [ ] 4.2 **"Giggle skill session handle"**: docs/design/skills.md:210-220; harness.md:73-77; `activate(input)` only (crates/giggle-harness/src/lib.rs:50-54). Decide: implement (scope open at harness.md:132-133).
- [ ] 4.3 **`dependsOn` is never enforced** (skills "Skill crates included by moon project id", plugins "Plugin crates by moon project id"): docs say the agent lists the project in dependsOn (docs/design/skills.md:245-247; plugins.md:119-122; glossary.md:66-72); the compiler resolves any id (crates/gigglefactory/src/moon.rs:29-50; crates/gigglefactory/src/skills.rs:191-194; crates/gigglefactory/src/plugins.rs:79-83). Decide: enforce, or document it as a moon convention only.
- [ ] 4.4 **Paths that leave the agent project are accepted** (skills and compiler "Path skills stay inside the agent project", plugins "Inline plugins"): docs/design/skills.md:254-255, status.md:238, plugins.md:99-102; `project.join(path).canonicalize()` with no containment check (crates/gigglefactory/src/skills.rs:159-162; crates/gigglefactory/src/plugins.rs:122-125). Tests: none. Decide: reject paths outside the project, or change the spec.
- [ ] 4.5 **"Dynamic skills" and "One activation tool for every kind of skill"**: docs/design/skills.md:69-78; glossary.md:40-43. Code: static skills only. Decide: implement (deferred, status.md:152-153, 402-403).
- [ ] 4.6 **"Core skills"**: docs/design/skills.md:259-271; overview.md:111. Code: none. Decide: which ship first (open at skills.md:283).

### Doc conflicts
- [ ] 4.7 **"Embed library holds raw files only"**: skills.md:136-139 and glossary.md:76 say include_str! for text and include_bytes! for binary; code and status.md:161-162 use include_bytes! for everything (crates/gigglefactory/src/skills.rs:384; skills/pirate-voice/src/lib.rs:11). Decide: drop the include_str! mention, or embed text as str.

### Untested
- [ ] 4.8 **"Skill name rules"**: over 64 characters, and leading or trailing hyphens (crates/giggle-harness/src/skill.rs:86-102; tests :138-155 don't cover them).
- [ ] 4.9 **"Description rules"**: over 1024 characters (crates/giggle-harness/src/skill.rs:73-76).
- [ ] 4.10 **Unique skill names** (skills and compiler): path/path, path/project and the run-time catalog check (crates/gigglefactory/src/skills.rs:152-154, 175-177; crates/giggle-harness/src/lib.rs:102-104); only project/project is tested (crates/gigglefactory/src/skills.rs:547-548).
- [ ] 4.11 **"Static skills embedded unmodified"**: nothing checks that non-SKILL.md files (e.g. word-stats' scripts/stats.sh) reach the binary (crates/gigglefactory/src/skills.rs:378-387).
- [ ] 4.12 **Sidecar validity** (skills "Sidecar must be well formed", compiler "Sidecar manifest must be valid"): unknown fields and a `default` not among the giggle skills (crates/gigglefactory/src/skills.rs:75-82, 222-237). Tests: none.
- [ ] 4.13 **"Choosing a giggle skill by name"**: an explicit valid `giggle = "v1"` (crates/gigglefactory/src/skills.rs:238-255); e2e covers the default, "spec" and an unknown name only.
- [ ] 4.14 **"Unknown giggle skill rejected"** on a skill with no giggle.toml (crates/gigglefactory/src/skills.rs:246-248); only the sidecar case is tested (test-agents/giggleskillagent/e2e.sh:69-76).
- [ ] 4.15 **"Only the chosen giggle skill is compiled in"** (crates/gigglefactory/src/skills.rs:403-408): no skill has two giggle skills.
- [ ] 4.16 **"Spec hash"**: the byte encoding (path, NUL, LE u64 length, bytes) is never checked against an independent computation (crates/gigglefactory/src/skills.rs:298-310; tests :434-446).
- [ ] 4.17 **Spec drift on `build`** (skills "Spec drift is a warning", compiler "Spec drift warning"): docs say check and build warn (docs/design/skills.md:203-205; compiler.md:62-64); only check is tested (test-agents/giggleskillagent/e2e.sh:63-67).
- [ ] 4.18 **"Giggle skills carry their spec"**: nothing checks the spec a giggle skill receives (crates/gigglefactory/src/skills.rs:405-407).
- [ ] 4.19 **"Skill crate chooses its implementation"**: no skill crate ships a giggle skill (crates/giggle-harness/src/lib.rs:64-77; status.md:315).

### Undocumented
- [ ] 4.20 **The catalog trims descriptions and XML-escapes &, <, >** (crates/giggle-harness/src/lib.rs:133-151; test :358-367). Decide: document it.
- [ ] 4.21 **Invalid embedded skills exit 1 ("invalid static skills")** while other startup failures exit 2 (crates/gigglefactory/templates/agent/main.rs.tmpl:59-62). Tests: none. Decide: document or align the exit code.

## 5. plugins

### Contradictions
- [ ] 5.1 **"Inline plugin file names"**: docs say "a Rust identifier" (docs/design/plugins.md:123-124); code requires lowercase snake_case starting with a letter, rejecting identifiers like `Policy` or `_x` (crates/gigglefactory/src/plugins.rs:112-121). Decide: change the spec or the code.
- [ ] 5.2 **"Startup failure stops the giggleagent"**: docs show `<agent>: plugin <name>: <message>` and call the inline plugin `tool-policy` (docs/design/plugins.md:106-107, 136-138; status.md:323-325); the label is the crate directory or file stem (`tool_policy`), not Plugin::name() (crates/gigglefactory/src/plugins.rs:43-49, 170-173), and plugin.rs:21-22 says name() is "as listed in the manifest". Tests: crate case only (test-agents/pluginagent/e2e.sh:71-75). Decide: which name operators see.

### Doc conflicts
- [ ] 5.3 **"Configuration from environment variables only"** vs plugin settings from env or a config file (docs/design/plugins.md:104-106 vs compiler.md:90-94). Code reads env only. Decide: reconcile (see 3.9).

### Not implemented
- [ ] 5.4 **"Logging pipeline extension" and "Logfire plugin"**: docs/design/plugins.md:31-32, 167-183. Code: none; no mock OTLP collector. Decide: implement (status.md next step 3; a generic OTel plugin is open at plugins.md:189-190).
- [ ] 5.5 **"Session and compaction events"**: docs/design/plugins.md:24-26. Code: none. Decide: implement with sessions.

### Untested
- [ ] 5.6 **"Change a model request"** and prepare_request chaining in PluginChain (crates/giggle-harness/src/plugin.rs:90-108); only the core hook and after_tool_call chaining are tested.
- [ ] 5.7 **"Observe every agent event"** before the UX adapter sees it (crates/giggle-harness/src/lib.rs:264-270): the order relative to the adapter is never checked.
- [ ] 5.8 **"No adapter skips the plugins"**: only the CLI is tested with plugins; the OpenAI server is not (crates/giggle-ux-openai/src/lib.rs:110).
- [ ] 5.9 **audit-log path errors**: an empty value and an unopenable path (plugins/audit-log/src/lib.rs:17-35); only "unset" is tested.
- [ ] 5.10 **audit-log appends across runs** (plugins/audit-log/src/lib.rs:31-34; docs say "writes" in plugins.md:134-135, "appends" in status.md:328-330); tests always use a fresh file.
- [ ] 5.11 **audit-log survives write failures** (plugins/audit-log/src/lib.rs:53-55; status.md:341-343).
- [ ] 5.12 **tool-policy with several names and whitespace** (test-agents/pluginagent/plugins/tool_policy.rs:20-28); e2e uses one name.
- [ ] 5.13 **An inline plugin failing at startup** (exit 2 and its label) is untested (see 5.2).

### Undocumented
- [ ] 5.14 **Startup order**: plugins are built after the INFERENCE_* check (exit 2) and skill validation (exit 1), in manifest order, and the first failure exits (crates/gigglefactory/templates/agent/main.rs.tmpl:55-62, 72). Decide: document it.

## 6. compiler

### Not implemented
- [ ] 6.1 **"New command"** and **"Run command"**: docs/design/compiler.md:33, 37; only build, check and spec-hash exist (crates/gigglefactory/src/main.rs:42-63); status.md:288. Decide: implement (watch mode open at compiler.md:112).
- [ ] 6.2 **"Reproducible builds"**: docs/design/compiler.md:83-87; no Cargo.lock for the generated crate (status.md:282-284). Decide: implement (lock location open at compiler.md:104-105).

### Contradictions
- [ ] 6.3 **"Generated project depends on the matching layer crates"**: docs say layer crates at the compiler's version (docs/design/compiler.md:71-72); code uses path dependencies on `<workspace root>/crates` (crates/gigglefactory/templates/agent/Cargo.toml.tmpl:13-16; crates/gigglefactory/src/main.rs:239-247), a spike shortcut (status.md:278-281). Decide: how the layer crates get published or versioned.

### Doc conflicts
- [ ] 6.4 **"Generated startup code" and the default model**: compiler.md:76-78 and harness.md:49-50 say the build bakes in a default model; compiler.md:25 and ux.md:89-91 say the model id is run-time only. Code requires INFERENCE_MODEL (crates/giggle-inference/src/lib.rs:103-105; test-agents/promptagent/e2e.sh:72-78). Decide: is there a manifest default model?

### Untested
- [ ] 6.5 **"Skill not found is an error"**: a missing skill directory (crates/gigglefactory/src/skills.rs:159-162); only a missing SKILL.md is tested (test-agents/skillagent/e2e.sh:110-118).
- [ ] 6.6 **"Optimized builds"**: `build --release` (crates/gigglefactory/src/main.rs:48-50, 198-208) is never run.
- [ ] 6.7 **"Moon project ids"**: a project outside a moon workspace (crates/gigglefactory/src/moon.rs:12-27); the root is required even with no project entries (crates/gigglefactory/src/main.rs:239). Decide: add a test, and whether such projects should work outside moon.
- [ ] 6.8 **"Manifest file"**: a missing or unparsable giggleagent.toml (crates/gigglefactory/src/main.rs:169-173).
- [ ] 6.9 **"Self-contained giggleagent"**: docs/design/overview.md:24-26, 94-96; compiler.md:98. Every e2e runs inside the repo. Decide: add a test from a clean directory or container.

### Undocumented
- [ ] 6.10 **Agent names must match `[a-z][a-z0-9_-]*`** ("invalid agent name"; crates/gigglefactory/src/main.rs:443-454). Tests: none. Decide: document it.
- [ ] 6.11 **Manifest strictness**: unknown fields rejected (crates/gigglefactory/src/main.rs:65-73), `max_turns = 0` rejected (:251-253), `--max-turns 0` rejected (:375), non-UTF-8 instructions rejected (:232-233). Tests: none. Decide: are these part of the contract?
- [ ] 6.12 **Command output formats**: `check` also prints `instructions: …`, `plugins: …` and `ok: <project> is valid` (crates/gigglefactory/src/main.rs:145-152, 287-292); warnings go to stderr as `gigglefactory: warning: …` (:161-165); `build` prints the binary path on stdout (:215). Tests rely on these (proxyagent, pluginagent and giggleskillagent e2e). Decide: document them.
- [ ] 6.13 **A missing INFERENCE_* variable exits 2 with `missing required environment variable X`** (crates/gigglefactory/templates/agent/main.rs.tmpl:55-58; test-agents/proxyagent/e2e.sh:103-109, promptagent/e2e.sh:72-78). Decide: document it as the contract.

## 7. ux-adapters

### Not implemented
- [ ] 7.1 **Responses API, TUI, A2A and ACP adapters** (one requirement each): docs/design/ux.md:83, 131-138; status.md:189, 222-224. Decide: order and priority.

### Doc conflicts
- [ ] 7.2 **"CLI-first agent without a message prints usage"**: ux.md:59-61 says usage and exit 2 unconditionally; status.md:191-192 and the code check INFERENCE_* first (crates/gigglefactory/templates/agent/main.rs.tmpl:54-58; crates/gigglefactory/src/main.rs:402-404). Tests: with env set only (test-agents/cliagent/e2e.sh:47-49). Decide: change the order or the spec.
- [ ] 7.3 **"Subcommands of absent adapters rejected"**: stated only in status.md:21 (test-agent table) and implied by ux.md:55; clap rejects them (crates/gigglefactory/src/main.rs:384-386; test-agents/cliagent/e2e.sh:43-45). Decide: state it in ux.md.

### Untested
- [ ] 7.4 **"Duplicate adapters rejected"** (crates/gigglefactory/src/main.rs:333-335).
- [ ] 7.5 **"Overlapping subcommands rejected"** and **"At most one message owner"** (crates/gigglefactory/src/main.rs:336-353): unreachable with the hard-coded adapter table (:104-119); needs a unit test over a fake table.
- [ ] 7.6 **"Message takes precedence"**: `-m` together with a subcommand (crates/gigglefactory/src/main.rs:412-417).
- [ ] 7.7 **"Subcommand runs when given"**: no test runs `serve` explicitly (crates/gigglefactory/src/main.rs:421-429).
- [ ] 7.8 **"Agent-wide flags work everywhere"**: `serve --max-turns N` (crates/gigglefactory/src/main.rs:375).

### Undocumented
- [ ] 7.9 **`ux = []` is rejected** (crates/gigglefactory/src/main.rs:322-327; test-agents/cliagent/e2e.sh:59-71). Decide: document it.

## 8. ux-openai-server

### Not implemented
- [ ] 8.1 **"Client authentication"**: docs/design/ux.md:20-21; none (status.md:222), and test-agents/proxyagent/e2e.sh:82-84 asserts a client Authorization header is ignored. Decide: implement (env var name and status code unspecified), then revisit that test.

### Untested
- [ ] 8.2 **"Listen address"**: `--listen` and the 127.0.0.1:8080 default (crates/giggle-ux-openai/src/lib.rs:61-64); only GIGGLEAGENT_LISTEN is used in tests.
- [ ] 8.3 **"Chat completion"**: `finish_reason` and JSON `usage` (crates/giggle-ux-openai/src/lib.rs:137-151, 332-338) are never asserted.
- [ ] 8.4 **"Usage adds up every model call"** (crates/giggle-ux-openai/src/lib.rs:229-251, 297-299): tests only check usage > 0.
- [ ] 8.5 **"Stream shape"**: the final chunk's `finish_reason` (crates/giggle-ux-openai/src/lib.rs:280-325).
- [ ] 8.6 **"Abort on client disconnect"** (crates/giggle-ux-openai/src/lib.rs:124-133): e.g. disconnect mid-stream and check mock-inference gets no second request.
- [ ] 8.7 **"Mid-stream errors end the stream"** (crates/giggle-ux-openai/src/lib.rs:302-321): only non-streaming errors are tested.

### Undocumented
- [ ] 8.8 **Request validation**: 400 `invalid_request_error` for invalid JSON, empty or missing `messages`, unsupported roles (including `tool`), or a last non-system message that isn't `user`; 502 "the agent ended without a reply" (crates/giggle-ux-openai/src/lib.rs:96-109, 160-164, 180-205). Tests: a unit test for the last message only. Decide: document it.
- [ ] 8.9 **Response details**: `model` is the agent's name; `/v1/models` has `owned_by: "gigglefactory"` and `created: 0`; content-part arrays are joined with "\n" (crates/giggle-ux-openai/src/lib.rs:88-91, 143, 217-227, 271). Decide: document them.
- [ ] 8.10 **Startup line and request `tools`**: the stderr line `<name>: listening on http://<addr>` that every e2e waits for (crates/giggle-ux-openai/src/lib.rs:73-76; test-agents/e2e-lib.sh); bind failure exits 1 (:65-70); request `tools` are silently ignored (:176-214), an open question at ux.md:142-144. Decide: document the line; decide whether client `tools` should be rejected.

## 9. ux-cli

### Untested
- [ ] 9.1 **"Exit 2 on an empty message"** (crates/giggle-ux-cli/src/lib.rs:41-45).
- [ ] 9.2 **"One exchange per invocation"** (crates/giggle-ux-cli/src/lib.rs:58-62).
- [ ] 9.3 **"Message is never mistaken for a subcommand or flag"**: `-m serve` on an agent that also has `serve` (crates/giggle-ux-cli/src/lib.rs:23).

### Undocumented
- [ ] 9.4 **CLI details**: trailing newlines are stripped from the message (crates/giggle-ux-cli/src/lib.rs:41); a newline goes to stdout before tool lines and at the end (:136-143); an unreadable stdin exits 2 (:33-36); errors print as `<agent>: error: <msg>` (:49). Tests: newline handling (:192-221). Decide: document them.
