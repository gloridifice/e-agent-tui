# Execution tasks

- [x] 1.1 Open new and resumed e conversations without an attached runtime.
  - Acceptance: list recent local metadata without scanning transcripts or native stores. `resume <e-id>` restores that exact conversation and saved workspace. Invalid or locked IDs fail locally. Opening, browsing, editing, switching the pending agent and quitting produce zero native starts/connections. First send lazily attaches one qualified binding; errors preserve the draft. Remove user-facing native resume selectors, discovery, and recovery hints.
- [x] 1.2 Implement conversation/binding projection and generation fencing.
  - Dependencies: 1.1
  - Design: [implementation](implement.md)
  - Acceptance: native attachment cannot erase unrelated transcript; requires doco:e-agent-runtime and doco:e-agent-history.
- [x] 1.3 Implement reserved switch lifecycle, history coverage and delivery recovery.
  - Dependencies: 1.2
  - Acceptance: idle barriers, bounded full/delta context, failure rollback and uncertain-outcome handling enforced.
- [x] 1.4 Integrate /agent picker/direct selection and route qualification.
  - Dependencies: 1.3
  - Acceptance: /model remains runtime-local; focused pane/drafts preserved; Help updated; unavailable routes explicit.
- [x] 1.5 Persist and render centered notices for committed agent changes.
  - Dependencies: 1.3
  - Acceptance: [agent-change notice behavior](../../../../specs/interaction-and-sessions.md#commands-and-model-selection), [local storage and export boundary](../../../../specs/configuration-and-storage.md#application-transcript), and [presentation](../../../../specs/presentation.md#event-surfaces).
- [ ] 2.1 Verify runtime round trips and synchronize delivered contracts.
  - Dependencies: 1.4, 1.5
  - Acceptance: actual versus unrun native scenarios recorded; no prompt replay or test edits; qualified adapters only.
- [x] 3.1 Restore the interactive e conversation picker.
  - Acceptance: [session lifecycle contract](../../../../specs/interaction-and-sessions.md#session-lifecycle).

## Verification

- Task 3.1: Windows ConPTY smoke with the existing Pi/Codex workers verified <code>/resume</code> and Ctrl+N, filtering, Escape, cross-workspace history and draft restoration without a Pi start, and refusal while application children were running. The locked offline build, workspace formatting and Clippy, and existing TUI resume checks passed. No live providers or other terminal platforms were exercised.

- Task 1.1, metadata listing only: the locked offline binary build passed. A disposable Windows v1 store with 1,000 conversations migrated on open; `eagent --state-dir <dir> resume` returned the bounded 32-row page. Creation and a committed record promoted the corresponding session, soft deletion excluded it, and an unknown future schema was rejected without changing the database. The SQLite plan used the partial recency index and a binding-key lookup, no temporary sort or transcript access. This does not verify interactive resume or lazy activation.

- Task 1.1, detached application slice: Windows ConPTY exercised the built executable for all four initial agent selections, all three e-ID reopen spellings, saved and unavailable cwd, locked/unknown IDs, retired native selectors, pending agent selection, v2 migration and local transcript paging, checkpointed composer text, and exact file-chip bytes/Preview on reopen. Missing executables, process tripwires and a loopback connection probe saw no native starts or connections before send. The Pi JSONL fixture saw one start and one exact prompt under the same ID despite repeated Enter; startup failure, nonempty startup history, and a confirmed input rejection preserved the draft. Editing during startup withheld the original prompt, and a simulated transport loss after send did not replay it. Missing DSH setup refused first send without connecting, and unsupported Antigravity input started no process. No native model provider was contacted.
- Wave 3: The [ConPTY driver](../../../../../tools/wave3-conpty.py) ran the built Windows executable with isolated Pi and Codex JSONL fixtures. It covered pending picker and zero starts, Pi → Codex → Pi with full/delta wire contents and settled context ledgers, scoped model catalog, source history preservation, busy/queue/approval blocks, changed-watermark rejection, Esc cancellation, stale Codex turn notification, candidate failure and draft preservation, split-pane isolation, zero-start reopen, Pi and Codex reuse, deleted Pi file fallback, and persistent uncertainty without replay. No live provider was contacted.
- Task 1.5: formatting, the locked offline application build, scoped Clippy, and 63 existing transcript/main-pane tests passed. In Windows ConPTY, existing Pi and ACP fixtures confirmed first/same-agent suppression, centered Bark text with blank rows, durable reopen, and return to Pi without exporting notice text in a later prompt, handoff, or CLI history. A disposable v7 database with an additional legacy Codex activation migrated without backfilling notices and produced `codex, pi -> antigravity` on attachment. The Codex fixture does not implement the current model-provider discovery request, so this run did not requalify attached switching, cancellation, or split-pane behavior. No live provider was contacted.
- Blocked (2.1): a general Codex native child-liveness fence is not qualified; observed collaboration blocks switch-away. Live native settlement, loss or replacement of a Codex thread, and explicit same-conversation recovery/reconciliation of uncertain deliveries are not verified. The app reports and holds those inputs; it does not clear their ledgers or replay them. Application-owned children and result delivery are reserved for Wave 4. Attached Antigravity and DSH switching remain unqualified.
