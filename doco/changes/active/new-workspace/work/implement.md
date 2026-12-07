# Implementation

## Baseline and goals

Baseline: `b72cf33` on a separate worktree. `main.rs` selects launch mode; `pi::entry` composes the shared frontend. The baseline eagerly creates a row and lease in `LocalConversation` before terminal setup. `LaunchPlan::reserve` needs the lease for native startup; `LiveTranscript` owns guarded writes before dispatch and on authoritative admission.

## Overall approach

Keep fresh pane identity and workspace metadata in memory before activation. Materialize a provisional row and lease on first eligible activation or seeded side launch. The workspace runner owns checkpoint decisions, pane retirement and exit hints.

## APIs and data model

The storage worker owns scratch directory allocation and cleanup. A saved flag distinguishes provisional rows without rewriting old records. Recoverability includes saved content, unsettled dispatch, and a durable task ledger. Existing leased operations retain their meaning.

## Algorithms and rules

Publish substantive transcript content in the same transaction as the record, or after confirmed side startup with copied content. Do not replay uncertain input. Skip close checkpoints and hints for empty panes. Discard unused provisional rows on clean retirement. Pre-activation local commands must work without a lease; operations on native data require one.

Use the validated state root and atomically allocate a unique scratch directory. After all panes have retired, check for saved references before attempting nonrecursive removal. Failed startup follows the same directory rule. Never remove files or descend into a scratch directory during cleanup.

## Fixed decisions and discretion

Do not rewrite previously saved conversations. Do not introduce crash scavenging. No unresolved design decision blocks implementation.

## Verification and documentation impact

Verify CLI flags, draft-only shutdown, scratch cwd and retention with a temporary state directory, plus format and compile/lint checks. Synchronize session and storage contracts and architecture.
