<!-- doco:lifecycle v=1 created-at=- completed-at=2026-12-03T04:01:54Z archived-at=2026-12-07T08:44:48Z -->
# e-agent-codex

## Purpose

Add a headless, library-only Codex compatibility layer using official codex app-server, usable by eagent for focused conversations and application-owned child tasks.

## Scope and acceptance

- Add crates/e-codex; depend on e-runtime, not e-tui, e-agent or another adapter. No binary entry. Integrate after doco:e-agent-runtime establishes the shared API.
- Implement bounded stdio framing, initialization, thread creation/resume/read, model discovery, prompt/turn lifecycle, streaming projection, approvals/questions, cancellation and process cleanup against a recorded native schema/version.
- Keep native credentials/sandbox/tool authority in Codex. An interrupt RPC response is not run settlement. Ambiguous prompt admission fails without automatic replay.
- Export qualified finalized native history with provenance; expose supported host-tool callbacks and native-child observations separately. Never equate a Codex model with another agent runtime.
- Register actual capabilities in eagent only after integration. Unsupported or unqualified features must be identified, not silently implemented as successful no-ops.
- No new/changed tests, root README edits, installation, credential changes, publishing, completion or archival.

## Result

Delivered the library-only Codex app-server adapter and eagent integration: bounded stdio, thread lifecycle and workspace checks, model discovery, streaming, approvals, correlated interruption, and bounded finalized text history with provenance. The native protocol fixture and Windows ConPTY checks passed. An isolated Codex CLI 0.172.0 probe confirmed startup, thread creation, and model discovery without a turn. The shared application MCP bridge was added in doco:e-agent-multi-delegation. Real model turns and saved-thread resume were not exercised; native child control and dynamic host-tool callbacks remain unsupported.
