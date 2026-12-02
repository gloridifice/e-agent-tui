# Execution tasks

- [x] 1.1 Qualify source/schema baseline and implement bounded app-server transport.
  - Design: [implementation](implement.md)
  - Acceptance: version/evidence recorded; framing, correlation, deadlines and process ownership implemented.
- [ ] 1.2 Implement native lifecycle, streaming, approval and cancellation conversion.
  - Dependencies: 1.1
  - Acceptance: admission versus settlement distinguished; failures and unsupported routes explicit; no raw provider values enter UI.
  - Blocked: model turns, interrupt settlement, and native callbacks were not exercised. File/permission approval requires a complete review surface; the current approval card truncates details and has no withdrawal event.
- [ ] 1.3 Implement history export and qualified host-tool/native-child capabilities.
  - Dependencies: 1.2
  - Acceptance: provenance/coverage and capability limits represented; native/app-owned delegation not conflated.
  - Blocked: `e-runtime` does not yet define finalized export or scoped native-child observation contracts. Dynamic tool registration is experimental and host callbacks were not qualified. The adapter does not register or execute host tools.
- [ ] 2.1 Integrate e-runtime/eagent and verify delivered capability matrix.
  - Dependencies: 1.3
  - Acceptance: dependency boundary compiles; usable startup selection registered after doco:e-agent-runtime; actual versus unrun scenarios recorded; current docs synchronized by integration owner.
  - Partial: `eagent --agent codex` opens the default native app-server factory, fences startup on Ready, exposes a read-only <code>/model</code> catalog, and wires input and exit to the owned handle. Text admission/settlement bridge is implemented but not qualified by a live turn. Native resume, approvals requiring exact review, host tools, and switching remain gated.

## Verification

- `codex --version`: `codex-cli 0.172.0` on Windows x64. Generated default and `--experimental` schemas using `codex app-server generate-json-schema`; no experimental APIs enabled by the adapter.
- No-turn native stdio probes verified `initialize`/`initialized`, ephemeral `thread/start` (idle), `thread/read`, `thread/list`, and `model/list`. `thread/turns/list` rejected the ephemeral thread; `thread/items/list` returned “not supported yet.” Saved history paging and resume are not qualified by those probes.
- `rustfmt --edition 2021 --check crates/e-codex/src/lib.rs` passed. In a scratch two-member workspace with unchanged copies of `e-codex` and `e-runtime`: `cargo check -p e-codex --offline --locked` and `cargo clippy -p e-codex --offline --locked --no-deps -- -D warnings` passed; metadata showed a single library target and no frontend or adapter graph edge. Root `cargo check -p e-codex --offline --locked` could not select e-codex before member registration.
- Delivery verification: `cargo check --offline --locked -p e-agent --bin eagent` and `cargo build --offline --locked -p e-agent --bin eagent` passed. Windows `tui-test run … eagent --state-dir … --agent codex --cwd …` against an isolated native home verified attached workspace, real <code>/model</code> response with read-only UI, rejected <code>/agent pi</code>, and ordinary <code>/quit</code> with history ID and no delivery rows. No live turn in this passing verification.
- Integration re-ran product PTY startup and read-only catalog with the repaired factory in a separate Windows native home, using `codex-cli 0.172.0`. Workspace confirmation now checks both attach reply paths and rechecks resumed thread scope before history projection. The TUI keeps the default decline for unsafe native approval callbacks. Confirmed pre-admission refusal restores prompt text rather than silently losing it; live native rejection was not exercised.
- Native fixtures in the reference checkout were inspected, not replayed. No paid/model turn, native resume round trip, Linux/macOS build, process-tree cleanup probe, credential change, completion or archive.
