# Execution tasks

- [ ] 1.1 Extract headless common contracts and worker lifecycle into e-runtime.
  - Design: [implementation](implement.md)
  - Acceptance: e-runtime has no workspace dependency; neutral types have one owner; adapter workers no longer require frontend state.
  - Blocked: Pi/DSH common envelopes carry binding identity, but operation IDs and uncertain outcomes are not threaded through all legacy native command settlement paths. DSH cannot be treated as durably correlated until its wire authority is qualified.
- [ ] 1.2 Move Pi/DSH application composition to e-agent and remove standalone binaries.
  - Dependencies: 1.1
  - Acceptance: eagent runs existing Pi/DSH paths; adapters are lib-only and have no e-tui/e-agent/cross-adapter dependency; setup/clean and recovery commands use eagent.
  - Blocked: live Pi two-pane/native and DSH managed setup/connection behavior was not smoke-tested; no deployment or model-call authorization.
- [ ] 1.3 Update workspace defaults and non-test packaging/release integration.
  - Dependencies: 1.2
  - Acceptance: cargo metadata exposes only eagent as a product bin; no old binary release/install references remain in executable tooling; root README unchanged.
  - Verification: independent archive builds for all seven packages passed during [acceptance review](acceptance.md). The earlier timeout is resolved; prerequisite 1.2 remains open.
- [ ] 2.1 Verify integration and synchronize delivered current boundaries.
  - Dependencies: 1.3
  - Acceptance: scoped checks, metadata inspection and applicable existing checks recorded; format/Clippy performed after shared integration; failures/deferrals explicit; current docs describe only delivered facts.

## Verification

- `cargo check --offline --workspace --lib --bins --examples`, `cargo clippy --offline --workspace --lib --bins --examples` (warnings), and `cargo fmt --all --check` passed. Cargo metadata confirmed the production package graph, one bin and default `e-agent`.
- `cargo run --offline -- --help` and `eagent --version` passed; invalid backend, unavailable backend, invalid maintenance invocation and missing DSH setup failed explicitly. No native model calls were made.
- `cargo test --offline -p e-dsh --test wire_contract` and `cargo test --offline -p e-tui --lib link_copy` passed during the earlier [acceptance review](acceptance.md). That review's architecture and application test compile blockers were addressed by the authorized migration below.
- `node tools/sync-release-assets.mjs --check` and `doco check e-agent-runtime` passed. The earlier generated-protocol check reported stale files; the repair followed up on the CRLF discrepancy without changing protocol inputs or test fixtures. The first offline package check timed out during independent builds; the complete re-run passed in the [acceptance review](acceptance.md). Current docs were updated only for delivered boundaries.

### Test migration (Windows review checkout)

- `cargo check --offline --locked -p e-agent --tests` and `cargo clippy --offline --locked --workspace --all-targets` exit 0 with warnings. Clippy compiles test targets; it does not execute them.
- `cargo test --offline --locked -p e-dsh --test architecture` executes the target (10 passed, 1 failed, exit 101). The Cargo metadata check confirms the sole bin, default application, and allowed normal dependencies. The retained module-cycle check detects an existing `e-tui` strongly connected component, also reproduced with the same scanner against the pre-migration Git `HEAD` sources. The cycle check remains enforced.
- The writer's scoped DSH application, Preview, clipboard and CLI checks, Pi application CLI checks, and DSH adapter, setup and launcher checks passed. Those application filters did not cover the migrated registry tests; see round 2 below. Six setup assertions, one launcher assertion and one protocol-diagnostic assertion previously failed on retired command text. Scoped TUI executor, queue, approval, presentation, Reading and config checks passed.
- The locked offline binary build and `eagent --help` exited 0; malformed DSH maintenance and invalid WebSocket URL exited 1 before starting any native services. `cargo fmt --all --check` and `doco check e-agent-runtime` exited 0. Live Pi/DSH parity remained open.

### Integration (Windows)

- Transferred the scoped test migration and native/protocol repairs without overlap with the feature writer. Re-ran locked offline all-target Clippy, binary build, migrated application/adapter tests and the generated-artifact checks successfully. The retained DSH architecture target still reports the existing e-tui module SCC (10 passed, 1 failed), not a missing-source error. The test and architectural prohibition remain in place.
- The Pi workspace runner now reconciles committed selection and gates live presentation deadlines while captured. The existing shared selection and scheduler tests pass; physical Pi split-pane selection was not exercised. Native Pi/DSH prompt correlation and parity remain open. Verified Codex no-turn startup under the actual product PTY; Antigravity without an executable stops explicitly before attachment.

### Recovery after independent round 2

The [round 2 report](acceptance-round-2.md) records the pre-repair baseline. Its two failing registry tests did not exercise concurrent writes: their exact child filters selected zero tests after the modules moved. Both filters now resolve their actual owning module. On the integrated Windows checkout `cargo test --offline --locked -p e-agent --bin eagent concurrent_process_registration_preserves_both_mappings` passed both parents and ran all four children; the `dsh::` filter passed all 34 tests. No registry implementation or locking behavior changed. Formatting and `doco check e-agent-runtime` passed. The cycle remained open in that checkout; native qualification remains open.

### Delivery-04 Wave 1 (Windows, baseline `a972f44`)

- Locked offline `e-dsh --test architecture` passed all 11 tests, including the unchanged production SCC, leaf and rendering-layer checks. `e-pi --test architecture` and `e-dsh --test wire_contract` each passed 2 tests. `e-agent --bin eagent` passed all 61 tests, including both migrated registry parents and all four child executions.
- Locked offline scoped TUI selection, input, key mapping, executor, scheduler, config, Reading and Preview checks passed. The full TUI library suite reported 618 passed and 5 failed, exactly matching a separate run from clean `a972f44`: one Reading preview assertion and four Settings-related assertions. No test assertions were changed.
- The command port uses the same draft-bearing rejection for closed and full channels. If enqueue fails after the Codex delivery fence, it attempts to mark the known-unsent operation rejected. No live native draft recovery was exercised.
- Workspace format passed. Locked offline all-target Clippy exited 0; the application binary and binary tests produced no dead-code or unused warnings. Other existing Clippy warnings remain, including two timing example lints. Native Pi/DSH parity and settlement qualification are still open.
