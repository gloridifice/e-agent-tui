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

Pending — implementation authorized; no native qualification claimed.
