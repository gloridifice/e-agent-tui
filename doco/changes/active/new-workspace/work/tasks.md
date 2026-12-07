# Tasks

- [x] 1.1 Defer fresh conversation persistence and gate recovery on content or unsettled dispatch.
  - Acceptance: Blank, draft-only, and definitively rejected launches leave no resumable history; existing conversations and recovery fences remain intact.
- [x] 1.2 Add the scratch workspace launch and empty-directory cleanup.
  - Acceptance: Cwd and state-root selection work as specified and cleanup preserves files and saved workspaces.
- [x] 2.1 Synchronize current contracts and verify delivery.
  - Dependencies: 1.1, 1.2
  - Acceptance: Relevant Rust, CLI, and Doco checks are recorded.

## Verification

- `cargo fmt --all --check`, `cargo build --locked -p e-agent --bin e`, `cargo clippy --locked --all-targets` and `doco check new-workspace` passed. Clippy reported existing dependency-crate warnings.
- `cargo test --locked -p e-agent --bin e pi::tests::cli_` passed both existing tests.
- Windows ConPTY smoke runs used disposable state and the [existing Pi fixture](../../../../../tools/wave3-fixture.rs): verified draft-only exit, no resume hint, scratch cwd and empty-directory cleanup, file retention, failed startup without history, accepted input and draft restore, uncertain delivery recovery, and draft-only side pane and interactive new conversation close.
- CLI checks verified help, rejecting `--cwd` with `new`, and preserving legacy entries on a v8-to-v9 migration. Live provider sessions were not exercised.
