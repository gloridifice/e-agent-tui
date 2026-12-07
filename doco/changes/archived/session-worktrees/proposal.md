<!-- doco:lifecycle v=1 created-at=- completed-at=2026-12-07T08:52:47Z archived-at=2026-12-07T08:52:49Z -->
# Session worktrees

## Purpose

A conversation needs a project identity independent of its current checkout, and a delegated task needs an explicit checkout without moving its parent.

## Scope and acceptance

- Persist a Git project's main worktree and common directory separately from the conversation's execution directory.
- List and select existing same-project worktrees through <code>/worktree</code>; keep the e ID, history and composer.
- Accept the same selector in delegation and retain the resolved task directory for inspection.

### Non-goals

Do not create, move, prune, or delete worktrees; do not move uncommitted files, guess a relocated repository, or expand native agent permissions.

### Acceptance

- Start in a linked tree, reopen after its removal, list the remaining trees, and explicitly select one without running from an implicit fallback.
- Select by exact directory name or absolute path; refuse missing, ambiguous, or foreign targets.
- Start the next native attachment in the selected location with application history; do not resume a native binding from a different workspace. Refuse to retire a binding before its work and deliveries settle.
- A task uses the existing tree selected at admission, without moving the parent. Missing targets fail before admission. Omission inherits the saved execution directory.

## Contract impact

Interaction and sessions, runtime and adapters, and application storage document worktree selection and recovery.

## Result

Delivered stored Git project identity, explicit worktree selection and delegation to a qualified checkout. Switching preserves the conversation and only changes where a later idle attachment runs. The Windows smoke checks verified same-repository selection, missing-worktree recovery, busy refusal and delegated workspace routing through the command and Codex MCP fixture. Scoped build, command and syntax checks passed. A live Pi parent did not exercise the delegation schema.
