# Implementation design

## 1. Baseline and goals

The application already owns a binding-scoped bridge and ledger for cross-agent tasks. Its first launcher ran only constrained Codex and Pi children. Ordinary sessions replaced the constrained launch policy without changing the ledger, cancellation ownership or receipt protocol. The unified entry point follow-up changes parent tool exposure and guidance, not how children launch. The DSH adapter does not report operation-correlated settlement.

## 2. Overall approach

Own e-agent task coordinator and adapter host-tool wiring after foundation/API handoff. e-runtime carries task/host-call neutral values; e-tui renders task/approval state; adapters translate native tool calls and provide ordinary child runtime workers. Reuse registry and session persistence, not CLI command strings assembled by Pi.

## 3. APIs and data model

Keep the application task identifier, parent run/binding/epoch, child outcome and independent delivery record in the existing ledger. Child runtime bindings and pending interactions are live-only. Persist admission before spawning; retries of an accepted host request resolve the same task, not another child.

`e_delegate` accepts an explicit target, a self-contained brief and optional `cwd`, `model` and `reasoning_effort`. Return asynchronously. `e_task_status` is read-only; result consumption uses a separate explicit acknowledgment. `e_task_cancel` checks ownership and distinguishes a pending interruption from a settled outcome.

## 4. Algorithms and rules

Authenticate host calls by live connection/binding/run capability; caller-supplied task ID alone is not authority. Resolve the child directory from the parent directory and pass the exact routed model to the normal startup path; an explicit route must be confirmed before the brief is submitted. Delegate permission decisions to the target runtime's ordinary policy and relay its approval and question requests to the owning pane. Use the child binding and native request identity to route answers, not a parent run or model reply.

Reserve durable TaskId and concurrency admission before opening a worker. Wave 4c uses the existing v5 cap of three active tasks per state root; reject at capacity without queuing more work. Disable application delegation in children and scope inherited host tools so native descendants cannot bypass depth/concurrency controls. Native nesting remains a separate enforceable capability, not a prompt-only promise.

Start the ordinary target runtime with a self-contained brief and no copy of parent history. Parent continues without model switch or pane allocation. Persist a bounded result or error summary; separate artifact delivery is deferred for the initial route. Queue the result as a native follow-up behind active parent work. Track pending/accepted/consumed or uncertain delivery with stable operation IDs. Large result files retain references. Never treat child text as system instructions or resend ambiguously accepted work.

Cancellation marks the task cancelling, asks native cancel, waits for confirmed turn settlement and closes the owned process before recording and delivering the outcome. A missing settlement is uncertain, not a successful cancellation. Parent session replacement or exit retires delivery and performs owned cleanup; cancelling a queued parent prompt does not kill application children. Results from retired bindings remain auditable but cannot wake replacement sessions.

When the Pi companion has an application bridge, register the managed tools and model alias lookup instead of the legacy launcher or its switch. Standalone Pi adapter sessions without that bridge retain their existing behavior. Set Codex feature overrides only for managed parent bindings, including resume. Antigravity does not surface a qualified ACP control for provider tool visibility, so use the same exclusive delegation guidance there. The current implementation continues to start ordinary sessions; do not add a native dispatch branch without a qualified adapter mechanism.

## 5. Fixed decisions and discretion

Pi, Codex and Antigravity start ordinary native sessions. The application does not copy a parent permission grant or add a child-specific sandbox. Native integrations remain available, but the child does not receive the parent's application delegation bridge. Use the parent directory unless an existing directory is supplied; Git checkout management remains outside delegation. Keep the existing switch hold and follow-up receipt semantics. Do not expose DSH as a task target until its adapter has correlated settlement.

## 6. Verification and documentation impact

Check the ordinary native launch paths and approval adapters, route confirmation, and unchanged receipt/cancellation contracts. The original ConPTY fixture asserts the retired read-only policy and cannot qualify the new route. Update current architecture, background delegation contracts and Help without changing unrelated tests. Report checks and any unexercised live paths in work/tasks.md.
