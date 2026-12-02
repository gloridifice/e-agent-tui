# Execution tasks

- [ ] 1.1 Implement durable task identity, admission, policy and concurrency.
  - Design: [implementation](implement.md)
  - Acceptance: scoped authority and bounded depth/global limits; requires doco:e-agent-runtime and doco:e-agent-history.
- [ ] 1.2 Implement asynchronous child lifecycle, approvals, cancellation and result delivery.
  - Dependencies: 1.1
  - Acceptance: native completion versus parent consumption distinguished; uncertain work never replayed; no pane allocation.
- [ ] 1.3 Integrate qualified host tools, task UI and switch barriers.
  - Dependencies: 1.2
  - Acceptance: actual/native origins clear; per-task control and /subagent scope truthful; doco:e-agent-switching cannot bypass pending tasks/delivery.
- [ ] 2.1 Verify cross-agent round trips and synchronize delivered contracts.
  - Dependencies: 1.3
  - Acceptance: actual supported pair matrix and race/recovery evidence recorded; unsupported native controls explicit; no test edits.

## Verification

Not run. The actual Pi companion exposes native `spawn_agent`, not an eagent-authenticated callback with native run ownership. The Codex runtime accepts only native-default launch policy, rejects host-tool registration, and confirms individual turns, not detached work or descendant settlement. It cannot currently prove that a Codex child is constrained by the Pi parent's effective policy. `Ready`, idle display, or successful turn completion do not satisfy that gate.

Blocked: qualify a Pi parent callback tied to its live run and an acknowledgment of result consumption; select and verify an enforceable Codex child policy (allowed workspace/artifact read roots and tool/network/approval limits no broader than the parent), plus a native settlement and cancellation fence. No child is admitted, no application tools are registered, and <code>/agent</code> switching remains unavailable. Native Pi subagents remain separate. A bounded live run in disposable native accounts with explicit authorization is needed in addition to the policy/transport work. Do not relax authority or add a second native launcher to manufacture a round trip.
