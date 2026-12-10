# Shared prompt-record repair

Second repair batch: restore explicit Pi skills, native extension commands, prompt macros and temporary model/effort routes without returning live ownership to a frontend. Authentication, MCP management, native branches and side conversations remain outside this batch.

The existing ordinary submission queue does not transport a Record or its restoration baseline. The frontend Record executor cannot simply be re-enabled: disconnect would discard ownership while native work continues. Command/skill expansion also cannot use ordinary-text echo matching as its sole admission evidence.

Implement in order:

1. Preserve exact macro input and expansion at the frontend boundary, including local-only bodies, without speculative submission or a local execution queue.
2. Introduce typed shared Record admission and actor-owned execution. Keep controller/binding fences, bounded queues, captured overrides, correlated native command/admission outcomes and post-operation state fences. Restore the captured native model/effort before releasing dependent work; failed restoration remains held. Do not replay uncertain bodies.
3. Qualify skills and extension commands through the same owner. Preserve native failures and no-run results; do not turn commands into ordinary model text. Native session replacement is not enabled by this repair.
4. Verify at the frontend and real IPC boundaries, including rejection, exact text, no-run commands, native failures, route restoration, queue order and reconnect. Synchronize only delivered availability into current contracts.

Temporary routes remain Pi binding-local, as before this migration; this work does not add temporary cross-agent handoffs. Records may wait for natural settlement rather than changing a running turn's model. Native inference, credentials and extension effects remain provider-owned.

## Delivered boundary

Attached Pi bindings now carry exact native command, skill, macro and marked-prompt submissions through the server queue. Model/effort validation is shared pure runtime policy. Temporary Records capture and restore their native baseline; direct commands retain their confirmed native route effects and cannot combine that mode with temporary overrides. Command/skill catalogs survive initial activation, committed handoff and replacement snapshots. The frontend keeps the original invocation until queue acceptance and does not reuse a temporary live model as an implicit persistent next-send selection.

Local-only macro bodies keep their existing command/shell/navigation owners. Native Records still require an attached Pi binding, do not cross agents or enable native branch changes, and wait for natural settlement rather than changing a running turn's model. Those limitations remain explicit in the current interaction contract.

## Verification

- `cargo test -p e-agent --test pi_shared`: passed. The extended process fixture covers exact multiline command text, no-run completion, atomic native skill expansion, admission before echo, model/effort restoration, rejected native selection without body dispatch, unknown-command failure, failed restoration with dependent work held, observer refusal, replacement snapshots and last-detach recovery beyond the service's shutdown grace. It reads the actual application store to verify durable inputs occur once and rejected bodies leave no user record or unsettled delivery.
- The skill fixture deliberately returns command-state confirmation while inference is still running. With early transcript settlement restored temporarily, the durable assistant assertion failed (zero rows instead of one). The corrected owner waits for native run settlement and passes. A command receipt is not whole-run completion.
- `cargo test -p e-tui --lib runtime::controller::key_mapping_tests`: 23 passed. Tests cover exact macro text and recovery input, marked macro bodies, direct-command versus temporary-route ownership, unchanged drafts before acknowledgment, local-only macro effects and rejection of incompatible overrides. Temporarily restoring the previous shared-command refusal made the new regression fail because `/plan` produced no server submission; the repaired version passes.
- `cargo test -p e-runtime --lib local_ipc`: 5 passed. Local IPC was versioned for the new typed submission payload; the DSH wire contract is unchanged.
- The `e_tui_has_no_native_wire` and `workspace_has_two_product_bins` architecture filters passed. The separate full-architecture failures documented in [native controls](native-controls.md#verification) remain outside this repair; no architecture assertion was weakened.
- `cargo check -p e-agent --tests`, workspace formatting and Clippy passed; Clippy retains existing warnings outside the new Record implementation. `git diff --check` passed. Doco mechanical checks passed with the enclosing change's existing unfinished tasks and blocker warnings.

Production changes are in the actor, semantic IPC/queue policy, transcript owner and frontend admission paths. Tests extend the existing Pi process fixture and TUI controller harness; no test-only production exports or flags were added. The working tree includes earlier and unrelated changes, so aggregate Git LOC counts are not a second-batch change metric.

Blocked: none for this repair. The enclosing change remains active. This is automated fixture validation, not a live provider or physical-terminal run. No installation, live-service replacement, commit, Pi goal operation, completion or archive was performed. Authentication/MCP management, side/branch workflows, execution traces, fallback retry and comprehensive command-menu capability filtering remain outside this batch.
