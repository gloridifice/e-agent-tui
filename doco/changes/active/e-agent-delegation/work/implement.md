# Implementation design

## 1. Baseline and goals

Current Pi companion spawns ephemeral Pi CLI children, max three per instance, with bounded final follow-up and no runtime selector. Frontend DelegatedTask only contains display slot/label/status. Read cross-agent-subagents research and current background-delegation contracts. Display slots cannot become task IDs. Native DSH descriptors are currently audit-only.

## 2. Overall approach

Own e-agent task coordinator and adapter host-tool wiring after foundation/API handoff. e-runtime carries task/host-call neutral values; e-tui renders task/approval state; adapters translate native tool calls and provide ordinary child runtime workers. Reuse registry and session persistence, not CLI command strings assembled by Pi.

## 3. APIs and data model

TaskId, origin(application/native), parent ConversationId/RunId/BindingId/Epoch, child binding/native reference, requested/actual route, cwd/policy, phase, approval/question handles, outcome artifact and independent delivery record. Phases include admitted/starting/running/waiting/cancelling/completed/failed/cancelled/recovery-required. Persist idempotency keys before spawning; retries of an accepted host request resolve the same task, not another child.

`e_delegate` accepts explicit target plus self-contained brief and scoped context/artifact references. Use asynchronous return first. `e_task_status` is read-only; result consumption uses a separate explicit acknowledgment so inspection cannot silently dispose delivery. `e_task_cancel` checks ownership and reports effective pending/settled cancellation, not optimistic success.

## 4. Algorithms and rules

Authenticate host calls by live connection/binding/run capability; caller-supplied task ID alone is not authority. Resolve exact target model/options; do not inherit incompatible provider effort blindly. Validate requested permission policy against parent's effective backend policy; narrow explicitly or reject, never silently broaden. Preserve native human approvals and display child identity. Parent model instructions are not approval grants.

Reserve durable TaskId and concurrency admission before opening a worker. Wave 4c uses the existing v5 cap of three active tasks per state root; reject at capacity without queuing more work. Disable application delegation in children and scope inherited host tools so native descendants cannot bypass depth/concurrency controls. Native nesting remains a separate enforceable capability, not a prompt-only promise.

Start the ordinary target runtime with a self-contained brief and only required history/attachments. Parent continues without model switch or pane allocation. Persist a bounded result or error summary; separate artifact delivery is deferred for the initial route. Queue the result as a native follow-up behind active parent work. Track pending/accepted/consumed or uncertain delivery with stable operation IDs. Large result files retain references. Never treat child text as system instructions or resend ambiguously accepted work.

Cancellation marks the task cancelling, asks native cancel, waits for confirmed turn settlement and closes the owned process before recording and delivering the outcome. A missing settlement is uncertain, not a successful cancellation. Parent session replacement or exit retires delivery and performs owned cleanup; cancelling a queued parent prompt does not kill application children. Results from retired bindings remain auditable but cannot wake replacement sessions.

For Pi migration, keep existing native spawn_agent behavior separately identified or explicitly route it through a compatibility wrapper; do not leave two ambiguous application delegation owners. /subagent mode describes its actual application/native scope. Show native controls as unavailable when adapter cannot provide them. Task UI can reuse existing activity/accessory/Preview surfaces but needs real task identity and a management action; no provider-specific renderer branches.

## 5. Fixed decisions and discretion

Asynchronous only first; no recursive app tasks, no parent /agent switch while work/delivery unsettled, no silent policy widening, no child automatic worktrees, no native-state portability claim. Dependency on e-agent-switching is only for final guard integration, not a second task scheduler. Wave 4c qualifies only an attached interactive Pi parent and an ephemeral Codex child using its verified workspace, native ambient reads, read-only sandbox, no sandbox network access and approval ceiling `Never`. The application supplies identical requested and maximum boundaries. Write-capable and approval-escalating children require independent confinement. The first route uses the default Codex model, no host tools and no continuation. The Pi companion uses an authenticated per-worker loopback channel; it acknowledges a correlated custom message only after observing it in a native run.

## 6. Verification and documentation impact

First verify Pi parent -> Codex child -> persisted result -> Pi continuation, then reverse/other adapters as qualified. Exercise parent busy, child approval, cancel/result race, admission disconnect, restart ambiguity, depth/limits and artifact scopes. Wave 4c authorizes scripted native worker and ConPTY verification in disposable homes, with no live model turns. Update delivered background-delegation/runtime/interaction/presentation/storage docs and Help. Remain active and record unqualified pairs.
