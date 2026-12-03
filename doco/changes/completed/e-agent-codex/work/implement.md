# Implementation design

## 1. Baseline and goals

No Codex crate exists at baseline 51f0445. Read research multi-agent-sessions sections 5-8 and cross-agent-subagents section 6, current runtime/interaction contracts, and the reference m3code Codex adapter where useful. Reference code is evidence, not an API authority for the installed CLI. Check codex availability/version; generating its schema is read-only qualification, model work is not implicitly authorized by this coding task.

## 2. Overall approach

Own crates/e-codex only plus this change's work documents. Proposed modules: protocol DTOs, transport/process owner, adapter/lifecycle, history and capabilities. Reuse e-runtime API once foundation publishes it. Independent native protocol code can be authored first, with final conversion/integration dependent on doco:e-agent-runtime. Coordinate root manifest/lock edits with foundation.

## 3. APIs and data model

Native JSON-RPC uses newline framing and the installed app-server envelope (do not blindly add jsonrpc fields). Correlate host request IDs and server request IDs separately. Native thread/turn/item IDs remain scoped to a binding. Implement initialize/initialized, thread start/resume/read, model list, turn start/interrupt and supported notifications. Convert to e-runtime semantic commands/events; never pass raw JSON to frontend reducers.

Host-tool calls become authenticated, binding/run-scoped host requests; the application executes them and supplies typed responses. No direct dependency on e-agent delegation implementation. Native spawn events and thread IDs are observations, not application tasks. Preserve original native approval request identity and supported decision scope; unknown requests fail conservatively.

## 4. Algorithms and rules

Use one owned process per active native runtime initially, bounded channels and finite request deadlines. Validate record size before parse and reject malformed/unterminated records. Separate stderr diagnostics from protocol stdout and redact sensitive fields. Shutdown must bypass queued commands, await bounded cleanup, and clean descendants on supported platforms.

Fence opening/resume/catalog readiness before accepting prompts. Represent admission, active work, interrupt request/ack and authoritative terminal settlement separately. Preserve completed tool side effects after interrupted turns. Reject unsupported steering/model mutation combinations instead of changing queue semantics. On disconnect, pending uncertain side effects become recovery-required; never replay.

Read finalized history only through qualified native APIs, with bounded paging, branch/head and coverage metadata; exclude private reasoning/control fields from exports. Advertise host dynamic tools only after qualifying registration and callback correlation. Expose native-child IDs/status/control independently; no broad supports-subagents promise.

## 5. Fixed decisions and discretion

Fixed: official app-server, Rust library, e-runtime boundary, native auth, no pooling, no hidden fallback model or shell CLI prompt runner. DTO module organization is discretionary. Protocol fields/minimum version must be recorded from actual schema or explicit source evidence; absent binaries block runtime qualification, not independent coding. Do not fabricate successful smoke results.

## Delivery limits

- Display history remains separate from headless export. Export uses a metadata-only thread read and bounded finalized turn pages; it does not depend on the installed server's unsupported per-item paging method.
- Only clients with a complete approval review surface can opt into approvals. Scoped permissions and complete item-correlated patch details are eligible; omitted details, persistent approvals, extended command variants and secret questions are refused.
- Native turn completion closes the corresponding turn, not every downstream task. Dynamic tools, native-child control and application-owned result delivery remain disabled. Constrained child launch qualifies only the supplied sandbox, not application delegation or control of native children.

## 6. Verification and documentation impact

Build the library and integrate into eagent after foundation/API handoff. Run existing checks only; no test changes. Record schema/CLI version, what was source-inspected, and what was actually exercised. Model/paid calls need coordinator approval. Update current architecture/development/runtime docs only through the integration owner once usable. Unsupported/untested native paths remain explicit in handoff/tasks.
