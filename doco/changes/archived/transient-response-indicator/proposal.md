<!-- doco:change mode=proposal-only -->
<!-- doco:lifecycle v=1 created-at=2026-12-07T08:06:08Z completed-at=2026-12-07T08:53:21Z archived-at=2026-12-07T08:53:22Z -->
# Transient response indicator

## Purpose
When an admitted prompt is waiting for the model and there is no visible activity, only the composer logo indicates progress. Make this wait visible in the owning conversation without suggesting that reasoning text has arrived.

## Scope and acceptance
- While following the live tail, draw one temporary line immediately after the last message: the existing activity spinner and Thinking-style label sweep, with `响应中...` / `Responding...`. Do not change the logo, the user's Thinking display preference, or the requirement that Thinking nodes have real reasoning content.
- Show it for the initial response wait, and again when the last tool finishes and the model is awaited. Replace it on the first frame with actual reasoning, answer text, tool preparation/execution, retry or another specific live progress indication. Parallel tools must all finish before the fallback returns. A pause between text chunks is not a new wait. Finishing, failing or cancelling a response must not briefly bring it back while session idle is pending.
- Do not show it for queued-only submissions, waits for user input, history replay or scrollback. Each pane owns its indicator. Never append or settle a transcript record for it: there is no retained row, copy source, selection target, Preview or history entry.
- Implement entirely in the shared frontend. Paint in the live viewport, preserve scrolling and existing attached command rows, and reuse the activity animation clock without scheduling work when idle. Add localized labels and synchronize the delivered behavior into the current presentation contract. No adapter, storage or wire changes.
- Verify the visible handoff from waiting to real work and back to waiting after tools, no residual row at turn end or on replay, and no change to semantic transcript contents, using scoped TUI checks.

## Result
Implemented a pane-local viewport indicator for the initial model wait and for the wait after the last outstanding tool. It uses the shared activity animation and does not create transcript records or alter the composer or Thinking preference. The delivered contract is in [Presentation](../../../specs/presentation.md#screen-and-copy).

## Verification

- `cargo test -p e-tui --lib transient_response_indicator` — 2 passed. Covered the handoff to reasoning, parallel tool settlement, streamed output, cancellation before idle, replay, queued-only and user-input waits, scrollback, and selection/copy exclusion with an attached local command.
- `doco check transient-response-indicator` — mechanical checks passed.
