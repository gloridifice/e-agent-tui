# Private frontend draft persistence

The shared frontend owns bounded `SavedComposer` checkpoints, keyed by an explicit `EAGENT_DRAFT_CLIENT` identity and e conversation ID in the selected private state root. An exclusive OS lock is held across subscription changes; competing processes with the same slot stay memory-only. Missing identity is also memory-only rather than inferring ownership from terminal variables. See the [storage contract](../../../../specs/configuration-and-storage.md#shared-frontend-drafts).

A live input always takes precedence over disk and legacy seeding, including a deliberate clear. The client checkpoints before dispatch and after the matching reply without changing the admission rule. Checkpoints do not restore IPC requests or prompt history. The server never receives them.

## Verification

- Windows paired binaries: `cargo build --offline --locked -p e-agent --bin e -p e-server --bin e-server --target-dir ../e-shared-verify/target` passed.
- Windows ConPTY: `../e-shared-verify/private-draft-restart.py` checked the before-dispatch checkpoint with native admission held, a newer edit surviving admission, separate live observer and duplicate-slot processes, and recovery after killing and relaunching the owning process. An unqualified process saw neither draft and the fixture admitted only one turn (`private-draft-ui-_nra4egy`). A separate `--before-reply` run killed the owning frontend before native admission; its newer draft recovered, releasing the native gate admitted only the original request, and no request was retried (`private-draft-ui-u_dlqj72`). No provider was contacted.
- `cargo test --offline --locked -p e-agent --bin e shared_frontend::private_drafts::tests --target-dir ../e-shared-verify/target` passed. It covers per-conversation and per-client isolation and precedence of an explicitly cleared checkpoint over a legacy seed. Scoped rustfmt and `git diff --check` passed.
- Unix runtime verification is deferred. This checkpoint does not close integrated cutover acceptance.
