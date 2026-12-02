# e-agent-switching

## Purpose

Allow one durable eagent conversation to use different native agents through an explicit /agent operation while keeping native states separate and preserving one transcript.

## Scope and acceptance

- Depends on doco:e-agent-runtime and doco:e-agent-history; Codex/Antigravity routes depend on their adapter changes. DSH uses the converted native library with separately qualified capabilities.
- /agent opens a picker; /agent <agent> selects a registered instance; /model remains inside the active runtime. Unknown/ambiguous/unavailable selections fail locally. Agent/model identity is visible independently.
- New and resumed conversations open detached. `eagent resume <conversation-id>` and `--resume` restore e data only; the user never supplies a native ID or session path. Listing, viewing, selecting a backend and editing do not start a native process or connect to a service. The first actual send is the activation boundary. e owns native continuation resolution.
- Serve resume listings from indexed local metadata without reading transcript bodies, acquiring control leases, or discovering native sessions.
- Persist application conversation identity separately from native bindings. Switching back resumes compatible native state and supplies only missing history. Imported history is reference data, never replayed tools or higher-priority instructions.
- First implementation commits switches only when source work, queues, Records, approvals, local shell, native children, application tasks and result delivery are settled. Preparing/cancelling a switch never silently interrupts them.
- Failure before commit preserves the source and composer. Uncertain native acceptance requires recovery, never automatic prompt replay. Native snapshots cannot erase other agents' transcript segments.
- Qualify model marks/macros/default efforts by runtime context without silently reinterpreting legacy Pi/DSH selections. Preserve focused-pane isolation.
- No test changes, root README edits, completion or archive.

## Result

Pending — authorized after prerequisite interfaces/storage; no switch implementation delivered.
