<!-- doco:change mode=proposal-only -->
<!-- doco:lifecycle v=1 created-at=2026-12-03T07:40:15Z completed-at=2026-12-07T08:52:42Z archived-at=2026-12-07T08:52:44Z -->
# Preserve native assistant and tool chronology

## Purpose
Codex text items in the same turn share one display identity, so a final answer can replace a pre-tool update and appear above the tool. Antigravity ACP can merge text on both sides of a tool into one answer with the same effect.

## Scope and acceptance
- Match Codex deltas and completion to the same native item, with separate display identities for different items. Preserve chronological display in native snapshots as well as live turns; retain the existing item ledger and explicit bounds.
- ACP does not identify individual assistant messages in standard text chunks. Keep adjacent chunks together, settle the current text segment before projecting a new tool activity, and start post-tool text in a distinct segment. Updates to an existing tool do not split text. Keep loaded text-only snapshots distinct without exposing omitted tool payloads. Preserve prompt settlement, cancellation, byte bounds and detached-work safeguards.
- Preserve binding ownership, local history format, tool permissions, frontend neutrality, and existing copy/preview behavior. Do not reorder tool rows or change headless export scope.
- Verify both adapters with isolated tool-interleaved streams, repeat turns and existing checks, without running live model turns.

## Result
Implemented Codex item correlation and Antigravity text segmentation in the adapters. Live identities are binding-scoped; native display snapshots keep separate text items without changing export or storage formats.

Verification: isolated Windows ConPTY runs exercised two turns each with Codex web search and command activity and with ACP tool updates during the final text stream. Pre-tool text and final answers stayed distinct and ordered, including after local reopen. Direct adapter probes verified distinct text in both native snapshots and a correctly ordered Codex search row. The build, existing native fixture targets, 11 architecture checks, formatting, and diff checks passed. No live model turns ran.
