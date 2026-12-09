# Shared DSH checkpoint (2.3)

## Contract mismatch and bounded scope

The approved bridge v11 increment adds `shared-input` with binding-scoped request IDs and separate native admission and settlement capabilities. The shared actor fences an attempt durably before dispatch. It accepts only evidence scoped to the current native session and request; settlement must also match the admitted native message ID. A capable peer can unlock a later ordinary send after settlement and while the session is eligible. The production bridge advertises admission only. If admission cannot be confirmed, the draft is preserved. The actor does not replay unresolved work after frontend or native disconnect.

The gated fresh route uses the real `DshFactory`, setup readiness, token handling, service acquisition and release, and interactive full-access launch. Matching user and finalized answer events remain transcript observations, not settlement. No other native controls are admitted. Join and last detach do not start, replace or close the worker. Saved history without its live worker is read-only; there is no native continuation, application history handoff, or delegation.

## Native API audit

DSH `0.1.1-rc.2` exposes stable `UserMessage.id` and `agent/inbox/inserted` with the exact live agent and message. `AgentLoop.followup` commits the inbox splice before waking the driver; the event can prove inbox admission. `apiProxy.sessions.prompt` returns only `{ accepted: true }` after scheduling and does not return a native message identity. The inbox also emits per-message claimed/discarded notifications. A claim identifies its owning turn, but that turn's end does not account for follow-on work (for example, plugins may start further work), and `Agent.whenIdle()` explicitly does not identify which message settled. `foldConsumedWork` accounts for a log or suffix rather than a message. No whole-operation terminal fence was found for ordinary follow-ups.

## Verification of v11

- Windows: `cargo test -p e-server --test dsh_shared --test dsh_wire_contract --target-dir ../e-shared-verify/target` passed (six tests), including rejection of an older bridge before dispatch. The evidence-limited cases tested no-evidence and admission-only behavior, shared progress and last-detach/rejoin, explicit uncertainty or accepted-but-unsettled storage, and no second dispatch. The settlement-capable **wire consumer** case exercised two distinct requests, rejected wrong-session, wrong-message, premature, duplicate and stale evidence, and persisted the second admission without retry after native disconnect. It does not assert that DSH can produce settlement evidence.
- Windows: mounted, installed and started the upgraded bridge in an isolated `DSH_HOME` staging profile with a loopback ephemeral port and no model credentials. A real native inbox splice contained the same message ID as `input-admitted`; `welcome` advertised admission but not settlement. Wrong-session, duplicate and second requests produced no additional native user inbox insertions or acknowledgements. `tools/verify-dsh-upgrade.mjs` passed for the deployed profile after bringing the routing fixture's optional injection and model RPC stubs up to date. No live profile was changed.

- `npm test` in `bridge/` passed (113 tests), as did the scoped Rust DSH suite (84 passed, one ignored), formatting, `git diff --check`, both generated checks and `doco check shared-session-server`. The package verifier packed the workspace, checked the extracted bridge mirror and started archive-only builds under `../e-shared-verify/dsh-v11-package-target`; see `../e-shared-verify/dsh-v11-package2.log` for final build status.

## Pre-upgrade checkpoint

- Windows: `cargo test -p e-server --test dsh_shared --test dsh_wire_contract --target-dir ../e-shared-verify/target` passed (three tests). The shared test drove the production `e-server` executable and DSH WebSocket worker against a loopback fixture and a temporary setup record. A second IPC client saw the same active binding, partial response and subsequent stream sequence. The fixture released the answer only after presence reported zero attached frontends. Rejoin retained the original binding and uncertainty; a second prompt after native idle was rejected. The store contained the finalized answer exactly once and one uncertain delivery, with no run outcome or native continuation. Only one WebSocket connection and text input were allowed.
- Windows: both product binaries passed `cargo check`. The Codex, Pi and Antigravity native fixtures and scoped server architecture test passed. Scoped `rustfmt --check`, `git diff --check`, both generated bridge checks and `doco check shared-session-server` passed. `doco context` rejected the pre-existing hard-linked `target/release/e.exe`; selected documents were read directly.

## Remaining

Task 2.3 DSH native multi-turn acceptance is blocked on an upstream whole-operation terminal event or completion handle for the exact accepted native message ID, including failure/cancellation and owned follow-on work, without inferring it from an owning turn or agent quiescence. The staged run exercised installed-host admission but not provider inference, the gated TUI, Unix runtime, or a worker-launched managed DSH process. Tasks 2.3 and 2.4 stay open.
