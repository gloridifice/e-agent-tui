# Shared model routes checkpoint

- Shared IPC v11 accepts a controller's agent-qualified `/model` or `/effort` selection with the same control-generation and native-binding fences as other mutations. Detached selection broadcasts the pending route without starting a worker, submitting input, or modifying the composer. Fresh unsaved conversations remain ephemeral; saved conversations retain the route across service restart independently of any legacy draft. The next eligible prompt still requires exact native route confirmation, admission, and settlement.
- The picker uses independent metadata probes for Pi, Codex, and Antigravity, falling back to saved catalogs on probe failure. Model marks use the existing backend-scoped picker resolution. Marked prompts and selecting DSH remain unavailable on this route.
- Verified on Windows: `cargo check --offline --locked -p e-agent --bin e -p e-server --bin e-server --target-dir ../e-shared-verify/target` and `cargo test --offline --locked -p e-server --test codex_native --target-dir ../e-shared-verify/target` passed. The separate native fixture verifies observer denial, lazy selection and reopen, unchanged legacy draft and e ID, restart persistence, and activation of the selected exact Codex route on first send. No provider was contacted. `doco context` is blocked by a pre-existing hard-linked build artifact; the individual current and active documents were read directly.

## Attached switching after the delegated-history merge

- The actor prepares a fresh, route-confirmed candidate without sending a prompt. It commits the new binding and selected route under the same conversation lease. Source native input, queue entries, decisions, in-flight result receipts, and unverified Codex collaboration still block replacement.
- The conversation keeps its application child workers, but the replacement parent gets a new task endpoint and cannot inherit decisions, access old tasks through that endpoint, or receive old results. A result already pending at commit or completed by a retired parent's child afterward stays in task history as `Unreconciled`.
- Store v12 accepts both v11 variants (shared-route storage or delegated child transcripts). The read-only task APIs identify the delegated-transcript variant without triggering migration.

Windows verification:

- `cargo test --offline --locked -p e-server --test codex_native --target-dir ../e-shared-verify/target` passed. Two IPC clients watched a real `e-server` replace a Codex binding while one application child was running and another finished during candidate startup. The same conversation remained leased. Both old results became `Unreconciled` and the read-only task details retained both child transcripts. The fixture denied observer selection, selection with a parent review or queued prompt pending, stale approval answers, old-child cancellation on the replacement binding, and switching away from unverified native collaboration. The replacement accepted an ordinary prompt without receiving a retired result or decision.
- `cargo check --offline --locked -p e-agent --bin e -p e-server --bin e-server --target-dir ../e-shared-verify/target` passed. `cargo test --offline --locked -p e-server --lib storage::tests --target-dir ../e-shared-verify/target` passed all four scoped tests, including both competing v11 shapes and pre-upgrade read-only inspection.
- The fixture used deterministic Codex processes with no live provider. Cross-backend switching, interactive TUI and Unix were not exercised in this checkpoint.

The default gate, `/tasks` UI and Doco lifecycle are unchanged.
