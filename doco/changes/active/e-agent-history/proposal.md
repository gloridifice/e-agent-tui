# e-agent-history

## Purpose

Provide durable application conversation data, native-history readable exports and path-only text attachments for the unified eagent application. Native stores remain authoritative for native continuation; execution-history logs remain metadata-only.

## Scope and acceptance

- Depend on `doco:e-agent-runtime` for shared identities/composition; storage lives inside e-agent, never adapters or e-tui. Pure storage work can run in parallel before frontend integration.
- Persist conversation/binding/run provenance, finalized semantic transcript data, context/result delivery states and artifact references in a versioned local store. Do not store credential/control data or hidden reasoning.
- Export conversation-scoped history indexes and immutable readable parts through owning adapters, with coverage/omission markers and native provenance. Every target agent receives supported reading guidance.
- Ordinary long pastes above configurable 4 KiB UTF-8 become immutable .txt artifacts. Support disabling auto conversion and manual conversion. Preserve draft order, preview/removal, and path-only submission. Do not create files from secret/auth/search/shell inputs.
- Files survive switching, native restart and app resume while referenced. Write/readability failures preserve the draft; no inline fallback. Do not assume local artifacts are visible to a remote DSH host.
- Do not add or edit tests, modify root README, complete or archive this change.

## Result

Pending — implementation authorized; persistence/interaction not yet delivered.
