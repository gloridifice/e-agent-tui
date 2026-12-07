<!-- doco:lifecycle v=1 created-at=- completed-at=2026-12-07T08:53:18Z archived-at=2026-12-07T08:53:19Z -->
# e-agent-antigravity

## Purpose

Add a library-only Antigravity compatibility layer using official agy acp, with honest capability handling for native background work and children.

## Scope and acceptance

- Add crates/e-antigravity depending on e-runtime only among workspace libraries; no executable or frontend dependency. Integration depends on doco:e-agent-runtime.
- Implement bounded stdio ACP negotiation, new/resumed sessions where supported, prompt/update/cancel, model/mode metadata and permission/question handling.
- Preserve native sign-in/tool ownership. Advertise only client filesystem/terminal operations actually implemented and constrained. Do not spoof another client identity.
- Distinguish prompt response from background settlement. Native CLI child controls do not imply ACP child controls; unsupported features are explicit. No private SQLite/protobuf scraping as the primary control contract.
- Provide qualified history access and host-tool integration for the application session/delegation layers; do not assert full capability parity before verification.
- No new/modified tests, root README edits, credential changes, deployment, completion or archive.

## Result

Delivered the library-only ACP v1 adapter with bounded stdio, session startup, model discovery, streaming, cancellation and native permission handling. Local protocol fixtures and Windows ConPTY exercised first send from a detached pane, approval, cancellation and loaded-session workspace checks. Live `agy` 1.5.22 turns later verified fresh-session routing, exact model selection and parent MCP registration. Live continuation, permission and background settlement were not exercised. The app uses fresh ACP sessions for attachment; qualified native history export, dynamic host callbacks and native-child controls remain unavailable.
