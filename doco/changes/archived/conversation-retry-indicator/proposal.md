<!-- doco:lifecycle v=1 created-at=2026-12-03T14:23:01Z completed-at=2026-12-07T08:52:34Z archived-at=2026-12-07T08:52:35Z -->
# Conversation retry indicator

## Purpose

Show why an interactive conversation is retrying, which attempt it is on, and how long a known backoff lasts. The message should remain readable after backoff ends. Today waiting retries use a static dot; Pi fallback can replace the error with “Retrying”; Codex retry notifications do not reach the conversation transcript.

## Scope and acceptance

- Cover Pi native and fallback retries, DSH model retries and Codex automatic retries in the owning interactive pane, including Pi side conversations. No retrier, retry-policy change, Antigravity inference or delegated task-strip redesign.
- While waiting or attempting, render one message-area activity per correlated retry sequence: `<icon> <attempt> <info>`. Only the icon rotates: one red cell cycling through vertical bar, slash, hyphen and backslash at the configured spinner cadence. Count from one; use 2/5 for a known limit, 2 otherwise. Keep the latest safe error visible. Show a localized seconds-resolution countdown during known backoff, not an invented timeout. Example: “/ 2/5 00:17 后重试 · 429 Too Many Requests”, then “- 2/5 429 Too Many Requests”.
- Update a sequence in place. Stop the animation when retrying stops; distinguish success, cancellation and final failure, keeping the final error readable. Do not duplicate the same correlated final error in adjacent rows or hide unrelated errors. Ordinary errors must not start a spinner.
- Preserve pane ownership, native settlement, child reporting, history compatibility and idle scheduling. Update the presentation and runtime contracts when delivered.

## Result

Delivered a pane-owned retry activity for Pi, DSH and Codex, preserving attempts, reported delays and error reasons without changing retry policy. Local protocol and rendering checks verified all four spinner phases, narrow layouts, retry correlation, terminal outcomes and static replay. No live provider outage or physical terminal display was exercised.
