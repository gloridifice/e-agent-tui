# e-agent-switching

## Purpose

Allow one durable eagent conversation to use different native agents through the shared model picker while keeping native states separate and preserving one transcript.

## Scope and acceptance

- Depends on doco:e-agent-runtime and doco:e-agent-history; Codex/Antigravity routes depend on their adapter changes. DSH uses the converted native library with separately qualified capabilities.
- The shared picker selects agents and models. Unknown, ambiguous, or unavailable selections fail locally. Agent and model identity are visible independently.
- New and resumed conversations open detached. `eagent resume <conversation-id>` and `--resume` restore e data only; the user never supplies a native ID or session path. Listing, viewing, selecting a backend and editing do not start a native process or connect to a service. The first actual send is the activation boundary. e owns native continuation resolution.
- Serve CLI and interactive <code>/resume</code> listings from indexed local metadata without reading transcript bodies, acquiring control leases, or discovering native sessions. The picker can reopen a selected e conversation in the focused pane without starting a backend.
- Persist application conversation identity separately from native bindings. Switching back resumes compatible native state and supplies only missing history. Imported history is reference data, never replayed tools or higher-priority instructions.
- First implementation commits switches only when source work, queues, Records, approvals, local shell, native children, application tasks and result delivery are settled. Preparing/cancelling a switch never silently interrupts them.
- Failure before commit preserves the source and composer. Uncertain native acceptance requires recovery, never automatic prompt replay. Native snapshots cannot erase other agents' transcript segments.
- Qualify model marks/macros/default efforts by runtime context without silently reinterpreting legacy Pi/DSH selections. Preserve focused-pane isolation.
- Show one durable, conversation-local centered notice when a different agent actually attaches. List previously used agents in last-use order, excluding the destination. Keep notices out of native events, handoffs, and published history. See the [interaction contract](../../../specs/interaction-and-sessions.md#commands-and-model-selection).
- No test changes, root README edits, completion or archive.

## Result

Overall runtime round-trip verification remains pending; see the [execution tasks](work/tasks.md) for delivered behavior and verification.
