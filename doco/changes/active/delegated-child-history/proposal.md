<!-- doco:change mode=proposal-only -->
<!-- doco:lifecycle v=1 created-at=2026-12-09T06:33:59Z completed-at=- archived-at=- -->
# delegated-child-history

## Purpose
Delegated tasks retain a ledger and result summary, but their application transcript is not available to the user.

## Scope and acceptance
- Allocate one application conversation per admitted task, atomically with the task row. Repeated admissions keep the first identity; legacy tasks remain readable without a child ID.
- Persist the child's sanitized transcript as it runs, without reasoning, raw tool data, or a second worker. Retain it after exit and restart.
- Exclude children from normal resume lists before pagination and reject explicit interactive opens. Expose the ID and read-only history through task inspection.
- Keep native approvals, cancellation, and parent result delivery unchanged.

## Result
Pending — not completed.
