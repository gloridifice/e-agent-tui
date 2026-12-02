# Delivery-04 Wave 5: final acceptance

**Disposition: pass for the usable `eagent` 0.1.4 delivery and its scripted and no-turn verification scope. No blocking defect was found in that scope.** The locked offline build and archive builds passed, both Windows ConPTY drivers passed against the actual product binary, and the isolated real Codex probe returned a catalog without a model turn.

**Not live-qualified:** No paid or live model turns ran. No available `agy` executable was found on the host PATH; its absence and draft retention were verified, not real Antigravity behavior. Live Pi/DSH parity, remote DSH host readability, real Codex thread continuation and attached switching, and independent OS confinement were not established. Write-capable and approval-escalating application child routes remain intentionally disabled. These limits are not passes, and none of the six Doco changes was completed or archived.

## Baseline and evidence

- Branch `feat/e-agent`, commit `a1e7384c087a573a02a93068a3e3ce5f4a23ce4a`. Executed against a fresh `git archive` extraction, independently of prior handoffs and the checkout's build artifacts. Windows 10.0.26200 x64/MSVC; Cargo and rustc 1.99.1, Node 25.8.0, Python 3.11.15, `tui-test` 0.1.0-beta.2.
- Disposable build, homes, workspaces, state and logs: `G:/MyProjects/Rust/e-agent-execution/delivery-04/verify-logs/`. Product executable relative to that directory: `tree/target/debug/eagent.exe`, SHA-256 `5ff442340f17b875a1fb36211e0af63f1e911a130e5382b1b8e8aa16494595a2`. The archive verifier used a separate target. No tracked production or test files, credentials or existing sessions were changed; nothing was staged or committed.

## Per-change disposition

| Active change | Verified in Wave 5 | Deferred, unrun or intentionally unavailable |
|---|---|---|
| `e-agent-runtime` | Sole product binary and library boundaries; architecture gates, offline packaging of all seven crates, application and adapter suites; disposable DSH cleanup. | Live Pi two-pane and DSH managed setup/connect parity; legacy Pi/DSH native correlation and settlement gaps remain open. |
| `e-agent-history` | Disposable CLI listing; scripted detached reopen, persisted draft/history, full/delta handoff and SQLite links; Pi path-only paste, Preview, integrity rejection, and Codex refusal without sending the path or body. | Model-visible read access for Codex, Antigravity and DSH is unqualified, including remote DSH. Native branch export, physical clipboard/image parity and power-loss recovery were not exercised. |
| `e-agent-codex` | Native stdio fixture for lifecycle, continuation, bounded history and policy; real CLI version, zero-start product opening, and stand-alone app-server handshake/catalog. | No real turn, thread resume, native callbacks/history paging or live switch round trip. Host-tool and native-child controls are not exposed. |
| `e-agent-antigravity` | ACP fixture lifecycle, permission/settlement, continuation and absence checks. Product opens detached; first send with no `agy` reports absence, starts no process, and preserves the draft on screen and in SQLite. | Real ACP negotiation, continuation, permissions and background-work behavior remain unqualified on this host; no actual `agy` invocation. |
| `e-agent-switching` | Scripted Pi → Codex → Pi, isolated catalogs, idle/approval/queue and task guards, reservation/commit rechecks, cancellation, stale-event fencing, focus isolation, rollback and no replay. | Live settlement and reconciliation of uncertain deliveries; no general Codex native-child liveness fence or qualified attached Antigravity/DSH switch. |
| `e-agent-delegation` | Scripted attached Pi → ephemeral read-only Codex, confirmed wire policy, authenticated/idempotent Pi bridge calls, receipt correlation, cap, cancellation settlement, crash recovery and refusal of policy widening before any turn. | No live child model turn or independent process-wide OS confinement. Other routes and write-capable or approval-escalating children are unavailable. |

## Executed gate ledger

Log names below are relative to `verify-logs/`. Test totals are passed / failed unless otherwise noted. The native fixture binaries are harnessless and exit successfully after both named top-level scenario groups; they emit no libtest count.

| Command | Exit | Result | Log |
|---|---:|---|---|
| `cargo build --offline --locked -p e-agent --bin eagent` | 0 | Built `eagent.exe` | `01-build.log` |
| `cargo fmt --all --check` | 0 | Pass | `02-format.log` |
| `cargo clippy --offline --locked --workspace --all-targets` | 0 | Pass with warnings | `03-clippy.log` |
| `cargo test --offline --locked -p e-dsh --test architecture` | 0 | **11/11** passed, 0 failed, including cycle check | `04-dsh-architecture.log` |
| `cargo test --offline --locked -p e-pi --test architecture` | 0 | **2/2** passed, 0 failed | `05-pi-architecture.log` |
| `cargo test --offline --locked -p e-dsh --test wire_contract` | 0 | 2 / 0 | `06-dsh-wire.log` |
| `node tools/sync-protocol-contract.mjs --check` | 0 | Generated contract matches | `07-sync-protocol.log` |
| `node tools/sync-release-assets.mjs --check` | 0 | Release assets match | `08-sync-assets.log` |
| `node --test bridge/test/wire-contract.test.js` | 0 | 4 / 0 | `09-bridge-wire.log` |
| `node --check crates/e-pi/src/subagents.mjs` | 0 | Syntax pass | `10-subagents-syntax.log` |
| `env CARGO_NET_OFFLINE=true node tools/verify-crate-packages.mjs --allow-dirty` | 0 both runs | **7/7** archives built independently on each run: `e-runtime`, `e-antigravity`, `e-codex`, `e-dsh`, `e-tui`, `e-pi`, `e-agent` | `11-packages-early.log`, `11-packages.log` |
| `cargo test --offline --locked -p e-runtime` | 0 | Unit and doc targets ran, 0 tests in each | `12-runtime.log` |
| `cargo test --offline --locked -p e-tui --lib` | 0 | 623 / 0 | `13-tui.log` |
| `cargo test --offline --locked -p e-codex --test native` | 0 | 2 scenario groups passed: lifecycle; continuation and policy | `14-codex.log` |
| `cargo test --offline --locked -p e-antigravity --test native` | 0 | 2 scenario groups passed: lifecycle; continuation and absence | `15-antigravity.log` |
| `cargo test --offline --locked -p e-dsh --lib` | 0 | 82 / 0; 1 existing ignored Windows `cmd` process-tree case | `16-dsh.log` |
| `cargo test --offline --locked -p e-pi --lib` | 0 | 76 / 0 | `17-pi.log` |
| `cargo test --offline --locked -p e-agent --bin eagent` | 0 | 61 / 0 | `18-agent.log` |
| `python tools/wave3-conpty.py` | 0 | 5 reported scenario groups passed, 0 failed | `19-wave3.log` |
| `python tools/wave4-conpty.py` | 0 | 7 reported scenario groups passed, 0 failed | `20-wave4.log` |
| `doco check e-agent-runtime` | 0 | Mechanical pass; unfinished tasks, blockers and reference warnings | `doco-runtime.log` |
| `doco check e-agent-history` | 0 | Mechanical pass | `doco-history.log` |
| `doco check e-agent-codex` | 0 | Mechanical pass | `doco-codex.log` |
| `doco check e-agent-antigravity` | 0 | Mechanical pass | `doco-antigravity.log` |
| `doco check e-agent-switching` | 0 | Mechanical pass; unfinished task 2.1 | `doco-switching.log` |
| `doco check e-agent-delegation` | 0 | Mechanical pass | `doco-delegation.log` |
| `git status --short` | 0 | Empty before writing this report | `28-status-before-report.out`, `30-hygiene.log` |
| `git diff 51f0445..HEAD -- README.md` | 0 | Empty | `29-readme-diff.out`, `30-hygiene.log` |

### Disposable CLI and native no-turn ledger

`<tmp>` denotes a fresh state, workspace or home directory as appropriate. `eagent` below is the tested executable; `codex` is the installed native `codex.exe`, not a fixture or shell shim. The product and native probes inherited disposable homes and did not inherit provider credentials.

| Command or ConPTY scenario | Exit | Result | Log |
|---|---:|---|---|
| `eagent --help` | 0 | Pass; stale Antigravity wording noted below | `23-product-rerun.log` |
| `eagent --version` | 0 | `eagent 0.1.4` | `23-product-rerun.log` |
| `eagent --state-dir <tmp> resume` | 0 | Empty recent list on fresh state | `23-product-rerun.log` |
| `eagent --state-dir <tmp> history list` | 0 | Empty history list on fresh state | `23-product-rerun.log` |
| `eagent --state-dir <tmp> --agent not-a-backend` | 1 | Expected rejection: unknown backend | `23-product-rerun.log` |
| `eagent --state-dir <tmp> resume not-an-e-id` | 1 | Expected rejection: `ConversationId must be 32 lowercase hexadecimal digits` | `23-product-rerun.log` |
| `DSH_HOME=<tmp> eagent dsh clean` | 0 | `Nothing to clean.` No deployment or service start | `23-product-rerun.log` |
| `codex --version` | 0 | `codex-cli 0.172.0` | `21-native-codex.log` |
| `codex app-server --listen stdio://` | 0 | `initialize` → `initialized` → `model/list`: 11 entries; clean stdin EOF exit. No thread or turn requested | `21-native-codex.log` |
| `eagent --state-dir <tmp> --agent codex --cwd <tmp>`; close without sending | 0 | Detached, no binding, unchanged `CODEX_HOME`; zero starts verified by Windows Job accounting | `23-product-rerun.log`, `24-job-count.log` |
| `eagent --state-dir <tmp> --agent antigravity --cwd <tmp>` with isolated PATH; send one draft, then close | 0 | Detached open, `Native agy executable not found; configure an absolute executable path` on send; zero starts, no binding, draft retained and checkpointed | `23-product-rerun.log`, `24-job-count.log` |

The real Codex driver passed 2/2 checks. The first disposable product driver exited 1 (7/9 assertions passed): two output matchers expected wording the product does not promise. The product had in fact rejected the malformed ID and shown the `agy` error with the draft visible. Only the disposable driver matchers were corrected; the full rerun exited 0 (9/9). Both supplemental counted ConPTY runs exited 0 (2/2); cumulative Windows Job totals were exactly 2 in each run (launcher and `eagent`), so even a short-lived backend child would have been counted. The optional WMI event registration attempt exited 1 (access denied); Job accounting did not require it. Host `where.exe agy.exe` exited 1 (not found). Baseline Git identification, snapshot extraction and binary hashing exited 0 (logs `00`, `25`, `27`); probe subprocess commands and their exact exits are in the named logs.

## Documentation audit and polish

Reviewed [current architecture](../../../../architecture.md), [runtime and adapters](../../../../specs/runtime-and-adapters.md), [interaction and sessions](../../../../specs/interaction-and-sessions.md), [configuration and storage](../../../../specs/configuration-and-storage.md), the DSH contract, and all six `work/tasks.md` files. Current contracts distinguish application-local data from native readability (Pi-only paste delivery; local refusal for DSH and other unqualified targets). They describe the Pi/Codex switch and the read-only, `Never`-approval child route without claiming live proof or process-wide confinement. The change records identify live/native limits; the mechanical Doco passes do not resolve the open runtime or switching tasks.

- **Documentation drift:** The final Codex task note says attached switching remains unavailable without qualifying that this was its adapter-stage status. The current contract and fresh Wave 3 proof cover the application-owned Pi/Codex switch with fixtures, not live switching. The switching task's reference to application-owned results being reserved for Wave 4 is historical; Wave 4's constrained route now has proof. Date or qualify those notes rather than expanding the claimed scope. The earlier runtime SCC failures are historical; the current baseline passed 11/11.
- **CLI copy:** `crates/e-agent/src/main.rs:20` still says Antigravity “prompt handling unavailable.” That blanket wording conflicts with the shipped ACP fixture-tested prompt path. Distinguish implemented handling from the requirement for an installed native CLI and the outstanding live qualification.
- **Release and lint warnings:** Offline packaging succeeded but Cargo flagged yanked locked versions `clipboard-win 5.4.1`, `wasmi 2.0.0` and `wasmi_core 2.0.0`. Review dependency pins before a broader release; the warning is not a vulnerability finding. Packaging also reports excluded DSH/Pi integration-test files; the checkout ran those gates independently. Clippy remained non-fatal, including the two timing-example warnings. Doco's runtime reference and open-task/blocker warnings, and switching's unfinished-task warning, remain recorded.
