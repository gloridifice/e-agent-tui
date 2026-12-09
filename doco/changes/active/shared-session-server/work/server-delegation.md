# Server delegation extraction checkpoint

## Implemented

- Moved the live `Delegation` coordinator, the existing authenticated `/tasks` and `/mcp` bridge, and native child launch/execution into `e-server::delegation`. The default runner imports those implementations; there is no parallel coordinator or ledger. Task admission still writes through the conversation lease before starting a child. Call identity, target policy and settlement, cancellation, retry and capacity rules were not replaced.
- The same coordinator now stores pending child decisions as semantic data rather than TUI cards or input pages. It still validates reviewed approvals against the exact child binding and request ID, qualifies legacy Pi IDs and question IDs by task, and sends the matched answer only to the owning child. The default runner retains only the UI projection and task strip.
- `NativeDelivery` now shares the existing `Pending` → `Delivered` offer and `Consumed`/`Unreconciled` transitions. The default runner still chooses the idle owning binding and dispatches through its existing transcript/command port. It passes the correlated successful turn and settlement back to the delivery helper after capture. Pi's companion receipt path still uses the original coordinator. No schema or protocol fields changed.

## Gated shared Codex: manual ingress and child decisions

- Protocol v5 adds separate child decision snapshots, sequenced complete decision sets, and task-qualified answer actions. The actor keeps parent approvals/questions in their existing slots. Every child mutation is fenced by the connection, controller generation and current parent binding; the coordinator then checks the task's owner and exact child decision ID/key. Only the matching child's queue receives the response. The frontend keeps the complete set outside its parent decision state and presents one available card/page at a time.
- `/delegate codex <brief>` and `/tasks cancel <id>` use the real coordinator and the existing ledger under the shared actor's lease. The manual ingress is limited to a native-default Codex child in the validated parent workspace; it has no launch options or MCP. The actor progresses children while detached, offers one result at a time on the idle parent binding, and confirms consumption only after capture of the correlated successful result turn and settlement. Retirement cancels children and uses existing ledger recovery for unresolved work without replay.

## Gated shared Codex: managed ingress

- The parent registers the existing authenticated MCP bridge on thread start and resume. Each binding owns a fresh endpoint; retirement closes it. Delegation, status and cancellation require the current binding and a durably admitted live run. The coordinator derives the task ID from the binding's token, parent run and call ID, and uses the existing lease and ledger for idempotent admission.
- The advertised target is Codex only, in the parent's validated workspace. The actor rejects cross-backend and alternate-workspace arguments. It checks the executable and workspace, uses native-default policy, and lets the existing child worker confirm the exact requested model and effort before submitting the brief. The child does not inherit the bridge or parent guidance. Both ingress paths use the existing scoped decision and durable delivery logic.
- Cross-backend and worktree selection on the shared route, full task UI parity, and broader actor acceptance remain open. Task 2.3 stays active.

## Shared Pi and Codex child parity

- Both shared parents now resolve Pi, Codex and Antigravity children through the existing native workers and ledger. `e_capabilities` reports per-target executable availability and global task capacity. DSH remains unavailable. Both managed schemas accept a registered worktree of the saved Git project (`worktree`, or the compatibility `cwd` field); no path creates a checkout. IPC v16 adds manual `/delegate <agent> <brief>` through the same admission path, with native defaults in the current workspace and no launch flags.
- Child launches do not reuse the interactive route's elevated policy, bridge, history or credentials. Pi uses native project trust and an in-memory session without the application companion. Before sending the brief the coordinator checks the requested exact route/effort, and Pi must confirm a fresh idle attachment. Qualified Pi choices and native Codex/ACP reviews retain the task-scoped decision route; unsupported Pi confirmations or free-text decisions stop the child without an answer. Captured child history remains read-only and separate from the parent.
- The Pi companion's distinction is now ordinary-run-only admission, not a restricted target list. A result follow-up still cannot delegate, inspect or cancel through managed tools. Matching receipt and correlated native settlement are still required for result consumption. Shared Antigravity parent delegation is not enabled by this change.

## Verification

### Shared child parity

- Windows: `cargo check -p e-server --bin e-server -p e-agent --bin e --locked --offline` passed.
- `cargo test --locked --offline -p e-server --test pi_shared --target-dir ../e-shared-verify/target` passed. The deterministic native Pi parent dispatched Codex, rejected delegation from a result follow-up, and still consumed the result with native settlement and a matching receipt.
- Pi companion syntax check and `git diff --check` passed. The server architecture check reported a cycle between `storage::db` and `storage::tasks`, outside the delegation changes. No paid model calls were made.

### Managed MCP ingress and delivery (prior checkpoint)

- Windows: `cargo test -p e-server --test codex_native --target-dir ../e-shared-verify/target` passed. A deterministic native parent used the registered HTTP endpoint to discover the restricted tool, reject unsupported choices, and send the same `e_delegate` call twice. The fixture observed one managed child launch with the requested model and effort and native-default permissions, one task ID, and one correlated `Consumed` delivery after all frontends detached. The same run retained the manual-child and scoped-decision checks. It rejected new delegation while idle, closed the retired endpoint, rejected the retired token at the replacement endpoint, and denied the replacement binding access to the previous binding's task.
- `cargo check -p e-server --bin e-server -p e-agent --bin e`, the filtered `server_production_modules_are_acyclic_and_isolated` test, scoped rustfmt, and `git diff --check` passed.
- This is real IPC, HTTP, process, and ledger coverage with a deterministic app-server fixture, not a live Codex/model or interactive TUI run. Managed cancellation and Linux runtime were not separately exercised.

### Scoped decisions and manual ingress (prior checkpoint)

- Windows: `cargo check -p e-server --bin e-server -p e-agent --bin e` passed.
- `cargo test -p e-server --test codex_native --target-dir ../e-shared-verify/target` passed. The production IPC and coordinator ran with separate deterministic native processes. After all frontends detached, a replacement snapshot retained two pending child approvals and the parent approval despite identical native request IDs. Contiguous replay returned the same child set. The fixture rejected stale generation, stale parent binding, wrong task, parent/child key swaps and a duplicate decision. It routed two task-qualified question answers and verified both durable `Consumed` results after a presence watch confirmed the final frontend detached. The fixture asserted no MCP registration or managed result guidance.
- The server module isolation check passed. In the full architecture test target, 11 tests passed and the unchanged `tui_production_modules_are_acyclic_and_keep_leaf_boundaries` check failed on a cycle in `e-tui`. Scoped rustfmt and `git diff --check` passed. No interactive TUI child-decision or managed MCP acceptance run was performed.

### Coordinator extraction

- Windows: `cargo check -p e-server --bin e-server -p e-agent --bin e` passed. A preliminary check caught and fixed a TUI borrow in the projection; the final check compiled both executables.
- `cargo test -p e-server --test architecture -- server_production_modules_are_acyclic_and_isolated` built the test executable, but Cargo could not replace the in-use `target/debug/e-server.exe` (Windows access denied). Running `target/debug/deps/architecture-cd72c8ad02f8c9aa.exe server_production_modules_are_acyclic_and_isolated --exact` directly passed (1 test). No process was stopped.
- Scoped rustfmt and `git diff --check` passed. `doco context shared-session-server` still refuses the existing hard-linked `target/release/e.exe`; the selected change and current documents were read directly. Default functional delegation and shared process-level delegation were not exercised in the extraction checkpoint.
