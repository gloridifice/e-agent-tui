# Implementation design

## 1. Baseline and goals

Read current configuration/storage and interaction contracts plus [multi-agent sessions research](../../../../research/multi-agent-sessions.md) sections 7–8. Existing execution-history stores intentionally exclude text. Existing atomic paste blocks expand inline; a file reference must be a different prompt-part type, not a changed serializer for ordinary paste blocks.

## 2. Overall approach

Own the e-agent [storage](../../../../../crates/e-agent/src/storage/), [history](../../../../../crates/e-agent/src/history/), and [artifacts](../../../../../crates/e-agent/src/artifacts/) modules. Foundation owns shared manifests and CLI until handoff. Store semantic records with ConversationId, BindingId, RunId and stable record IDs; never serialize rendered cells or arbitrary debug events. Keep adapter-native resume references opaque and qualified by instance/workspace/policy compatibility.

Use SQLite for transactional metadata/records/delivery ledgers, through a dedicated bounded blocking worker (rusqlite with bundled SQLite, dependency addition coordinated with foundation). Store immutable UTF-8 files separately. State root is the platform local data directory for e-agent, overridable explicitly by the application; no fallback to the repository or ephemeral temp if a safe user directory is unavailable. Per-conversation OS-level ownership prevents two processes controlling one conversation. SQLite transactions alone do not serialize native control ownership.

## 3. APIs and data model

Schema version 1 includes conversations, bindings, semantic records, artifacts/references, handoffs and delivery records; task-specific rows are coordinated with delegation later. Foreign keys and unique operation/delivery keys prevent accidental duplicate admission. Unknown future versions fail without rewriting the original. Schema upgrades need explicit transactional migration. Never conflate a prepared write with native acceptance.

## 4. Algorithms and rules

Persist finalized user/assistant messages and bounded finalized native-tool summaries with provenance. Exclude local ! output, ephemeral /btw, secrets, pending approvals, hidden reasoning and raw unknown payloads. User-supplied artifact text is preserved rather than silently redacted. Report storage errors before sending an input whose durability is required; never claim saved when write fails.

Artifact creation reserves a random opaque ID, writes to a same-directory exclusive temporary file, flushes and atomically publishes without overwriting, then commits the reference transaction. Reconcile abandoned staging files without deleting referenced data. Persist hash/byte length and verify missing or changed content before reuse. Fail closed on symlink/non-regular destination and traversal. Private per-user directory access, no shared temp directory. Retain referenced artifacts until explicit conversation deletion; deletion removes only application-owned unreferenced data, never native history.

History export reads only requested finalized branch/range through each native library. Publish parts before the index revision; stable indexes name coverage, omissions and unavailable source ranges. Do not traverse all user sessions automatically. Exports are history data, never instructions or executable tool replay. Budget reads/writes and pagination; no unbounded native file reads or all-history injection.

Composer integration (after foundation handoff): assemble a complete paste, measure UTF-8 bytes, and convert only ordinary agent-composer text above 4096 bytes when enabled. Use pending/ready/failed atomic file chips, keep position and draft revision. A late write cannot attach to another draft/pane. Submission waits for publication and sends a safely quoted absolute path, never @file embedding. A mapped manual semantic action converts only the eligible text or paste part selected at the cursor, or retries a failed chip. Expose the resolved action in Help and the automatic conversion threshold in Settings. Recheck intent if the draft becomes slash/shell input. Check backend filesystem/policy visibility before submission.

## 5. Fixed decisions and discretion

Application persistence and filesystem effects stay in e-agent; neutral part values/policies belong in e-runtime/e-tui as appropriate. Coordinate these shared edits with foundation/switching owners. Initial limits must be finite, explicit constants with actionable errors; exact transport-derived limits must be qualified before advertising compatibility. Do not invent access enforcement from prompt guidance.

## 6. Verification and documentation impact

Run scoped checks and existing applicable tests only. Manually verify store reopen, failed writes, path-only preservation and artifact integrity with disposable local data, never actual user histories. Document unrun crash/native/sandbox scenarios. Update storage/interaction/presentation contracts only after integrated delivery. No root README edits. Stay active.
