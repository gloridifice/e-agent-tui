# Acceptance review: eagent multi-agent delivery

**Decision: do not accept the six changes as a delivered product.** This review is of the uncommitted `feat/e-agent` working tree based on `51f0445`, on Windows. The single executable, normal dependency graph and package builds pass. The user cannot choose either new runtime, switch an existing conversation, submit a file-backed paste through the composer, or delegate to a different runtime. Successful library compilation does not satisfy these user-facing criteria.

## Findings by change

| Change | Evidence | Disposition |
| --- | --- | --- |
| Runtime | Locked Cargo metadata lists `e-agent` as default, `eagent` as the only bin, and seven workspace packages. Normal dependencies: application → UI/runtime/four adapters; UI and each adapter → runtime; runtime → no workspace crate. Pi and DSH still have test-only UI dependencies. The packaged-source check now builds all seven archives independently. | Accept the packaging and production graph. Not overall runtime acceptance: all-target checks fail, native Pi/DSH operation correlation is incomplete and interactive parity has not been demonstrated. |
| History | The application library exports SQLite storage, history and immutable artifacts. The storage worker reports disposable Windows checks, not repeated here. The executable does not open that store in either interactive path. `PromptPart` in `crates/e-runtime/src/action.rs` has only text and image variants. | Partial library delivery. No integrated index/instructions on resume or switch, or automatic/manual text attachment with path-only submission. |
| Codex | Library builds in this workspace and from its package. Installed CLI reports 0.172.0. Worker evidence covers direct native handshake/non-turn probes; this is not a run through eagent. Invoking `eagent --agent codex` exits 1. | Not user-accessible. No end-to-end approval, cancel, resume, export, or application child evidence. |
| Antigravity | Library builds in this workspace and from its package, independently of the worker's unsuccessful last response. `agy` was not on the review shell's PATH. `eagent --agent antigravity` exits 1 before attempting native launch. | Not user-accessible; live ACP negotiation, permissions and background settlement unqualified. |
| Switching | CLI selects one of two separate Pi/DSH runners in `crates/e-agent/src/main.rs`. No built-in `/agent` picker/direct switch or integrated binding transition with durable full/delta context delivery found. | Not delivered. No Pi → Codex → Pi round trip, rollback or late-event check possible through the product. |
| Delegation | Pi's existing `spawn_agent` launches unsaved Pi children. No application coordinator or `e_delegate`/task status/cancel integration found. New adapters do not have a qualified host-tool/settlement path. | Not delivered. Native Pi subagents are not evidence of cross-agent permissions, cancellation or result delivery. |

## Checks run in this review

| Check | Result |
| --- | --- |
| `cargo metadata --offline --locked --no-deps --format-version 1` | Product bin and normal dependency graph as above. |
| `cargo build --locked --offline -p e-agent --bin eagent` and `cargo check --offline --locked --workspace --lib --bins --examples` | Passed with warnings. |
| `cargo fmt --all --check` | Passed. |
| `CARGO_NET_OFFLINE=true node tools/verify-crate-packages.mjs --allow-dirty` | Passed on the development worktree; no publish/install. Supersedes the earlier packaging timeout, not a multi-platform release run. |
| CLI: `--help`, `--version`, unavailable/unknown backends, invalid DSH maintenance command | Help/version succeed; both new backends and invalid inputs return 1. No native login or model call. |
| `cargo test --offline --locked -p e-dsh --test wire_contract` and `cargo test --offline --locked -p e-tui --lib link_copy` | 2 and 13 existing tests passed respectively. |
| `cargo clippy --offline --locked --workspace --all-targets` | **Failed (101).** Six missing includes of removed adapter mains in `crates/e-dsh/tests/architecture.rs` (first pair at lines 157–158). Also nine errors building the `eagent` binary test target: removed `e_dsh::config`/`theme` imports in `crates/e-agent/src/dsh/mod.rs` and missing terminal port traits for calls in `crates/e-agent/src/dsh/runtime_ports.rs`. This is not only a stale architecture assertion. |
| `node tools/sync-release-assets.mjs --check` / `node tools/sync-protocol-contract.mjs --check` | Assets pass; protocol check fails (1) in this worktree. The original checkout at the same HEAD passes. All four reported files match the original byte-for-byte after CRLF → LF normalization; no semantic wire change established. |
| `doco check` for runtime, history, codex, antigravity, switching and delegation | All six mechanical checks pass; no semantic acceptance implied. |

Not run: interactive native Pi/DSH parity, real model turns, approval/interrupt/restart scenarios, DSH deployment, Antigravity ACP against a live installation, Linux/macOS or release publishing. No credential changes, implementation edits, or test edits were made in this review.

## Re-acceptance gates

1. Restore a meaningful buildable all-target check for the new graph; obtain explicit permission before changing tests. Resolve the generated-contract checkout discrepancy without treating line endings as a protocol change.
2. Connect the store and native runtime factories to real application sessions. Demonstrate startup, authoritative admission/settlement, approval ownership, and failure behavior before enabling each backend; removing the CLI rejection alone is insufficient.
3. Demonstrate one Pi → Codex → Pi conversation with missed-context delivery, a history index, and automatic/manual `.txt` submission that survives restart. Failure must preserve the draft and not replay a prompt.
4. Demonstrate Pi → Codex child → Pi result delivery, including pending approval, cancellation and switch blocking. Validate the other claimed routes independently. Keep unqualified combinations explicitly unavailable.

All changes remain active. No completion or archive is justified by this review.
