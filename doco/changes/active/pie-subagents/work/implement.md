# Implementation design

## Baseline and goals
Pi already loads a public companion for native controls. Keep the existing side conversations independent. Preserve ongoing selection-layout edits in the worktree.

## Overall approach
The companion enables delegation on native session start, including reload. The adapter normalizes private status snapshots and passes through an explicit user-change marker; initialization and task-only snapshots do not carry it. DSH does not advertise the capability.

## APIs and data model
<code>/subagent [on|off]</code> toggles or sets per-session capability. No persistent settings. `spawn_agent(label, task, model?, thinking?)` admits up to three runs. `resolve_model_alias(letter)` checks the native catalog and returns the exact route and a nullable thinking default. Both tools follow the same delegation switch. A short Pi system-prompt override explains their use without persisting the guidance or embedding alias data. One owner-scoped snapshot has the capability and up to six colored label/status entries. Capture bounded final output, not the event stream.

## Algorithms and rules
Run a fresh `--print --no-session` child with inherited workspace and project trust, and the requested or inherited model and thinking level, without the pie companion. Send task text via stdin. Recycle the oldest settled display slot if necessary. On completion use Pi custom follow-up delivery with turn triggering. Invalidate ownership before disable/shutdown cleanup. Hide the tool on disable. Project actual user-driven mode changes as muted frontend-only transcript notices instead of showing the mode in the footer. Allocate the bottom rule among shell/macro, side opening, compact task entries and Tips.

For alias lookup, the adapter atomically publishes a minimal private workspace snapshot from the existing frontend settings. Both conversations read that projection on demand, including after live config updates; native availability is evaluated in the calling conversation. The snapshot does not replace the shared config as the source of truth.

## Fixed decisions and discretion
No recursive delegation, child management, persistence, DSH protocol changes or new bindings. Exact palette and capacity are implementation choices. No blocking decisions.

## Verification and documentation impact
Verify the real companion via offline native RPC, type-check both adapters and exercise existing focused suites. Update runtime, interaction and presentation contracts and architecture.
