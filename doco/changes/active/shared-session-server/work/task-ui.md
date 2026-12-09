# Shared task inspection

The shared frontend runs `/tasks` and `/tasks show <task-id>` against the private SQLite store in read-only mode. Queries use the subscribed parent e ID, not the current binding, and share the ordinary frontend's formatting and page limits. A detached conversation with no ledger rows lists no tasks. Inspection neither leases nor reconciles the store, changes child/delivery state, sends a reply to an agent, nor creates a session. The transcript is the existing filtered child history, not its native transcript. Existing resume exclusions apply.

`/tasks dismiss <task-id>` uses a controller-fenced IPC action. The ledger allows only an undismissed, unreconciled result in the same conversation. Success records dismissal, not consumption; the frontend acknowledges it only after a successful reply. Existing child cancellation and approval fences are unchanged. This checkpoint does not change the startup gate.

## Verification

- The scoped Codex fixture now reads a running child's history and ledger while two clients are subscribed, rejects inspection under the child e ID and rejects observer dismissal. Its existing receipt checks ensure each result is consumed once. The route-switch fixture reads retired child history and checks that controller dismissal preserves the unreconciled delivery state.
- The combined `e-agent` and `e-server` build passed in `../e-shared-verify/target` (`../e-shared-verify/private-frontend-build.log`). The scoped storage test passed, including child exclusion from both resume lists and denial of direct child resume (`../e-shared-verify/task-ui-storage.log`).
- The [paired default candidate](default-cutover.md#integrated-windows-candidate) passed the Codex native fixture and the two-client Windows ConPTY run: controller and observer inspected one running child; observer cancellation and dismissal were rejected. In the Codex-to-Pi switch run, both terminals observed the route change, the old child's history remained readable, and controller dismissal preserved `Unreconciled` without sending the result to Pi.
