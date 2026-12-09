# Current architecture

This document records implemented ownership and data flow. Exact behavior belongs to the linked contracts, source, tests, generated artifacts, and command help.

## System

```text
e (e-agent) --------> e-tui -------------> e-runtime
   |                                           ^
   +-------------------------------------------+
   |                                           |
   +----------------> e-server library -------+
                          ^
                          |
e-server (e-agent) -------+

Native backend modules in e-server:
DSH host <-> bridge/ <-> WebSocket <-> dsh
Pi process <---------- JSONL stdio <-> pi
Codex app-server <---- JSONL stdio <-> codex
Antigravity ACP <----- JSONL stdio <-> antigravity
```

## Rust workspace

- `e-runtime` owns headless requests, semantic events, capability descriptions, binding and operation envelopes, and bounded worker channels. It has no workspace dependency.
- `e-tui` owns event projection, frontend state, interaction, rendering, and terminal scheduling. The workspace runner starts shared terminal graphics negotiation after terminal setup. The frontend input owner handles replies, and the terminal owner composes both formula and image overlays after text-only presentation capture. A bounded worker prepares visible conversation images through an application-owned file loader. Preview effects and presentation deadlines are frontend events, not backend facts. Image and syntax worker completion wakes the frame scheduler; live layouts use results only for matching source.
- `e-agent` owns the workspace runner, local conversation leases, backend activation, frontend config, clipboard, local shell, Preview file resolution, and execution-history recording. A conversation opens detached from its backend, including after a focused-pane reopen from the application's recent-conversation picker. The first eligible send can attach a ready worker without changing the conversation ID or clearing its durable transcript. Pi supports two independently owned panes; slot identities and creation reservations are separate from both local and native session identities. The runner independently probes adapter model directories without starting a conversation and keeps the last successful directory per backend in application storage. The shared model picker returns an agent-qualified selection. Selecting a pending route is local. To switch among attached Pi, Codex, and Antigravity conversations, the runner reserves an idle source, prepares a separate candidate, commits the binding, and retires the source. Antigravity always attaches a fresh session on this path. Binding epochs separate native event ownership from the durable conversation and its transcript. For Git workspaces, the application keeps project identity separate from execution location; a worktree switch retires the binding without replacing the conversation.
- The Pi module owns Pi RPC DTOs, bounded JSONL framing, native worker and process lifecycle, native metadata discovery, fork/clone, authentication, and fallback recovery. Its companion and SDK helper leave Pi as the credential, OAuth, resource reload, MCP, and native tool authority. Side questions use a separate tool-free request.
- The DSH module owns DSH wire conversion, WebSocket transport, service acquisition and release, bridge setup and cleanup. The application consumes semantic events instead of bridge DTOs.
- The Codex module owns app-server threads, streamed turns, interrupt settlement, approval conversion, and bounded native history export. Its headless factory checks workspace scope on resume and verifies constrained child launch policy. The Antigravity module owns ACP negotiation, catalog and prompt conversion, permission decisions, and the distinction between a prompt response and unsettled background work.
- The workspace runner relays binding-scoped approval decisions. It can reopen compatible Pi sessions and Codex threads and owns application history handoff; the native adapters still own native persistence and policy.
- Both executable targets (`e` and `e-server`) belong to the `e-agent` package and ship together. The `e-server` executable delegates its entry point to the `e-server` library, which depends only on `e-runtime` among workspace crates in production. Its four backend modules are isolated from one another. Normal interactive startup uses same-user local IPC for Codex, Pi, Antigravity and bounded DSH: the server actor holds the conversation lease, lazily launches the native worker through a backend-specific activation plan, records correlated events with the shared transcript implementation, and keeps the worker when clients disconnect. In shared Pi and Codex sessions the actor also owns ordinary after-turn queues; the frontend only projects their state. An explicit `EAGENT_SHARED_SESSION=0` selects the legacy in-process runner; a service failure is never an implicit fallback. Both runners use the application resume picker and its separate read-only presence watch; confirming another row in the shared frontend replaces the subscription, not the server-owned worker. The storage, artifact, and history implementations live in `e-server`; offline CLI access does not need to start the service.
- Runners release frontend state guards before external effects. Bounded workers progress native requests, events, and deadlines separately from terminal input and rendering. Local shell output remains frontend-ephemeral and never enters native prompts or history.

See [runtime and adapter contracts](specs/runtime-and-adapters.md), [interaction and session contracts](specs/interaction-and-sessions.md), and [presentation contracts](specs/presentation.md).

## Bridge

`bridge/` is the authoritative Node.js DSH plugin. It composes host services, owns socket/session lifecycles, projects bounded history, and routes client controls. `index.js` is composition and socket wiring; domain behavior stays in focused modules. The package copied into `crates/e-server/assets/bridge` is generated from this directory.

The hand-written DSH wire authority is `bridge/protocol-contract.json`. [Wire protocol](specs/wire-protocol.md), fixtures, package metadata, and adapter constants are derived from it. The bridge reports host evidence for shared input; the server owns the binding-scoped delivery ledger and decides whether to permit another send.

See [bridge contracts](specs/dsh-bridge.md).

## State and effects

Frontend semantic state is provider-neutral. Presentation caches and reveal progress are derived state. The application owns frontend filesystem, local process and clipboard effects, including scratch workspace allocation, Markdown link opening and the registry of Herdr editor panes it creates. The frontend owns displayed link hit regions and gesture arbitration; neither local file routing nor editor sessions depend on an attached backend. Adapters own native transport, lifecycle, credentials and provider persistence.

New conversations remain in memory until activation reserves application state. A reservation is not itself a saved transcript. Execution-history records are normalized before entering shared code and exclude model text, file contents, patches, and raw unknown payloads. Separately, the application captures live semantic transcript records in a private SQLite store for the workspace runner. The application can reopen those records by e ID or publish a bounded, readable index and part. The shared frontend keeps its composer checkpoints in a separate same-user store scoped to the explicit client identity and e ID; the server does not receive them. Binding commits can add centered notices to the local transcript; they are not native events or exportable history. Local history operations do not export or resume a native branch. The switch path publishes a bounded application history reference and delivers it on the next ordinary prompt. The application writes long composer pastes to the system temporary directory; the frontend inserts the resulting path as editable text without starting an adapter. Legacy file chips still reference immutable files in the conversation store, verified by the application for Preview and qualified submission.

`e-server` provides the headless delegation coordinator, SQLite task ledger, binding-scoped bridge, child workers, and result-delivery tracking. When explicitly selected, the legacy in-process runner in `e-agent` owns their lifetime, selects qualified launch options, chooses when to send a result, and projects child decisions and task progress into the owning pane. The shared Pi and Codex actors use the same coordinator and ledger for fresh Pi, Codex and Antigravity children and accept manual delegation on the current binding. The Codex parent owns the binding-scoped MCP endpoint; the Pi parent owns the binding-scoped companion endpoint and model alias snapshot. Both keep qualified child decisions across frontend disconnects and offer results on the idle owning binding. In the legacy runner, attached Pi, Codex, and Antigravity parents can launch fresh native sessions without changing bindings or creating panes. The Pi companion bridge, Streamable HTTP MCP, and manual `/delegate` command use the same coordinator. Pi acknowledges custom follow-ups through the companion; Codex and Antigravity confirm delivery through the correlated follow-up turn. Admission links each child to a separate application transcript that can be read without resuming it. The ledger separates child outcome, binding-scoped delivery and explicit recovery dismissal. It is inspectable without starting a backend. The live composer task strip does not persist labels or reflect result delivery. Successful child completions carry a bounded first-line preview to the owning frontend, directly in-process or as a sequenced session update. The frontend projects it into the live transcript; it does not become a stored parent record.

Compaction selection uses one user-wide route file shared by the Pi adapter and DSH bridge; each compaction captures the latest route, independently of session cwd. Its headless route schema belongs to `e-runtime`; native compaction reads and writes remain adapter-owned.

See [configuration and storage contracts](specs/configuration-and-storage.md).

## Repository operations

Generation and verification entry points live in `tools/`. Build, deployment, testing, troubleshooting, key mapping, performance, and demo-recording procedures live in `doco/guides/`; they explain workflows without duplicating architecture or contracts.

Doco owns all detailed project documentation and managed change packages, with one [documentation index](README.md). `readme/` contains only README assets and translations; obsolete documents are deleted rather than archived in the working tree. Document ownership is defined by [ADR-0001](decisions/0001-document-ownership.md).
