# e-agent-delegation

## Purpose

Make cross-agent children application-owned asynchronous tasks, separately compatible with each native agent's own subagents.

## Scope and acceptance

- Depends on doco:e-agent-runtime and doco:e-agent-history; each target runtime depends on its qualified adapter. Switching integration follows doco:e-agent-switching.
- Expose namespaced host tools e_delegate, e_task_status and e_task_cancel with target agent/instance and optional model/effort. Parent selection is unchanged; children do not occupy main/side panes.
- Persist stable task identity, parent run/binding/epoch, effective policy, state, result artifact and delivery state. A task finishing is separate from parent consumption of its result.
- Enforce caller ownership, finite parent/global budgets and no recursive application-owned delegation initially. Child permissions never exceed the effective parent policy; unavailable enforceability is not advertised as safe.
- Keep native and application task origins distinct; expose only supported native controls. /subagent off must not promise control over unqualified native children.
- Provide explicit per-task cancellation and identity-labelled approval/question routing. Pending child work or result delivery blocks parent /agent switching. No automatic replay after uncertain crash.
- Shared workspace is explicit and non-isolated; no automatic worktrees, remote execution or process pooling in this change.
- Only explicitly authorized fixture changes; no root README edits, completion or archive.

## Result

Pending — implementation authorized after shared runtime/persistence seams; no delegated execution delivered.
