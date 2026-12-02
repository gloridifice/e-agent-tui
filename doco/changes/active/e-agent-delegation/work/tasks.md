# Execution tasks

- [ ] 1.1 Implement durable task identity, admission, policy and concurrency.
  - Design: [implementation](implement.md)
  - Acceptance: scoped authority and bounded depth/global limits; requires doco:e-agent-runtime and doco:e-agent-history.
  - Delivered: v5 ledger, binding-scoped storage reservation, depth-one constraint, and a three-active-task cap per state root.
  - Blocked: no launch authority is enabled. The live Pi parent does not publish a comparable effective policy, and Pi rejects constrained launch as a child.
- [ ] 1.2 Implement asynchronous child lifecycle, approvals, cancellation and result delivery.
  - Dependencies: 1.1
  - Acceptance: native completion versus parent consumption distinguished; uncertain work never replayed; no pane allocation.
  - Delivered: separate child and delivery transitions and leased restart recovery. No child executes.
  - Blocked: the qualified Codex child policy uses `approvalPolicy: never` and the worker declines approval requests for constrained children. The native approval test covers a regular binding, not a constrained child. Correlated foreground turn completion is not proof of native descendant settlement.
- [ ] 1.3 Integrate qualified host tools, task UI and switch barriers.
  - Dependencies: 1.2
  - Acceptance: actual/native origins clear; per-task control and /subagent scope truthful; doco:e-agent-switching cannot bypass pending tasks/delivery.
  - Delivered: `history tasks`, local <code>/tasks</code> and explicit dismissal, localized Help, and the ledger guard on pending selection and on attached switch reservation/commit. <code>/delegate</code> and cancellation report unavailable. Native Pi delegation is unchanged.
  - Blocked: no authenticated Pi callback and no qualified parent result-consumption acknowledgment. Do not expose application tools without live run ownership and a qualified child route.
- [ ] 2.1 Verify cross-agent round trips and synchronize delivered contracts.
  - Dependencies: 1.3
  - Acceptance: actual supported pair matrix and race/recovery evidence recorded; unsupported native controls explicit; no test edits.

## Verification

- <code>python tools/wave4-conpty.py</code> passed against the built Windows executable with scripted native workers and **seeded task rows**. It verified read-only v4 inspection, non-destructive v5 migration, active/result holds at switch reservation and commit, and recovery/dismissal after killing the application. It did not exercise an actual application child or parent consumption.
- An isolated storage API smoke verified reservation scope, the cross-conversation database cap, retention of the slot through `Cancelling`, distinct outcome and delivery transitions, and recovery scoped to one conversation.
- <code>python tools/wave3-conpty.py</code> passed all switching and paste scenarios. Offline locked build and tests passed: DSH architecture 11/11, Pi architecture 2/2, TUI library 623, eagent binary 61, and both native adapter fixtures. Workspace Clippy passed with warnings. Formatting and companion syntax checks passed.

Blocked: the round-trip gate assumed the Wave 2 child path could surface and honor native approvals. Its verified read-only path is non-escalating and cannot do that. Decide whether to qualify an initial **no-approval** child route, or first define an enforceable consent mechanism that cannot elevate the child's sandbox, network, or read scope. Either path still needs a comparable live parent policy, a child settlement fence, and an authenticated Pi callback and result acknowledgment tied to the live binding/run. Do not use a scripted callback or successful foreground turn to claim native qualification. No paid/live model turns ran; neither direction is qualified.
