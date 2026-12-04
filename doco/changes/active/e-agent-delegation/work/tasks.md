# Execution tasks

## Wave 4c: attached Pi → read-only Codex

- [x] 1.1 Admit and persist application tasks.
  - Acceptance: verified parent binding, depth one, v5 ledger, and a cap of three active tasks per state root.
- [x] 1.2 Implement asynchronous child lifecycle and receipt delivery.
  - Acceptance: ephemeral `ReadOnly` / `Never` child, no change of panes, and a settled outcome persisted before delivery. An interrupt reply alone cannot settle cancellation.
- [x] 1.3 Connect interactive commands and authenticated Pi tools.
  - Acceptance: <code>/delegate</code> and <code>/tasks cancel</code> are separate from native `spawn_agent`. A correlated receipt or explicit dismissal of an unreconciled result releases the application-task switch hold.
- [x] 2.1 Verify the first route and synchronize current contracts.
  - Acceptance: the Windows ConPTY gate covers the supported pair with scripted workers and the materialized companion.

## Original Wave 4c policy (superseded for application tasks)

Wave 4c authorized only the same-workspace, native-ambient-read, network-disabled sandbox with `ApprovalCeiling::Never`. The application supplies identical requested and parent ceilings. The Codex adapter does not map `AskOnce` to `on-request`: [Codex allows an approval to authorize actions outside the sandbox](https://developers.openai.com/codex/agent-approvals-security). An approval reviewer identifies who decides, not where the action runs. Write-capable or approval-escalating application routes remain disabled until independent confinement is available.

Other parent/target pairs, model or effort overrides, scoped artifact references and separate result artifacts were not delivered by this wave. The initial route persists a bounded summary in SQLite. No live paid model turns or independent OS sandbox qualification were run.

## Verification

- <code>python tools/wave4-conpty.py</code> passed against the built Windows executable in disposable homes with a scripted Codex app-server and a scripted Pi JSONL runtime that loaded the materialized companion. It checked policy confirmation, no side pane, binding/run-scoped admission and idempotency, HTTP 401/403, absence of bridge environment in Codex, persisted outcome before offer, rejection of a mismatched receipt, and switch release after Pi acknowledged the correlated result. It also checked the three-task cap through `Cancelling`, both cancel paths, admission during a Pi result run, rejection of a widened sandbox before <code>turn/start</code>, and transport loss and restart with no replay. The existing v4/v5 migration and switch-commit race cases also passed.
- <code>python tools/wave3-conpty.py</code> passed all switching and paste scenarios.
- Offline locked build and tests passed: DSH architecture 11/11, Pi architecture 2/2, Codex and Antigravity native fixtures, TUI library 623/623, and eagent binary 61/61. Workspace Clippy passed with warnings; formatting and companion syntax checks passed.
- `doco check e-agent-delegation` and `doco check e-agent-switching` passed mechanical checks (switching retains its existing unfinished-task warning). Both changes remain active.

## Ordinary native sessions follow-up

- [ ] 3.1 Launch ordinary Pi, Codex and Antigravity sessions from application tasks.
  - Acceptance: an explicit directory and route reach native startup; native permissions, approval and question handling are not replaced by a delegated policy. Result delivery and cancellation stay binding-scoped.
  - Implementation is in place. End-to-end child turns with the installed runtimes, including approval and result receipt, have not been exercised. The existing Wave 4c ConPTY fixture asserts the superseded sandbox and was not rerun.
- [x] 3.2 Synchronize current contracts and check the changed build and adapter paths.
  - Acceptance: architecture, contracts and Help describe native sessions and directory/model overrides; scoped checks pass.
  - Verification: offline `cargo build -p e-agent`, existing `native` fixtures for `e-codex` and `e-antigravity`, `e-runtime` delegation guidance tests, <code>node --check crates/e-pi/src/subagents.mjs</code>, workspace formatting and Clippy, and `doco check e-agent-delegation`.

## Unified delegation entry point

- [x] 4.1 Route guided parents through `e_delegate` for same-agent and cross-agent work.
  - Acceptance: shared guidance defaults to doing the work directly, managed Pi registers only the application launcher and alias lookup, managed Codex requests native subagent feature overrides on start and resume, and the terminal command still uses the same coordinator. ACP guidance does not claim control of Antigravity's native tools.
  - Verification: existing `e-runtime` guidance and `e-codex` native checks, Pi companion syntax and managed registration smoke check, scoped Rust formatting, an offline release build, and `doco check e-agent-delegation`. Codex 0.172.0 source inspection confirmed the override semantics; live model tool visibility on fresh start and cold resume was not exercised.

## Composer task strip

- [x] 5.3 Remove routine application-task notices from the conversation.
  - Acceptance: preserve the [status strip and interaction contract](../../../../specs/presentation.md#screen-and-copy), explicit task inspection, and parent result delivery.
  - Verification: reviewed manual and bridge launch, interaction, settlement and receipt paths; `cargo check --offline --locked -p e-agent --bin eagent` passed. Not exercised with a live provider.

- [x] 5.1 Show named application tasks in the owning pane.
  - Acceptance: [status strip contract](../../../../specs/presentation.md#screen-and-copy).
  - Verification: Windows ConPTY smoke with existing scripted workers showed concurrent <code>/delegate --label</code> entries and their automatic expiry after settlement. Existing delegation guidance tests, Pi companion syntax, the locked offline build, and workspace formatting and Clippy passed. Managed tool calls were checked at the schema and source level, not through a live model.
- [x] 5.2 Show child retries only in the owning pane's task strip.
  - Acceptance: [child retry contract](../../../../specs/runtime-and-adapters.md#background-delegation) and [status strip contract](../../../../specs/presentation.md#screen-and-copy).
  - Verification: Windows ConPTY with scripted Pi/Codex workers observed the four red frames, no retry text in the transcript, normal squares on recovery, spinner cleanup on fallback cancellation, and rejection of stale or non-retrying Codex errors. Codex 0.172.0 generated schema confirmed the native retry field. Locked offline build, workspace formatting and Clippy, existing Codex native checks, and the TUI animation check passed. No live providers were contacted.
