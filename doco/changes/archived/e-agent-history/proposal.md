<!-- doco:lifecycle v=1 created-at=- completed-at=2026-12-07T08:56:53Z archived-at=2026-12-07T08:56:54Z -->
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

Delivered application-owned conversation storage, delivery records, bounded readable transcript indexes and qualified context handoff. The verified Pi path-only file chips were later replaced for ordinary long pastes by editable paths to temporary files; legacy chips remain readable.

Verification: disposable storage probes covered locking, uncertain admissions, exact bytes and integrity checks. Windows ConPTY fixtures covered draft and transcript reopen, qualified Pi path-only delivery, refusal on an unqualified route, and application history handoffs. Published application indexes mark native coverage as unavailable.

The user accepted closure without integrated native branch exports, model-visible file access on unqualified routes or the original attachment workflow as a current feature. Live crash and power-loss recovery were not exercised.
