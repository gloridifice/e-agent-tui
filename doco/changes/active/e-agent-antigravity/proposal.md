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

Pending — implementation authorized; ACP runtime capability gates remain to be measured.
