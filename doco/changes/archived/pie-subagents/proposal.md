<!-- doco:lifecycle v=1 created-at=2026-11-20T10:02:47Z completed-at=2026-12-03T04:11:04Z archived-at=2026-12-07T08:44:54Z -->
# pie-subagents

## Purpose
Let a Pi conversation delegate a bounded task and continue working, without opening or taking focus from another conversation.

## Scope and acceptance
Default to on. <code>/subagent</code> toggles; <code>/subagent on</code> and <code>/subagent off</code> are idempotent. The mode is not shown in the footer; only an actual user-driven change appends a muted message to the current conversation. The parent chooses a one-word work label and receives a task ID immediately. It may override the model or thinking level for that child without changing its own settings. A temporary child runs in the same workspace and sends one bounded native follow-up to its owning conversation, waking an idle parent. The composer bottom rule shows compact, display-only colored squares and labels. Session replacement must not deliver stale work. No recursive tool, inbox, child transcript, split pane, management commands or resume support.

While enabled, provide concise English delegation guidance outside saved history. The parent looks up a requested frontend model letter and its saved thinking default, then calls `spawn_agent` with the canonical model route, not the alias. Use the user's requested thinking level before the saved default; if neither is set, choose one based on the task. Unknown or unavailable marks do not fall back to another model.

## Result
Delivered native Pi subagents with bounded concurrent tasks, explicit model and effort overrides, runtime guidance and model-letter resolution, and automatic results to the owning conversation. Native Pi on Windows with a local model endpoint verified tool exposure and withdrawal, alias resolution, staggered child results, and status cleanup. Companion syntax and scoped Rust checks passed. Hosted-model behavior was not exercised; application-owned delegation is separate.
