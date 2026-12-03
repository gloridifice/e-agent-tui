# Execution tasks

- [x] 1.1 Implement native dispatch, bounded execution and owner-scoped callbacks.
  - Acceptance: Non-blocking tool, distinct identities, no recursive tool or callbacks after retirement.
- [x] 1.2 Project task state and render compact entries.
  - Dependencies: 1.1
  - Acceptance: Display-only colored squares and work names share the composer rule with existing decorations.
- [x] 2.1 Verify native integration, Rust boundaries and update current documents.
  - Dependencies: 1.1, 1.2
  - Acceptance: Record actual checks and limits; no unrelated test changes.

- [x] 2.2 Support independent per-task model and thinking overrides while preserving inherited defaults.
  - Acceptance: Override either setting independently without changing the parent or the next child's defaults.
  - Verification: `node --check` on [subagents.mjs](../../../../../crates/e-pi/src/subagents.mjs) and `cargo check --locked -p e-pi --bin pie` passed. An offline launch smoke with a stub parent and native Pi 1.5.2 children observed inherited settings, model-only and thinking-only overrides, both overrides across providers with a slash in the model ID, and unchanged defaults on the next call. Invalid overrides did not admit tasks. No hosted model calls.

- [x] 2.3 Clear settled task labels without waiting for another user message.
  - Acceptance: A settled label clears on its own without removing another task's label.
  - Verification: `node --check` on [subagents.mjs](../../../../../crates/e-pi/src/subagents.mjs) and `cargo build --locked -p e-pi --bin pie` passed. In a Windows PTY with a loopback model and staggered children, the first label cleared while the other remained, both results reached the parent, and the last label cleared with `subagent on` still visible. No input after dispatch.

- [x] 2.4 Enable delegation by default and replace the footer label with muted change notices.
  - Acceptance: Startup and reload default to on without a notice. Only effective user changes append one muted notice to that conversation; task labels are unchanged.
  - Verification: Native Pi 1.6.0 in an offline Windows PTY confirmed tool exposure by default and withdrawal on disable, silent startup and reload, idempotent commands, independent side state, no footer label, and the Ferra muted color for a switch notice. Companion syntax check, locked pie build, e-dsh check, and existing status (10), locale (4) and Pi architecture (2) checks passed. No child task or hosted model was exercised in this follow-up.

- [x] 2.5 Add brief delegation guidance and on-demand lookup of frontend model marks.
  - Acceptance: While enabled, the parent sees concise guidance and a lookup tool, not the alias table. Lookup returns the exact available route and nullable saved thinking default. Dispatch uses the canonical route, with task-appropriate thinking when no level was requested or saved.
  - Verification: Native Pi 1.6.0 with a loopback provider confirmed single guidance injection, no saved guidance or injected alias table, current lookup values with and without a default, missing/unavailable alias errors, rejection of a raw alias by `spawn_agent`, and withdrawal of both tools and guidance when disabled. A temporary Rust probe confirmed exact-route projection, live replacement, and cleanup. The locked pie build, companion syntax check and existing Pi architecture (2), config (1) and process (3) checks passed. Hosted-model behavior was not exercised.

## Verification
Windows PTY smoke for the original opt-in behavior (before task 2.4) with the built pie, native Pi 1.5.2, an isolated agent directory and a loopback model: initial request omitted the tool, enabling exposed it, Search and Build ran independently without recursive tools, both results triggered parent responses, and a subsequent disabled request omitted the tool. A separate run disabled two active children, observed no resulting parent response, re-enabled, resized to 35 columns and reloaded to off. No live hosted model, Unix process-tree or full-suite verification.

`cargo check --workspace --all-targets`, `cargo fmt --all --check`, `cargo build -p e-pi --bin pie`, `cargo clippy --workspace --all-targets` (warnings), Node syntax checks, `cargo test -p e-pi --test architecture` (2 passed) and `cargo test -p e-tui --lib ui::status` (10 passed).
