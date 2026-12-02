# Implementation design

## 1. Baseline and goals

Worktree: the new sibling e-agent checkout, branch feat/e-agent, baseline `51f04452be57ada220a0ecdb1ac1749d99f1d691`. Original worktree remains untouched. Copied uncommitted research/index documents are planning inputs, not implemented contracts. Read current architecture and runtime/interaction/storage/presentation specs before changes.

Both adapters already export libraries but still depend on `e-tui`. `e-pi/src/main.rs` and `workspace_runner.rs` own Pi composition, terminal polling, shared state, local effects and native workers. `e-dsh/src/main.rs` similarly owns launcher, setup/clean and WebSocket composition. `e-tui/src/agent/*`, `action.rs`, and `runtime/ports.rs` currently mix reusable agent values with frontend-only effects. `SessionId` is an in-process pane identity, not durable conversation identity.

## 2. Overall approach

Create a downward-only graph: e-agent -> e-tui / adapters / e-runtime; e-tui and adapters -> e-runtime. e-runtime has no workspace dependencies. No new e-app/e-session/common crate. e-agent owns internal modules for CLI, composition, per-pane frontend state, external application effects, and future session/task coordination.

Extract genuinely headless contracts, not all of `e-tui::runtime`. Existing queues, Records, interaction, terminal scheduling, rendering and frontend reducers stay in e-tui. Common semantic agent messages and requests become e-runtime values; use temporary re-exports from e-tui to preserve source compatibility where they do not create cycles. Do not create duplicate competing message schemas merely to satisfy dependencies.

Move frontend-bearing Pi/DSH runner/effect modules into e-agent, adapting imports without rewriting native algorithms. Native library workers must not hold `RuntimeState` or use ratatui/crossterm. Replace their frontend-state reads with owned neutral inputs/state snapshots through the runtime boundary. Native authentication/companion assets and protocol interpretation remain in their original crates.

## 3. APIs and data model

Proposed public seam: a factory opens a native backend from an owned `LaunchRequest` and returns a `RuntimeHandle`. Requests/events are bounded owned values. The handle exposes command submission, an event receiver, independently signalled shutdown and awaited cleanup. Object-safe boxed futures or concrete channel handles are acceptable; do not use generic async traits behind an invalid dyn interface.

`LaunchRequest` includes runtime instance, cwd, optional opaque native continuation, initial route/policy and host-tool availability. Every event carries binding/epoch/operation correlation; native IDs are scoped by binding/run. Preserve current prompt admission versus run settlement semantics. An acknowledgment does not mean a tool/run finished. Errors distinguish unsupported, rejected, transport failure, cancellation and uncertain side-effect outcome.

Capability descriptors separate compiled implementation from live availability and carry constraints: resume, history export, handoff delivery, steering, questions/approvals, native child observation/control, and host-tool delivery. Missing support fails locally, not as an invented user prompt. e-runtime defines host-tool request/response values but never executes delegation itself.

Backend libraries own native DTOs, process/service connections, credentials via native APIs, native discovery and authoritative settlement. e-agent owns terminal composition, config/clipboard/local shell/artifact effects. e-tui contains no filesystem/process effects. UI locks are released before all waits. Request and event capacity is finite; shutdown bypasses ordinary backpressure. Preserve bounded fairness and deadline-driven idle behavior.

## 4. Algorithms and rules

1. Extract the neutral dependency closure to e-runtime; inspect imports rather than moving large frontend modules blindly.
2. Port Pi's native worker to that seam, with no TUI state dependency. Move its terminal runner and application effects into e-agent and preserve existing Pi paths.
3. Port DSH similarly; isolate service reference ownership, setup and clean from application CLI. Preserve DSH single-native-session restrictions until qualification supports more.
4. Register Pi/DSH in e-agent. Remove adapter `[[bin]]` entries AND `src/main.rs` auto-discovery; use explicit `autobins = false` for lib-only adapters. Move production logic before removing entry files. Refactor affected existing tests to match the new topology, retaining meaningful invariants at their owners without compatibility files or test-only production seams.
5. Set the workspace default to e-agent. Replace recovery commands with real eagent invocations. Keep explicit native selectors scoped to their chosen backend; application-ID resume is added by the history/switch changes.
6. Update non-test install/package/release scripts for the sole product executable and topological library packaging. Do not deploy, install globally, publish, or change the root README.

## 5. Fixed decisions and discretion

Fixed: one executable, named eagent; e-runtime is headless; adapters do not depend on TUI; no native credential ownership transfer; no standalone compatibility wrappers. Runtime-specific transport stays inside adapters. Existing native behavior must not be discarded to make the refactor compile.

Local discretion: module names, mechanical extraction boundaries, re-exports and equivalent channel helpers. Escalate fundamental conflicts, do not weaken acceptance. Record blockers here and in tasks. Protocol integration workers must coordinate before changing the shared API. The foundation worker owns root Cargo.toml/Cargo.lock and current-doc synchronization during the first parallel wave.

## 6. Verification and documentation impact

Run scoped Cargo checks and applicable existing tests, including migrated tests. For this cross-cutting change run workspace formatting and all-target Clippy after integration, not concurrently with other writers. Use Cargo metadata for actual bin targets and normal dependency edges. Verify eagent help/CLI without requiring model calls. Native runtime smoke work remains explicitly unverified until exercised.

Synchronize implemented boundaries into current architecture/runtime/storage contracts and development/release guides, not planned downstream features. Root README changes remain unauthorized. Keep this change active; no completion/archive operation.
