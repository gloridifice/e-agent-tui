# Implementation design

## 1. Baseline and goals

Current SessionId is an in-process pane identity; AttachedSession native identity can trigger transcript replacement. Current FrontendKind and runner code assume a fixed backend. Read relevant current runtime/session/presentation/storage contracts and multi-agent-sessions research. Do not treat those existing identities as a durable multi-agent conversation.

## 2. Overall approach

Own e-agent session/switch/handoff orchestration after foundation handoff. e-tui owns picker/actions and projection; e-runtime owns neutral identities/capabilities. e-agent owns persistent binding records and effects through history storage. No second queue scheduler: query existing frontend/adapter barriers.

## 3. APIs and data model

ConversationId is stable across switches and app resumes. Frontend SessionId selects a pane only. BindingId identifies agent instance plus native continuation fingerprint (profile/account configuration identity without secrets, cwd, policy and branch). BackendEpoch changes with attachment/reconnection; RunId and operation IDs fence callbacks. SwitchId/HandoffId correlate reservations and delivery. Reuse only a binding with verified compatible continuation.

Target event vocabulary must include backend binding transition distinct from whole-conversation replacement. Transcript records are namespaced by binding/run/native item ID. Model/effort marks and macros use qualified identities; ambiguous legacy selections remain inactive with a diagnostic until explicitly mapped. No string-only model collision across runtimes.

## 4. Algorithms and rules

State machine: Stable -> Reserved(source epoch, fixed history watermark) -> Preparing(target readiness/policy/artifact access) -> ContextPrepared -> Committed(target binding/epoch) -> Stable. Before commit, cancel/failure retires candidate resources and retains source. If a backend requires releasing source first, preserve native resume and expose recovery rather than promise transactional process rollback.

Validate barriers both at reservation and commit, including native/app child work and pending result delivery. Freeze finalized history, prepare immutable scoped index/export, select bounded context. First target visit gets relevant complete items; returning compatible binding gets only uncovered items. Mark omitted coverage. Detect externally changed/deleted native sessions and require explicit fresh binding when reconciliation cannot prove compatibility.

Prefer supported instruction/handoff channel; otherwise attach a delimited historical block to the next normal prompt. Selection alone must not start model work. Preserve slash-command positioning and original user text. Record instruction version/index revision and pending/injected/inline/uncertain delivery separately from prompt admission. A crash between native acceptance and local acknowledgment is not exactly-once; reconcile or require recovery, never blind replay.

Commit storage transition before visible success, then retire source worker and reject late events. Retain draft/file references, scrolling and other-agent transcript segments. Compute agent recency from committed activation records; save a centered notice with the new binding marker only when its agent differs from the last committed agent. Read notice text on the local transcript path only, separate from captured/exported record bodies. Refresh target catalogs/capabilities. A new-session draft chooses a pending backend without importing previous conversation. In two panes switch only the focused conversation; sibling work continues.

## 5. Fixed decisions and discretion

No switch while children/result delivery remain unsettled, no automatic handoff run, no credential/approval transfer, no widened policy. Shared workspace edits remain even if transition preparation fails. Native feature parity is capability-driven. Exact UI layout follows current presentation surfaces, not backend-specific rendering branches. The only public resume identity is ConversationId. Open and hydrate the local session before native attachment, including when the selected executable is missing. Query the SQLite metadata index for resume listings; fetch transcript pages only for the opened conversation. Resolve a verified compatible native binding internally on the first admitted send, not during startup, resume, editing, catalog display or backend selection. Reject obsolete native selectors and never fall back to native discovery. Failure before submission keeps the local session/draft intact; uncertainty is not retried.

## 6. Verification and documentation impact

Validate Pi -> Codex -> Pi then Antigravity/DSH only when qualified. Exercise missing native session, failed candidate, stale callbacks, blocked queues/children and uncertain delivery. Run scoped existing checks; manual native/model work requires an approved verification run. Update runtime/session/storage/presentation contracts and Help only for delivered behavior. No test edits. Record all blocked/unrun scenarios, stay active.
