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

Reserve durable TaskId and concurrency admission before opening worker. Initial configurable budget defaults: three active tasks per parent conversation, six per process; reject new admission at capacity, do not silently queue unbounded tasks. Disable application delegation in children and scope inherited host tools so native descendants cannot bypass depth/concurrency controls. Native nesting remains a separate enforceable capability, not a prompt-only promise.

Start the ordinary target runtime with a self-contained brief and only required history/attachments. Parent continues without model switch or pane allocation. Persist final bounded summary and readable result artifact; schedule parent delivery after its native work settles. Track pending/accepted/consumed or uncertain delivery with stable operation IDs. Large result files retain references. Never treat child text as system instructions or resend ambiguously accepted work.

Cancellation marks task cancelling, suppresses future result delivery by generation, asks native cancel, waits for terminal/background settlement, then stops owned resources. Parent session replacement/exit performs explicit owned cleanup; cancelling only a queued parent prompt does not accidentally kill all children. Results from retired bindings remain auditable but cannot wake replacement sessions.

For Pi migration, keep existing native spawn_agent behavior separately identified or explicitly route it through a compatibility wrapper; do not leave two ambiguous application delegation owners. /subagent mode describes its actual application/native scope. Show native controls as unavailable when adapter cannot provide them. Task UI can reuse existing activity/accessory/Preview surfaces but needs real task identity and a management action; no provider-specific renderer branches.

## 5. Fixed decisions and discretion

Asynchronous only first; no recursive app tasks, no parent /agent switch while work/delivery unsettled, no silent policy widening, no child automatic worktrees, no native-state portability claim. Dependency on e-agent-switching is only for final guard integration, not a second task scheduler. Native transport for host tools is adapter-qualified (Pi companion, Codex dynamic tools/MCP, Antigravity MCP, DSH host bridge); unavailable channels block that parent/target combination rather than weaken authority checks.

## 6. Verification and documentation impact

First verify Pi parent -> Codex child -> persisted result -> Pi continuation, then reverse/other adapters as qualified. Exercise parent busy, child approval, cancel/result race, admission disconnect, restart ambiguity, depth/limits and artifact scopes. No tests added/edited; run existing checks and explicit approved native verification only. Update delivered background-delegation/runtime/interaction/presentation/storage docs and Help. Remain active and record unqualified pairs.
