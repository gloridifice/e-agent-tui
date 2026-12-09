# Current architecture

This document records implemented ownership and data flow. Exact behavior belongs to the linked contracts, source, tests, generated artifacts, and command help.

## System

```text
 e -----> e-tui ---------> e-runtime
   |                           ^
   +-----> native adapters ---+
   +--------------------------+

DSH host <-> bridge/ <-> WebSocket <-> e-dsh
Pi process <---------- JSONL stdio <-> e-pi
Codex app-server <---- JSONL stdio <-> e-codex
Antigravity ACP <----- JSONL stdio <-> e-antigravity
```

## Rust workspace

- `e-runtime` owns headless requests, semantic events, capability descriptions, binding and operation envelopes, and bounded worker channels. It has no workspace dependency.
- `e-tui` owns event projection, frontend state, interaction, rendering, and terminal scheduling. The workspace runner starts shared terminal graphics negotiation after terminal setup. The frontend input owner handles replies, and the terminal owner composes both formula and image overlays after text-only presentation capture. A bounded worker prepares visible conversation images through an application-owned file loader. Preview effects and presentation deadlines are frontend events, not backend facts. Image and syntax worker completion wakes the frame scheduler; live layouts use results only for matching source.
- `e-agent` owns the workspace runner, local conversation leases, backend activation, frontend config, clipboard, local shell, Preview file resolution, and execution-history recording. A conversation opens detached from its backend, including after a focused-pane reopen from the application's recent-conversation picker. The first eligible send can attach a ready worker without changing the conversation ID or clearing its durable transcript. Pi supports two independently owned panes; slot identities and creation reservations are separate from both local and native session identities. The runner independently probes adapter model directories without starting a conversation and keeps the last successful directory per backend in application storage. The shared model picker returns an agent-qualified selection. Selecting a pending route is local. To switch among attached Pi, Codex, and Antigravity conversations, the runner reserves an idle source, prepares a separate candidate, commits the binding, and retires the source. Antigravity always attaches a fresh session on this path. Binding epochs separate native event ownership from the durable conversation and its transcript. For Git workspaces, the application keeps project identity separate from execution location; a worktree switch retires the binding without replacing the conversation.
- `e-pi` owns Pi RPC DTOs, bounded JSONL framing, native worker and process lifecycle, native metadata discovery, fork/clone, authentication, and fallback recovery. Its companion and SDK helper leave Pi as the credential, OAuth, resource reload, MCP, and native tool authority. Side questions use a separate tool-free request.
- `e-dsh` owns DSH wire conversion, WebSocket transport, service acquisition and release, bridge setup and cleanup. The application consumes semantic events instead of bridge DTOs.
- `e-codex` owns app-server threads, streamed turns, interrupt settlement, approval conversion, and bounded native history export. Its headless factory checks workspace scope on resume and verifies constrained child launch policy. `e-antigravity` owns ACP negotiation, catalog and prompt conversion, permission decisions, and the distinction between a prompt response and unsettled background work.
- The workspace runner relays binding-scoped approval decisions. It can reopen compatible Pi sessions and Codex threads and owns application history handoff; the native adapters still own native persistence and policy.
- Adapter crates are library-only and do not depend on each other or the TUI in production. The sole product executable is `e`.
- Runners release frontend state guards before external effects. Bounded workers progress native requests, events, and deadlines separately from terminal input and rendering. Local shell output remains frontend-ephemeral and never enters native prompts or history.

See [runtime and adapter contracts](specs/runtime-and-adapters.md), [interaction and session contracts](specs/interaction-and-sessions.md), and [presentation contracts](specs/presentation.md).

## Bridge

`bridge/` is the authoritative Node.js DSH plugin. It composes host services, owns socket/session lifecycles, projects bounded history, and routes client controls. `index.js` is composition and socket wiring; domain behavior stays in focused modules. The package copied into `crates/e-dsh/assets/bridge` is generated from this directory.

The hand-written DSH wire authority is `bridge/protocol-contract.json`. [Wire protocol](specs/wire-protocol.md), fixtures, package metadata, and adapter constants are derived from it.

See [bridge contracts](specs/dsh-bridge.md).

## State and effects

Frontend semantic state is provider-neutral. Presentation caches and reveal progress are derived state. The application owns frontend filesystem, local process and clipboard effects, including scratch workspace allocation, Markdown link opening and the registry of Herdr editor panes it creates. The frontend owns displayed link hit regions and gesture arbitration; neither local file routing nor editor sessions depend on an attached backend. Adapters own native transport, lifecycle, credentials and provider persistence.

New conversations remain in memory until activation reserves application state. A reservation is not itself a saved transcript. Execution-history records are normalized before entering shared code and exclude model text, file contents, patches, and raw unknown payloads. Separately, the application captures live semantic transcript records in a private SQLite store for the workspace runner. The application can reopen those records and the saved composer by e ID or publish a bounded, readable index and part. Binding commits can add centered notices to the local transcript; they are not native events or exportable history. Local history operations do not export or resume a native branch. The switch path publishes a bounded application history reference and delivers it on the next ordinary prompt. The application writes long composer pastes to the system temporary directory; the frontend inserts the resulting path as editable text without starting an adapter. Legacy file chips still reference immutable files in the conversation store, verified by the application for Preview and qualified submission.

`e-agent` owns cross-agent task admission, the SQLite ledger, child workers, and parent result delivery. Attached interactive Pi, Codex, and Antigravity parents can launch fresh sessions through those same native runtimes without changing bindings or creating panes. Delegation uses native permissions and routes child interactions to the owning pane. A binding-scoped loopback bridge exposes the Pi companion route and Streamable HTTP MCP; both use the same coordinator. Pi acknowledges native custom follow-ups through the companion. Codex and Antigravity confirm delivery through the correlated follow-up turn. The model-facing `e_delegate` tool and the manual `/delegate` command share the same admission and lifecycle. Admission links each child to a separate application transcript that its worker records and users can read without resuming it. The ledger separates child outcome, binding-scoped delivery, and explicit recovery dismissal. It is inspectable without starting a backend. The composer task strip is live, pane-owned presentation independent of the parent binding; it does not persist task labels or reflect result delivery.

Compaction selection uses one user-wide route file shared by the Pi adapter and DSH bridge; each compaction captures the latest route, independently of session cwd. Its headless route schema belongs to `e-runtime`; native compaction reads and writes remain adapter-owned.

See [configuration and storage contracts](specs/configuration-and-storage.md).

## Repository operations

Generation and verification entry points live in `tools/`. Build, deployment, testing, troubleshooting, key mapping, performance, and demo-recording procedures live in `doco/guides/`; they explain workflows without duplicating architecture or contracts.

Doco owns all detailed project documentation and managed change packages, with one [documentation index](README.md). `readme/` contains only README assets and translations; obsolete documents are deleted rather than archived in the working tree. Document ownership is defined by [ADR-0001](decisions/0001-document-ownership.md).
