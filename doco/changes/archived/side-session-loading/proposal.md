<!-- doco:lifecycle v=1 created-at=- completed-at=2026-12-07T08:52:49Z archived-at=2026-12-07T08:52:50Z -->
# Interactive side panes during startup

## Purpose

Pi split creation currently waits for the derived session to be ready before showing its pane. Open the split immediately so the user can edit and submit while it loads without blocking the source.

## Scope and acceptance

- Bare <code>/side</code> keeps its latest-user-message fork; <code>/side new</code>, <code>/side clone</code>, and <code>/side fork</code> retain their existing session semantics. The explicit fork chooser remains source-owned. Toggling focus, swapping, and closing do not launch sessions.
- The new pane takes focus on opening, has a blank transcript and loading metadata, and accepts editable input and explicit send requests. Startup sends wait in FIFO order for the qualified session. Readiness does not move focus, send an unsubmitted draft, or overwrite a composer the user has edited.
- A startup failure leaves the draft and unsent queue visible without automatic retries. Cancellation retires pending work and stale results cannot attach. Native permissions, workspaces, and provider support do not change.

## Acceptance

Validate the visible split and queue lifecycle before and after startup, including explicit fork selection, focus changes, failure and cancellation. Run an application build and relevant existing checks; do not add tests without approval.

## Result

Delivered immediate editable Pi side panes with explicit FIFO startup sends, a source-owned fork chooser, and preserved drafts and focus on readiness, failure or cancellation. An isolated Windows run with real Pi and a localhost model stub exercised all four creation forms, focus and swap, queue delivery and launch failure. Scoped checks, the release build, formatting and Clippy passed. No remote model was used.
