# Subagent capabilities and cross-agent delegation

**Status: Research only. No implementation or test changes authorized.**

Follow-up to [multi-agent sessions](multi-agent-sessions.md). The requested addition is the ability to run children using different agent runtimes, not merely different models inside one runtime.

The user has confirmed the earlier direction: a common index plus readable exports for old native sessions, and configurable long-paste conversion to path-only `.txt` attachments, with a manual conversion entry point. Those product choices do not approve every mechanism in either research document.

## 1. Findings in brief

1. `e` currently implements **Pi-owned, ephemeral Pi child processes**. Model and thinking overrides exist, but there is no target-agent parameter or runtime factory. Selecting a GPT model in Pi is not launching Codex.
2. Native Codex and Antigravity subagents are separate integration concerns. They should remain native-owned, with observations and controls exposed only where the adapter can support them.
3. `m3code` explicitly distinguishes `provider_native` from `app_owned` children. Its application-owned `delegate_task` resolves another provider instance/driver and creates an independent child thread. This is the closest reference for the requested cross-agent behavior.
4. The recommended direction for `e` is **native compatibility plus application-owned cross-agent tasks**, sharing the proposed agent registry and runtime workers. Do not extend Pi's `spawn(process.execPath, ...)` launcher into a collection of unrelated CLI commands.
5. Reliable task identity, result delivery, approvals, cancellation, and workspace ownership matter more than a generic `supports_subagents` flag.

## 2. Scope and evidence limits

This investigation read current working-tree contracts and implementation in `e`, selected source paths in `G:/MyProjects/Chore/m3code`, and current official Codex/Antigravity documentation. It did not launch agents, authenticate, run paid model work, inspect users' native session databases, or run tests.

Both checkouts have concurrent/uncommitted work. In particular, the current Pi implementation has evolved since the first multi-agent report: delegation now defaults to enabled, and alias lookup plus delegation guidance are present. The findings below describe the inspected working tree, not a previously released binary. The large reference adapter/orchestrator modules were sampled by responsibility rather than audited in full.

Official native CLI features do not automatically establish app-server/ACP parity. Installed-version behavior and transport capabilities still need qualification. No claim of an all-pairs working cross-agent matrix is made.

## 3. Distinguish three concepts

| Concept | Example | Owner |
| --- | --- | --- |
| Different model, same runtime | Pi parent starts a Pi child using another provider/model | Pi integration; same agent harness |
| Native subagent | Codex creates a Codex child through its own model-facing tools | Native agent; frontend observes and uses qualified native controls |
| Application-owned cross-agent task | Pi parent delegates a review to a new Codex runtime, or Codex delegates research to Antigravity | Application task coordinator; adapters run children |

`/agent` replaces the focused conversation's active runtime. A cross-agent delegation starts another runtime without changing the parent's agent or model. A side pane is a presentation choice; children should not consume the two existing main/side slots merely because they run in the background.

## 4. Current `e` capabilities

### Pi: implemented, but Pi-specific

Sources: `crates/e-pi/src/subagents.mjs`, `auth_companion.mjs`, `adapter/status.rs`, and the current background-delegation contracts.

| Aspect | Observed behavior |
| --- | --- |
| User control | `/subagent` toggles; `/subagent on` and `off` are idempotent. Session startup enables delegation; reload/replacement/restart restore the enabled default and do not restore task entries. |
| Model-facing tools | `spawn_agent` and `resolve_model_alias`. Enabled sessions receive short English guidance via `before_agent_start`, not an injected alias table. |
| Task parameters | Required `label` and self-contained `task`; optional exact `model` and `thinking`. No runtime/agent selector. |
| Alias routing | A lowercase frontend model mark resolves to a canonical provider/model and saved default thinking level; the parent then calls `spawn_agent`. This is model routing, not harness routing. |
| Execution | Launches this Pi installation's CLI through `process.execPath`, with `--print --mode text --no-session`. Not a reusable child RPC worker. |
| Context | Child receives the task, not the parent's conversation history. It uses the parent's cwd and project-trust selection. |
| Tools | Passes a whitelist intersection of the parent's active built-in tools, including read/edit/write/shell tools where active. The parent companion's delegation tools are not passed to the child. This is not an OS sandbox or a general account isolation mechanism. |
| Concurrency | Three running children per delegation instance/conversation; no application-wide cross-runtime budget in this implementation. |
| Bounds | Task input and retained stdout each limited to 32 KiB; 15-minute child deadline; six display slots; settled display entries normally expire after five seconds. These are source constants, not proposed cross-agent defaults. |
| Results | A bounded final text result or failure is returned through `pi.sendMessage` with `deliverAs: "followUp"` and `triggerTurn: true`. Native follow-up scheduling lets the parent continue after active work. |
| Cancellation | Disabling or shutting down delegation invalidates callbacks before stopping children. Windows uses process-tree termination; other platforms signal the child and rely on Pi cleanup. Actual cleanup has not been exercised in this investigation. |
| Persistence | The task registry is in memory and children are unsaved. The result may enter the parent's native custom-message history, but there is no independent durable child transcript/resume handle managed by `e`. |
| UI | Normalized status carries slot, label, and running/done/failed. The frontend task shape does not carry the real task ID, runtime, child session, approval ownership, or delivery state. |

### Important gaps for reuse

- The launch function always starts Pi. A new `agent` option requires a different lifecycle owner, not just another model lookup.
- The one-shot child's captured stdout is not a structured event/approval stream. Child approvals, questions, tool progress, and per-child native cancellation cannot be generalized through this interface.
- `spawn_agent` checks an aborted signal at admission but the inspected module does not install a later signal listener that guarantees cancelling the parent run cancels all already-started children. Do not equate ordinary parent interruption with `/subagent off` or session shutdown.
- There is no exposed per-task cancel/status/send/resume interface in these two tools. Display slots are recycled and must not become persistent task identities.
- Switching/replacing the owning Pi extension currently invalidates callbacks and stops its children. This is safe retirement, not migration of children to a new parent agent.
- Old unsaved children cannot later be reconstructed as complete native sessions. The history-export design must mark that limitation; new application-owned children need their own recorded task/result/provenance data.

### DSH: shared management not established

The inspected bridge and DSH adapter do not implement a matching frontend delegation manager. `crates/e-dsh/src/protocol/host_event/content.rs` classifies `subagent/descriptor` as audit-only, not a normalized task lifecycle.

This establishes a frontend integration gap, **not that DSH itself has no subagent capability**. Native DSH spawn/control APIs, event correlation, and completion delivery remain qualification items. A cross-agent child using DSH can eventually be an application-launched ordinary DSH session even if DSH's native subagent interface differs; exposing the application delegation tool to a DSH parent is a separate integration gate.

## 5. What `m3code` implements

Paths in this section are relative to the reference checkout.

### Two ownership classes

`packages/contracts/src/orchestrationV2.ts::OrchestrationV2Subagent` records:

- `origin: provider_native | app_owned`;
- parent thread/run/node and child thread/native task identity;
- driver, provider instance, requested model selection, and optional executed model;
- pending/running/waiting/completed/failed/cancelled/interrupted/idle states;
- result, timestamps, completion-wake behavior, and delivery state.

Its delivery ledger distinguishes `pending`, `claimed`, `acknowledged`, `delivered`, and `disposed`. A task finishing and its parent having consumed the result are separate facts.

### Cross-agent creation is ordinary child-thread orchestration

`apps/server/src/mcp/toolkits/orchestrator/tools.ts` exposes `orchestrator_capabilities`, `delegate_task`, `task_status`, and `task_cancel`. `packages/contracts/src/orchestratorMcp.ts` allows a target provider instance or driver, model/options, and optional remote target. The local service resolves an available registered adapter rather than delegating runtime choice to a native model name.

`OrchestratorMcpService.ts::delegateTask`:

1. Validates the caller's active owning parent run and project/provider access.
2. Resolves the target runtime/model and permission modes.
3. Uses a stable command ID/receipt for retries of the same accepted delegation.
4. Dispatches `delegated_task.request` and obtains an `app_owned` child task/thread.
5. Optionally prepares an isolated Git worktree.
6. Returns asynchronously or waits for a bounded period.

The task starts with its supplied brief, **not inherited parent history**. Shared checkout is the default; optional worktrees start from a parent commit and exclude uncommitted edits. Different-runtime model options are validated rather than blindly inheriting the parent's effort settings.

The optional `wait` mode is capped at 45 seconds, and timing out does not cancel the child. Completion wake behavior differs between an asynchronous task and a task whose result is still being returned through a blocking tool invocation. This is more than subprocess stdout collection.

### Permissions, questions, and cancellation are part of the task model

- `mcp/delegatedTaskModes.ts` prevents a child from receiving a broader application permission mode than its parent. Unsupported inherited modes narrow; explicitly requested unsupported modes fail. This policy ordering is not proof that every backend has equivalent OS isolation.
- `DelegatedTaskQuestionReactor.ts` routes an application-owned child's question back to its parent with stable IDs and clears obsolete queued notifications. Its question mechanism is not a blanket authorization for a parent model to approve security-sensitive actions.
- `task_cancel` locates the task's actual child, checks authority, disposes completion delivery, and uses the orchestrator's child-stop path. The documented tool scope includes running/queued work and descendants, not merely killing one launcher PID.
- `task_status` has consumption effects: the tool description says reading a final result marks it delivered. Do not copy its name while assuming a purely read-only status query.

Remote tasks, rich thread UI, nested workflows, and PR watches are reference features, not requirements for the first `e` implementation.

## 6. Native Codex and Antigravity compatibility

### Codex

Official [Codex subagent documentation](https://developers.openai.com/codex/subagents/) describes native spawning, follow-ups, waiting, stopping/closing, model/effort selection, and inherited sandbox/permission policy. It warns about concurrent edits. Custom role/configuration and skill behavior remain Codex-native. The page does not document a native launcher for Pi or Antigravity; cross-harness execution must not be inferred from choosing a model.

The reference `Adapters/CodexAdapterV2.ts` recognizes both collaboration tool-call events and subagent-activity events. It records receiver/child thread IDs, projects children into app threads, maps native states, and routes child-origin requests to the appropriate owner. Its source also handles late child activity and process-retirement concerns.

Implication: a Codex adapter can provide richer native-child observation than the current Pi status strip, but this is version-specific integration work. Native model-facing `spawn_agent` is not automatically an app-server RPC for launching another harness. Avoid naming an application tool identically to it.

### Antigravity

Official [custom subagents](https://antigravity.google/docs/subagents/) and [CLI `/agents`](https://antigravity.google/docs/cli/commands/agents/) pages describe native roles, asynchronous execution, tool permissions, approvals, monitoring, and cancellation. The CLI documents cancelling a selected child and its descendants. The general subagent page describes workspace choices, but not every such feature is established for ACP clients by those pages.

The inspected reference ACP adapter is more limited:

- `extractAntigravitySubagentUpdate` projects native invocations as batch/task observations, with `childSessionId: null`.
- It opts into `supportsSubagents`, while generic ACP defaults for child thread IDs, native lifecycle, wait, close, and fork remain false unless overridden.
- `NativeChildWorkQuery.ts` and `provider/acp/AntigravityChildWork.ts` supplement observations using **read-only native SQLite/trajectory protobuf and log parsing**. That reader has explicit byte/row/child bounds and version-sensitive field numbers.
- The user documentation explicitly calls the child-work view read-only; an idle batch is not proof of every child's success.
- Native background work can outlive a prompt. Cancel-and-restart is not interchangeable with steering: the adapter comments identify child termination as a consequence.

Implication: native Antigravity child observation should initially be capability-limited. Its internal database reader is useful evidence of what is missing from the protocol, not a stable public control API to port wholesale. An **application-owned Antigravity child** can instead run as an ordinary isolated ACP session with its own lifecycle; this does not require pretending to control each child inside an existing native batch.

### Capability summary

| Surface | Current `e` | Reference/upstream evidence | Cross-agent implication |
| --- | --- | --- | --- |
| Pi delegation | Working-tree implementation: unsaved Pi children, model/effort selection, final follow-up | `m3code` also distinguishes durable app children from ephemeral Pi extension children | Preserve existing use, move cross-agent lifecycle to the application |
| Codex native children | No adapter yet | Native child IDs/events, approval ownership and lifecycle projection in reference | Implement native observation separately from application task launch |
| Antigravity native children | No adapter yet | Rich native CLI; limited ACP batch observation and read-only enrichment in reference | Do not promise CLI-equivalent child control via ACP |
| DSH native children | No normalized delegation manager found in inspected paths | Descriptor currently audit-only | Qualify native surface; do not label all DSH native delegation unsupported |
| Application-owned cross-agent tasks | Not implemented | `delegate_task` with target driver/instance and durable child threads | Recommended foundation for Pi/Codex/Antigravity/DSH combinations |

## 7. Recommended direction for discussion

### Application task coordinator

Add task ownership to the proposed session layer, reusing the agent registry and worker factory. It should own:

```text
TaskId
origin: application | native
parent ConversationId + owning run/binding/epoch
child runtime instance + binding/native reference when available
requested route / reported executed route
workspace and effective permission policy
task state + pending approval/question references
result artifact + delivery state
```

Display task labels and actual agent/model independently. Keep native task identity optional rather than manufacturing it. Application-owned task events may be complete while native observations are partial; the UI should preserve that distinction.

### Model-facing entry point

Use a namespaced tool such as `e_delegate` for application-owned work (provisional name), with a target agent/instance, optional model/effort, self-contained task, and explicitly granted context/artifact references. Add bounded discovery and task inspection/cancellation as supported operations.

- Pi can expose a companion tool that forwards to the host coordinator. Preserve the existing Pi `spawn_agent` behavior or provide an explicit compatibility wrapper during migration.
- Codex may use qualified dynamic tool callbacks or the runtime's own MCP client.
- Antigravity may use its native MCP integration; DSH needs a qualified host tool/bridge hook.
- If MCP is selected, the application supplies a small orchestration **server**, not a replacement MCP client or credential manager. Each runtime retains native client/approval ownership.
- The host must authenticate/correlate callers and scope operations to the parent/task tree. A tool name, prompt instruction, or task ID alone is not sufficient authority.
- Native `spawn_agent`/`invoke_subagent` remain native. Prompt guidance should distinguish native same-harness work from explicitly requested cross-agent tasks and prevent accidental duplicate delegation.

The earlier history-reading design still needs no MCP server; optional delegation-tool transport is a different concern.

### Parent and child policy

Recommended initial behavior, not yet approved:

- The parent keeps its selected agent/model while children run. No main/side pane is created automatically.
- Use asynchronous tasks first; only add blocking waits if a demonstrated need justifies their admission/deadlock complexity.
- Start with no recursive **application-owned** delegation and finite per-conversation/global concurrency budgets. Native nesting is a separate capability: do not claim it is disabled unless the runtime can enforce it. Scope inherited host tools so native descendants cannot bypass application budgets.
- Supply a self-contained task and only the required history snapshot/attachment references. A child should not automatically inherit unrestricted access to the entire root history index. Preserve file-backed paste paths and keep their files alive while any child references them.
- Keep child permissions no broader than the effective parent policy, with backend-specific enforceability checks. Never copy a live approval grant from parent to child. Surface child approvals with runtime/task identity; unanswered requests remain waiting, not successful or silently approved.
- Persist task identity, outcome, provenance, and a result-delivery ledger. Use a bounded result summary plus a readable result artifact for larger outputs. Child results are reference data, not new higher-priority instructions.
- A completed native turn is not necessarily completed child work. Check detached commands, native descendants, queued follow-ups, and pending requests before settling the application task.
- Do not automatically restart an uncertain child task after a crash: file mutations may already have happened. Resume/reconcile where qualified, otherwise mark recovery required.

### Interaction with `/agent`, `/subagent`, and cancellation

For the first version, continue to block `/agent` commit while owned children or their result-delivery work are unsettled. Let users wait or explicitly cancel; do not silently stop children just because they picked a different agent. Later continuation across parent-agent switches would require a conversation-owned inbox plus explicit new-owner adoption, not delivery to a stale Pi extension.

Preserve `/subagent` as a user-facing control, but define its scope. Turning off application delegation can withdraw host tools and cancel application-owned children. It must not claim to disable native Codex/Antigravity tools or stop all native descendants unless qualified controls actually do so. Show unsupported native control explicitly.

Add per-task cancellation as a proposed UI/tool action. Do not silently repurpose the existing Escape/queue-cancel semantics into a global task kill. Native cancellation acknowledgment, effective process cleanup, and result suppression are separate steps.

### Workspace safety

Current Pi children share the parent's cwd; the task text merely warns against conflicting edits. A cross-agent implementation has the same race risk, potentially multiplied across tools with different editing behavior.

Begin with explicit shared-workspace semantics and coordinated file ownership; offer read-only work only when it is actually enforced. Worktree isolation can follow as a deliberate feature, but a fresh worktree does not contain uncommitted parent edits and does not itself sandbox secrets or outside-workspace filesystem access. Artifact paths must remain readable in the chosen child workspace without widening access to the entire native profile.

## 8. Next qualification steps

These are investigation/acceptance scenarios, not started implementation tasks or permission to add tests:

1. Record the current Pi baseline: model/alias routing, no-history child launch, follow-up timing, parent interrupt versus `/subagent off`, and shutdown cleanup.
2. Qualify Codex child IDs/events/approvals/stop behavior against a pinned app-server schema; separately qualify exposing a host-owned delegation tool.
3. Qualify Antigravity ACP native-child observations, prompt settlement with live children, cancel/steer differences, and MCP-host tool calls. Treat unsupported native child controls as unsupported instead of scraping its TUI.
4. Qualify DSH parent tool registration, normal child-session lifecycle, and any native child event/control contract.
5. Prototype one cross-runtime round trip first: Pi parent -> Codex child -> durable result -> Pi follow-up. Validate failure before launch, ambiguous admission, approval waiting, cancellation, and late completion.
6. Then qualify the reverse direction and Antigravity; validate runtime selection and route options for each supported parent/child pair rather than assuming symmetry.
7. Exercise history/attachment access scopes, switching barriers, two-pane isolation, global limits, and competing workspace writes before declaring general compatibility.

The major unresolved product choice is whether children should eventually survive a parent `/agent` switch. The recommended first release does not allow that switch until child work and delivery settle. Cross-agent children themselves can still run concurrently while the parent continues its work.

## 9. Source navigation

### `e`

- [Current runtime contract](../specs/runtime-and-adapters.md#background-delegation)
- [Current interaction contract](../specs/interaction-and-sessions.md#background-delegation)
- [Pi delegation implementation](../../crates/e-pi/src/subagents.mjs): `launch`, `createDelegation`, tool definitions and bounds.
- [Pi companion](../../crates/e-pi/src/auth_companion.mjs): registration, enabled default, shutdown.
- [Pi status normalization](../../crates/e-pi/src/adapter/status.rs): session identity validation and display bounds.
- [Frontend task values](../../crates/e-tui/src/agent/mod.rs): `Delegation`, `DelegatedTask`, `DelegatedStatus`.
- [DSH event classification](../../crates/e-dsh/src/protocol/host_event/content.rs): `subagent/descriptor` audit-only handling.

### `m3code`

Root: `G:/MyProjects/Chore/m3code`; paths and symbol anchors refer to the inspected working tree.

| Source | Evidence |
| --- | --- |
| `packages/contracts/src/orchestrationV2.ts` | `OrchestrationV2Subagent`, native/application origin, completion delivery states |
| `packages/contracts/src/orchestratorMcp.ts` | `OrchestratorMcpTarget`, `OrchestratorMcpDelegateTaskInput`, wait/isolation/task result contracts |
| `apps/server/src/mcp/toolkits/orchestrator/tools.ts` | Capability, delegation, status, and cancellation tools |
| `apps/server/src/mcp/OrchestratorMcpService.ts` | `resolveTarget`, `delegateTask`, `cancelTask`, stable receipts and dispatch |
| `apps/server/src/mcp/delegatedTaskModes.ts` | Permission narrowing and explicit-mode rejection |
| `apps/server/src/orchestration-v2/DelegatedTaskQuestionReactor.ts` | Child question ownership and parent notifications |
| `apps/server/src/orchestration-v2/Adapters/CodexAdapterV2.ts` | `registerSubagentThreads`, `registerSubagentActivity`, `updateSubagentStates`, approval ownership |
| `apps/server/src/orchestration-v2/Adapters/AntigravityAdapterV2.ts` | `extractAntigravitySubagentUpdate`, background-settlement differences |
| `packages/provider-acp/src/server/adapter.ts` | Base ACP subagent capability limits |
| `apps/server/src/orchestration-v2/NativeChildWorkQuery.ts` | Read-only Antigravity child-work lookup |
| `apps/server/src/provider/acp/AntigravityChildWork.ts` | Bounded SQLite/protobuf/log interpretation, not a native control API |
| `docs/user/providers-pi.md` | Durable application tasks versus unsaved Pi-extension children |
| `docs/user/providers-antigravity.md` | Read-only child-work view and unavailable individual control |

### Official upstream documentation

- [Codex subagents](https://developers.openai.com/codex/subagents/)
- [Antigravity custom subagents](https://antigravity.google/docs/subagents/)
- [Antigravity CLI agent manager](https://antigravity.google/docs/cli/commands/agents/)

Upstream pages describe their current products and may evolve independently of the reference checkout and installed binaries.
