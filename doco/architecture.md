# Current architecture

This document records implemented ownership and data flow. Exact behavior belongs to the linked contracts, source, tests, generated artifacts, and command help.

## System

```text
DSH host <-> bridge/ <-> WebSocket <-> crates/e-dsh ─┐
                                                     ├─> crates/e-tui
Pi child <-------- JSONL stdio ------> crates/e-pi ──┘
   ^ public companion extension          |
   └── native-auth refresh/context       └── JSONL stdio ──> Pi SDK auth helper
```

## Rust workspace

- `crates/e-tui` owns provider-neutral state, event projection, interaction, rendering, and runtime policy, including optional parent-child session ordering and resume presentation.
- `crates/e-dsh` owns DSH wire conversion, WebSocket transport, launcher/setup, and external effects.
- `crates/e-pi` owns Pi RPC DTOs, bounded JSONL framing, child lifecycle, native session discovery and ancestry normalization, native fork/clone orchestration, Pi-native authentication integration, and external effects. Authentication uses an embedded public-API companion extension for runtime context/refresh and a lazily started SDK helper for native provider interactions; Pi remains the credential and OAuth owner. The companion also exposes native resource reload and revision-checked MCP configuration inspection/writes. Pi retains MCP connection, tool, and credential ownership; the adapter supplies normalized modal metadata and refreshes catalogs only after native reload settles.
- Pi hosts up to two independent conversations through adapter-owned background session workers. Each conversation owns its process, adapter, authentication, history recorder, shell, discovery loader and frontend state. Bounded requests and frontend-identity-tagged events separate provider waits from terminal input and rendering. Shared workspace policy owns stable identities, creation reservations, focus and role changes, and the transient conversation-width ratio and divider capture; Pi owns candidate initialization and cleanup. One terminal transaction presents both conversation panes and the focused conversation's Preview. DSH retains its single-conversation runner.
- One-shot side questions use the Pi companion’s read-only branch projection and a separate, tool-free model request. The adapter correlates private results to ephemeral frontend transcript blocks outside prompt admission and execution history.
- Pi conversations support background delegation independently of the side-pane layout. The companion owns the switch, delegation guidance, tools, temporary child processes and native result callbacks. The Pi adapter projects shared frontend model marks and saved efforts for on-demand alias lookup. Session-tagged mode changes and task-display state cross into `e-tui`; children do not own frontend panes.
- `e-pi` owns configurable fallback error recovery after native Pi settlement, including retry budgets, cancellation, and countdown deadlines; `e-tui` only projects normalized retry progress.
- `e-pi` also owns optional Herdr status reporting through a bounded background CLI worker. It observes runtime and interaction state without changing Pi extensions or claiming native session-restore authority.
- `e-tui` owns the shared Tips registry, localized semantic segments, eligibility, phased deadline-driven presentation and composer decoration. Each adapter registers its own private definitions at composition and publishes normalized availability; the renderer does not select by backend identity.
- `e-tui` owns prompt-macro definitions, exact input expansion, completion, composer feedback, and Record-scoped temporary-route orchestration. Each Record binds its complete prompt and optional state; consumed steering successors inherit one original recovery baseline. Both adapters reuse ordinary prompt/command/skill effects and own dispatch-time state fences, native admission, and settlement normalization; rendering and storage do not interpret native identities.
- Both adapters depend on `e-tui`; they never depend on each other. Provider payloads do not cross adapter boundaries.
- Runners execute owned frontend effects only after releasing UI state guards. Shared scheduling and input policy remain in `e-tui`.
- Local `!` commands use provider-neutral admission/composite presentation in `e-tui`; each adapter owns noninteractive shell execution, temporary output capture, cancellation and background completion. Their bounded retained output remains frontend-ephemeral and never enters native agent prompts/history.

See [runtime and adapter contracts](specs/runtime-and-adapters.md), [interaction and session contracts](specs/interaction-and-sessions.md), and [presentation contracts](specs/presentation.md).

## Bridge

`bridge/` is the authoritative Node.js DSH plugin. It composes host services, owns socket/session lifecycles, projects bounded history, and routes client controls. `index.js` is composition and socket wiring; domain behavior stays in focused modules. The package copied into `crates/e-dsh/assets/bridge` is generated from this directory.

The hand-written DSH wire authority is `bridge/protocol-contract.json`. [Wire protocol](specs/wire-protocol.md), fixtures, package metadata, and adapter constants are derived from it.

See [bridge contracts](specs/dsh-bridge.md).

## State and effects

Frontend semantic state is provider-neutral. Presentation caches and reveal progress are derived state. Adapters own filesystem, process, clipboard, transport, and provider persistence effects. Execution-history records are normalized before entering shared code and exclude model text, file contents, patches, and raw unknown payloads.

Compaction selection uses one user-wide route file shared by the Pi adapter and DSH bridge; each compaction captures the latest route, independently of session cwd. Filesystem persistence remains adapter-owned and its data schema belongs to `e-tui`.

See [configuration and storage contracts](specs/configuration-and-storage.md).

## Repository operations

Generation and verification entry points live in `tools/`. Build, deployment, testing, troubleshooting, key mapping, performance, and demo-recording procedures live in `doco/guides/`; they explain workflows without duplicating architecture or contracts.

Doco owns all detailed project documentation and managed change packages, with one [documentation index](README.md). `readme/` contains only README assets and translations; obsolete documents are deleted rather than archived in the working tree. Document ownership is defined by [ADR-0001](decisions/0001-document-ownership.md).
