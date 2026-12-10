# Restore shared Pi native controls

This repair belongs to the existing capability-preservation scope. It does not complete the server migration or restore every missing native workflow.

- Add typed controller-only IPC operations for manual compaction, its user-wide model selection, and native resource reload. Never forward arbitrary slash commands through the ordinary-input channel.
- Admit controls only on an attached, settled Pi binding with no queued submission or conflicting operation. Keep the actor's connection, generation and binding fences. Reload also respects the application-task hold.
- Keep an actor-owned control barrier until a correlated adapter state read and the Pi worker's idle fence confirm settlement, including compaction model restoration. Project that barrier in replay and replacement snapshots. Accepted submissions wait behind it; disconnect does not cancel or replay the control. Unconfirmed settlement holds work and supports explicit interrupt/state reconciliation.
- Restore the user-wide compaction route path at worker launch. Keep automatic compaction and native retries unchanged.
- Do not create speculative frontend command/skill state for unsupported requests. Reject unavailable native workflows before opening a waiting page or creating an admission; explain the unsupported operation rather than using the blanket shared-session error.

## Verification

- `cargo test -p e-agent --test pi_shared`: passed, including the new native-control process fixture. It verifies controller/observer and stale generation/binding admission, compaction-model persistence/restoration, last-detach replacement snapshots, queued-input ordering, native resource reload, default-model compaction, and explicit cancellation after an unsuccessful correlated state read. The native peer is deterministic; this is not a live provider or physical-terminal check.
- `cargo test -p e-tui --lib runtime::controller::key_mapping_tests`: 21 passed. With the old frontend admission behavior temporarily restored, the two new regressions failed on speculative command activity and unsupported-command dispatch; both passed after restoring the repair.
- `cargo test -p e-server --lib compaction_`: 8 passed. The extended native-default compaction serialization regression also failed when its old missing barrier was temporarily restored, then passed with the fix. The persistence scenario settles its first compaction before checking invalid configuration, so deferral cannot masquerade as validation.
- `cargo test -p e-server --lib reload_`: 7 passed.
- `cargo test -p e-runtime --lib local_ipc`: 5 passed.
- `cargo fmt --all --check` and `git diff --check`: passed. `cargo clippy --all-targets`: passed with existing warnings outside the new control implementation.
- `cargo test -p e-server --test architecture`: 10 passed, 2 failed. The backend isolation failure points to the pre-existing `backends::antigravity::transport -> backends` pane-context helper dependency. The TUI module-cycle failure was reproduced by the source-scanning test with all production TUI edits from this repair temporarily removed; restoring them produced identical source files to the saved repaired copies. These separate architecture failures were not weakened or repaired in this batch.
- `doco check shared-session-server`: mechanical checks passed with the change's existing unfinished tasks and blocker warnings. `doco context` refused the hard-linked `target/release/e.exe`; the selected proposal, design, tasks and relevant contracts were read directly.

Current contracts describe the delivered controls. The subsequent [prompt-record repair](prompt-records.md) covers explicit Pi skills, extension commands, macros and temporary routes. Provider sign-in and sign-out now belong to native CLIs. MCP management, side/branch workflows, execution traces, fallback-retry settings and comprehensive command-menu capability filtering remain follow-ups. This change stays active; no completion, archive, installation or live-service replacement was performed.
