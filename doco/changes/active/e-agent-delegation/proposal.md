# e-agent-delegation

## Purpose

Give the parent agent one entry point for asynchronous delegation, including same-agent tasks. Keep runtime launch details behind that entry point.

## Scope and acceptance

- Depends on doco:e-agent-runtime and doco:e-agent-history; each target runtime depends on its qualified adapter. Switching integration follows doco:e-agent-switching.
- Expose namespaced host tools e_delegate, e_task_status and e_task_cancel with target agent and optional directory, model and effort. Show each child's short task label and live retry state in the owning composer's status strip. Parent selection is unchanged; children do not occupy main/side panes.
- Persist stable task identity, parent run/binding/epoch, task state, bounded result summary and delivery state. A task finishing is separate from parent consumption of its result.
- Enforce caller ownership, finite capacity and no recursive application-owned delegation. Launch each child as a fresh ordinary session with the target runtime's native policy, not a delegated sandbox or inherited approval. Do not expose DSH until its adapter can correlate task settlement.
- In guided parent sessions, recommend only `e_delegate` and use the same coordinator for the manual <code>/delegate</code> command. Do not register the separate Pi launcher there. Disable Codex native subagent features per managed parent binding; where an adapter cannot control provider-native tools, report that limitation instead of claiming removal. Preserve model alias lookup as a non-launching tool.
- Provide explicit per-task cancellation and identity-labelled approval/question routing. Pending child work or result delivery blocks parent /agent switching. No automatic replay after uncertain crash.
- The parent's directory is the default, not an isolation boundary. Users and parents can choose another existing directory. No automatic worktrees, remote execution or process pooling in this change.
- Only explicitly authorized fixture changes; no root README edits, completion or archive.

## Result

The initial read-only wave was delivered. The follow-up replaces that launch policy with ordinary target sessions without changing task ownership or result delivery. Verification is tracked in work/tasks.md.
