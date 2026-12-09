<!-- doco:change mode=proposal-only -->
<!-- doco:lifecycle v=1 created-at=2026-12-09T06:59:34Z completed-at=- archived-at=- -->
# delegated-result-preview

## Purpose
The task strip settles without showing what a child returned. Give the owning conversation a compact result preview without changing when or how the parent receives the result.

## Scope and acceptance
- On successful application-owned child settlement with text, append one preview to the owning live transcript. Failures, cancellations, empty results and delivery receipts do not append this row.
- Show `↩︎ <label> <first line>` aligned with activity rows, with one blank row above and below. Use the child's square color for the arrow, primary text (Mist in Ferra) for the name, and activity detail (Bark) for the preview. Clip to available cells at grapheme boundaries with one `…`, without wrapping.
- Support the default runner and the shared Pi/Codex actor. Shared sessions have no strip and use the first square color. A live shared preview follows the contiguous subscription stream; durable history and replacement snapshots do not restore it.
- Preserve the task strip, result-delivery timing and task ledger; do not forward the visual row to any backend. Verify one-row layout at narrow width and first-line-only projection through shared IPC.

## Result
Pending — not completed.
