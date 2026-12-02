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

## Policy decision

Wave 4c authorizes only the same-workspace, native-ambient-read, network-disabled sandbox with `ApprovalCeiling::Never`. The application supplies identical requested and parent ceilings. The Codex adapter does not map `AskOnce` to `on-request`: [Codex allows an approval to authorize actions outside the sandbox](https://developers.openai.com/codex/agent-approvals-security). An approval reviewer identifies who decides, not where the action runs. Write-capable or approval-escalating application routes remain disabled until independent confinement is available.

Other parent/target pairs, model or effort overrides, scoped artifact references and separate result artifacts were not delivered by this wave. The initial route persists a bounded summary in SQLite. No live paid model turns or independent OS sandbox qualification were run.

## Verification

- <code>python tools/wave4-conpty.py</code> passed against the built Windows executable in disposable homes with a scripted Codex app-server and a scripted Pi JSONL runtime that loaded the materialized companion. It checked policy confirmation, no side pane, binding/run-scoped admission and idempotency, HTTP 401/403, absence of bridge environment in Codex, persisted outcome before offer, rejection of a mismatched receipt, and switch release after Pi acknowledged the correlated result. It also checked the three-task cap through `Cancelling`, both cancel paths, admission during a Pi result run, rejection of a widened sandbox before <code>turn/start</code>, and transport loss and restart with no replay. The existing v4/v5 migration and switch-commit race cases also passed.
- <code>python tools/wave3-conpty.py</code> passed all switching and paste scenarios.
- Offline locked build and tests passed: DSH architecture 11/11, Pi architecture 2/2, Codex and Antigravity native fixtures, TUI library 623/623, and eagent binary 61/61. Workspace Clippy passed with warnings; formatting and companion syntax checks passed.
- `doco check e-agent-delegation` and `doco check e-agent-switching` passed mechanical checks (switching retains its existing unfinished-task warning). Both changes remain active.
