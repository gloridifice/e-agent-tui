# Implementation design

## 1. Baseline and goals
Baseline inspected at `a4e864f`; the worktree was clean before this package was created. Recheck it before execution. The requirements and acceptance scenarios are in [routed submissions](specs/routed-submissions.md).

Relevant existing owners:
- [Shared frontend](../../../../../crates/e-agent/src/shared_frontend.rs): picker intents currently become `Action::SelectRoute` immediately; `prompt` separately chooses `Prompt`, `QueueAfterTurn` or `Steer`; one pending client request owns draft acknowledgement. `install_route` and binding updates currently discard detached-only pending selection.
- [Frontend runtime state](../../../../../crates/e-tui/src/runtime/state/mod.rs), [app](../../../../../crates/e-tui/src/app.rs), [model picker](../../../../../crates/e-tui/src/model_picker.rs): pending route selection is currently tied to detached state; effort lookup and picker focus derive from that distinction.
- [Composer status](../../../../../crates/e-tui/src/ui/status.rs) and [queue accessories](../../../../../crates/e-tui/src/ui/accessories.rs): composer status uses detached selection or native state; queue rows contain only delivery marker and text.
- [Shared IPC](../../../../../crates/e-runtime/src/shared_session.rs): `Route` exists, but each input action carries only text. `PromptQueue` snapshots/updates expose text rather than stable routed entries.
- [Prompt queue](../../../../../crates/e-runtime/src/prompt_queue.rs): existing records provide bounded-queue building blocks and class ordering, but are not a complete shared routed-submission protocol.
- [Server actor](../../../../../crates/e-server/src/shared_session/actor.rs): server admission, after-turn dispatch, qualified Codex steering, control fences and native event reduction.
- [Route switching](../../../../../crates/e-server/src/shared_session/actor/routes.rs): candidate reservation, idle checks, readiness and binding commit. Its empty-queue guard assumes all pending text belongs to the current binding.
- [Live transcript](../../../../../crates/e-server/src/live_transcript.rs): durable admission/consumption/settlement and uncertainty barriers.
- Native owners: [Codex worker](../../../../../crates/e-server/src/backends/codex/worker.rs); [Pi adapter](../../../../../crates/e-server/src/backends/pi/adapter/) and [session worker](../../../../../crates/e-server/src/backends/pi/session_worker.rs); [Antigravity session](../../../../../crates/e-server/src/backends/antigravity/session.rs).

Related active change `doco:shared-session-server` owns the original shared-service cutover and outstanding native capability gaps. This package extends delivered shared input behavior; it does not complete that package or resolve its upstream Pi steering/DSH settlement blockers. Other active catalog/delegation changes are not execution targets.

## 2. Overall approach
Keep one conversation actor as the serialized authority. Introduce a provider-neutral routed submission contract in e-runtime and a bounded server-owned queue/state machine. The frontend owns selection and text editing; it submits an immutable message route instead of issuing a selection mutation followed by a text mutation.

Maintain existing dependency directions. e-tui must not acquire native protocol or filesystem responsibilities. e-agent translates frontend selection and server submission projections. e-server performs scheduling, workspace/history checks, native coordination and durable outcome recording. Native adapters emit correlated evidence rather than making UI or queue-policy decisions.

Do not implement a second scheduler inside adapters or the TUI. Reuse existing queue ordering and binding preparation where compatible, but replace binding-scoped assumptions that cannot represent pending cross-agent work.

## 3. APIs and data model
Planned API shapes (names may change without changing semantics):

```text
Submit { text, route: Route, delivery: Asap | AfterTurn }
Submission { id, route, delivery, text, phase }
phase: Queued | Waiting | Preparing | Dispatched | Failed | Uncertain
SubmissionUpdate / SubmissionSnapshot: bounded ordered submissions and actual progress
```

Keep the existing Act envelope's connection/controller generation/request ID and expected-current-binding fencing at admission. Distinguish that admission fence from the target route and from the actual binding/operation assigned on dispatch. Never carry an old source binding forward as the destination of queued work. Stable submission identity must survive progress updates and snapshot replacement within the actor incarnation.

A successful submit reply acknowledges queue acceptance. Native dispatch, consumption and completion are separate sequenced outcomes. Publish enough progress to avoid labeling waiting, preparing or uncertain work as consumed. Accepted text remains recoverable in the queue/failure projection and the frontend's existing private prompt history. Clear only an unchanged composer belonging to the accepted request.

Keep native durable delivery accounting in LiveTranscript/storage. Do not add a persistent queue or automatic recovery replay. Bound queued text and entry counts using the existing transport/admission capacities; use checked IDs and the existing backpressure machinery. Bump the relevant shared IPC handshake version and reject incompatible peers rather than interpreting an old text-only snapshot as a routed submission.

Frontend selection is local per conversation and remains sticky while that frontend owns the conversation state. Initialize it from the known pending/committed route until the user explicitly chooses; later server updates change live state without overwriting that explicit choice. Selection does not enter server shared-route persistence before an actual delivered route change. Do not expand the private draft checkpoint format for this change. Returning to a conversation may initialize from its authoritative route rather than promising persisted unsent choices.

Model/effort controls use the existing native configuration primitives or next-prompt configuration fields, with correlated confirmation before dependent input. Treat exact route verification separately from choosing an execution strategy. Static capabilities alone do not prove a current turn can consume steering: preserve the dynamic qualification currently supplied by Codex and Pi's owned idle fence.

## 4. Algorithms and rules

### Admission and scheduling
1. Validate the submitting controller, request identity, expected current binding, text bounds and route shape. Preserve source-owned shell/decision/workspace restrictions where they apply to execution; distinguish inability to execute immediately from inability to accept bounded queued intent.
2. Capture and enqueue the complete submission. Send queue acceptance and publish its identity/route/progress. Subsequent edits to frontend selections or default efforts do not rewrite it.
3. Select the next eligible queued submission in ASAP-first/FIFO order, excluding already preparing/dispatched work. Keep uncertain/failed dependency barriers explicit. Do not spin while waiting: native events, readiness, cancellation and existing deadlines wake the scheduler.
4. Determine the strategy from the captured route, delivery policy and qualified native state. Preserve the distinction between steering, waiting for settlement and controlled cross-agent interruption. Do not convert missing consumption evidence into a successful native steer.
5. For cross-agent ASAP, issue at most one owned interrupt when required and wait for its authoritative settlement. For AfterTurn, wait without interruption. Compaction remains a protected waiting period. Unresolved collaboration, decisions or result receipts retain their existing ownership and fences.
6. Once eligible, reserve candidate preparation against the source identity/history watermark; confirm target workspace/model/effort and readiness; recheck source authority before commit. A queue entry currently being executed is not itself an unsettled native source operation: replace the old blanket empty-queue check with scheduler-owned checks, not removal of native safety checks.
7. Commit the target and dispatch the captured body once through the normal durable input path. Tie every completion to submission, binding and operation. A retired worker cannot complete another entry. Actual commit, not selection or queueing, generates the existing transcript switch notice.
8. Complete or retain failed work according to observed native evidence. A committed route is not rolled back by pretending a rejected prompt never changed it. Never fall back to sending the message to the old route or replay after uncertainty.

### Cancellation and ownership
Retain ASAP-first cancellation and newest-AfterTurn cancellation for server-owned queued entries, with exact submission targeting under the serialized actor. Cancellation of a preparing candidate invalidates its ownership and cleans it up; it cannot undo an interrupt already delivered to the source. Consumed native input follows existing adapter cancellation limitations. A disconnect does not replay work or transfer a native request's identity. Controller takeover permits future fenced actions without duplicating already accepted work or answering obsolete approvals.

### Queue hint projection
Use the same ordered projection for dispatch and display; do not derive labels from the composer's selected agent. Starting with the committed active backend, walk the visible scheduled sequence (including a fixed preparing transition) and label an entry when its target backend differs from the predecessor's projected backend. Advance the projected backend to each entry's captured destination. Recompute after any sequence/binding/phase change. Waiting or failed entries keep their actual phase visible; downstream hints describe the retained plan, not successful execution.

Carry target route metadata in snapshots/updates to both controllers and observers. Format the optional `↱ name` in e-tui, using canonical backend labels already available through provider-neutral data. Measure terminal display cells, reserve prefix width and clip message text. Do not concatenate the hint into the prompt or durable user message.

## 5. Fixed decisions and discretion
Fixed: requirements in the target spec; local next-message selection; immutable routed submissions; server-owned scheduling; ASAP-first/FIFO ordering; controlled cross-agent ASAP interruption versus natural AfterTurn settlement; native evidence and uncertain-delivery barriers; actual-execution-order hints; existing queue restart limitations; no new DSH capabilities; no root README edits.

Local discretion: type/helper names, whether the server queue wraps existing queue utilities or uses a dedicated bounded representation, reducer decomposition, and test fixture placement at the strongest existing ownership boundary. Do not create test-only production APIs.

Blocked: none

If current native interfaces cannot deliver a required strategy without changing these semantics, stop affected tasks, record the concrete mismatch in work/, and ask for approval rather than weakening acceptance. Unsupported native steering is not itself a reason to invent consumption evidence.

## 6. Verification and documentation impact
Read the repository testing guide and test-audit authoring gate before modifying tests. Extend existing service/native fixture coverage for observable ordering, single dispatch, stale events and reconnect; use TUI renderer/controller checks for selection ownership and transition hints. Prefer one primary owner per invariant rather than reproducing the same mock scenario in every layer. See task acceptance links for the required scenarios.

Run scoped Rust tests for affected owners, a build/check of both interactive executables, workspace formatting and Clippy for this cross-cutting change, and `git diff --check`. Do not default to an unfiltered workspace test run. If physical TUI validation is performed, follow the tui-test skill and report the exact environment; automated tests do not establish terminal-family compatibility.

Synchronize delivered current documents listed in the target spec; do not copy implementation details or unimplemented plans into them. No bridge generation is expected unless the approved scope actually touches the bridge. Do not commit, archive, modify unrelated change statuses, or edit README files without separate permission.

Tooling observation: `doco context shared-session-server` currently fails while inspecting the repository because it refuses the hard-linked release executable under the target directory. Read the relevant package/current files directly if it recurs, report the limitation, and do not remove or rewrite build artifacts just to bypass this guard.
