# gigglefactory docs

## Status

[status.md](status.md) is the record of where the code stands relative to the
design. It lists what each layer has built and what it has deferred, the
spike shortcuts still to fix, the test agents, and the next steps.

## Design

The design docs describe what gigglefactory builds and how the pieces fit
together. They are drafts and come before the code. Read them in this order:

1. [Overview](design/overview.md): what gigglefactory is, build time and run
   time, the four layers, and the component map.
2. [Glossary](design/glossary.md): the terms used everywhere, including
   *giggle skill* and *giggleagent*.
3. The four layers, from the bottom up:
   1. [Inference client](design/inference-client.md)
   2. [Agent core](design/agent-core.md)
   3. [Harness](design/harness.md)
   4. [UX layer](design/ux.md)
4. What attaches to the harness:
   - [Skills](design/skills.md): spec skills, giggle skills and the embed
     library.
   - [Plugins](design/plugins.md): harness middleware.
5. [Compiler](design/compiler.md): how an agent project becomes a
   giggleagent.

Each doc ends with its open questions.
