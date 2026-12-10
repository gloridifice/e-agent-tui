# Execution tasks

- [x] 1.1 Introduce the shared routed-submission and progress contract.
  - Design: [API and ownership](implement.md#3-apis-and-data-model).
  - Acceptance: One fenced submit carries text, target route and delivery; bounded snapshots and updates preserve submission identity and distinguish acceptance from native outcomes. IPC compatibility is explicit. Verify [scenarios 2 and 7](specs/routed-submissions.md#acceptance-scenarios) at the transport/service boundary.
- [x] 1.2 Separate local next-message selection from live binding projection.
  - Dependencies: 1.1
  - Design: [overall approach](implement.md#2-overall-approach).
  - Acceptance: Picker/effort selection preserves drafts and running work, does not send route mutations, remains target-aware, and is not overwritten by native catalog/binding updates. Sends capture the selected route. Verify [scenarios 1 and 2](specs/routed-submissions.md#acceptance-scenarios).
- [x] 2.1 Implement the conversation-owned routed queue and admission lifecycle.
  - Dependencies: 1.1
  - Design: [admission and scheduling](implement.md#admission-and-scheduling).
  - Acceptance: ASAP-first/FIFO ordering, bounded acceptance, immutable routes, failure retention and no replay hold across frontend disconnect/control transfer. Separate admission fencing from execution-binding ownership. Verify the queue/admission portions of [scenarios 2, 5 and 7](specs/routed-submissions.md#acceptance-scenarios).
- [x] 2.2 Integrate qualified execution, cross-agent handoff and cancellation.
  - Dependencies: 2.1
  - Design: [algorithms and rules](implement.md#4-algorithms-and-rules).
  - Acceptance: Cross-agent ASAP interrupts only through owned native operations and waits for authoritative settlement; AfterTurn waits naturally. Target readiness and route verification precede exactly one prompt. Cancellation invalidates candidates; failures and stale events cannot misroute or replay work. Preserve native consumption qualification and explicitly blocked unsupported cases. Verify [scenarios 3, 4, 6, 7 and 8](specs/routed-submissions.md#acceptance-scenarios).
- [x] 3.1 Render execution-order agent transition hints from shared queue metadata.
  - Dependencies: 1.2, 2.1
  - Design: [queue hint projection](implement.md#queue-hint-projection).
  - Acceptance: Render `⌁ ↱ pi message` and `○ ↱ codex message` only for projected agent transitions, recompute after cancellation/priority/binding changes, and preserve one-row width/overflow behavior. Hints never enter user message content. Verify [scenarios 5 and 8](specs/routed-submissions.md#acceptance-scenarios).
- [x] 4.1 Verify the integrated frontend-to-server delivery path and regression boundaries.
  - Dependencies: 1.2, 2.2, 3.1
  - Acceptance: Record actual owner-boundary evidence for all [acceptance scenarios](specs/routed-submissions.md#acceptance-scenarios), including out-of-order native acknowledgements, uncertain settlement, newer drafts, preparation cancellation and reconnect. Read the test-audit skill before changing tests; extend existing fixtures where they prove the risk. Report unverified native/platform cases without claiming fabricated coverage.
- [x] 5.1 Synchronize delivered contracts and run final proportional verification.
  - Dependencies: 4.1
  - Acceptance: Update current architecture and affected interaction/runtime/presentation/storage facts only after implementation. Check overlaps with other active work without changing its lifecycle. Run focused tests, both-binary build/check, workspace formatting and Clippy, `git diff --check`, and `doco check server-routed-submissions`; record results and deferrals. Verify semantic acceptance before completing this change under the Doco completion workflow; do not archive.

## Verification
- Scenarios 1–2: `cargo test -p e-tui --lib key_mapping_tests` passed (19 tests), including route and effort selection with a multiline draft while running and refresh of the open picker. `cargo test -p e-agent --bin e queue_acknowledgment_preserves_a_newer_composer` passed. Shared process fixtures distinguish queue acceptance from admission, reject observer/stale mutations, and preserve entry identity, destination and text in reconnect snapshots.
- Scenarios 3–4 and 7–8: `cargo test -p e-agent --test codex_native --test pi_shared --test antigravity_native --test dsh_shared --test resume_presence` passed. The routed Codex/Pi fixture gates source settlement separately from interrupt acknowledgment, supplies a foreign completion, and verifies exactly one target prompt. It exercises natural AfterTurn, candidate cancellation and startup failure, reattachment mid-preparation, target prompt rejection after commit, and retention of a child outcome on its original parent binding.
- Scenario 5: the routed fixture verifies Pi/Pi/Codex destination order, ASAP priority and transition recomputation after cancellation without changing remaining IDs. `cargo test -p e-tui --lib ui::accessories::tests` passed (7 tests) and verifies both markers, clipping and preserved scheduled order.
- Scenario 6: the shared Codex fixture tests both native steering evidence orders, definitive rejection and unconfirmed consumption. The other backend fixtures check Pi compaction/settlement holds, unresolved ACP work and evidence-limited DSH behavior. The Codex live settings request and notification fields were also checked against the app-server schema generated by installed Codex CLI 0.172.0.
- `cargo test -p e-runtime --lib local_ipc` passed (5 tests), including incompatible version rejection. Both executable targets passed `cargo check -p e-agent --bins`. Workspace formatting, `cargo clippy --workspace --all-targets` and `git diff --check` passed. Clippy reports warnings outside this change's acceptance scope.
- `cargo test -p e-server --test architecture`: 11 passed; the TUI module-cycle test failed with the same cycle reproduced in a separate extracted tree at baseline `a4e864f`. The server dependency and backend isolation checks passed. The pre-existing TUI cycle is outside this change.
- Acceptance was exercised on Windows through process fixtures and in-memory terminal rendering. No physical-terminal compatibility matrix or live authenticated backend sessions were run. Current architecture and the affected interaction, runtime, presentation and storage documents were synchronized; no other change lifecycle was modified.
