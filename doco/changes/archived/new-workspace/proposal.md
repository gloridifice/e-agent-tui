<!-- doco:lifecycle v=1 created-at=- completed-at=2026-12-07T08:52:44Z archived-at=2026-12-07T08:52:45Z -->
# Add a scratch workspace launch

## Purpose

Opening e from a project makes that project the working directory, even for unrelated work. Opening and closing a blank pane also leaves a conversation entry behind.

## Scope and acceptance

- `e [--state-dir <path>] new` opens a detached conversation in a new, timestamped subdirectory of the private application state root's workspace area, rather than in the caller's project. It uses the usual agent selection and rejects a conflicting `--cwd`. The interactive <code>/new</code> command continues to reuse the current directory.
- Opening, editing, running local shell commands, or selecting a model without sending creates no conversation history. Draft-only panes have no resume entry or exit hint. Existing saved conversations retain draft checkpointing. Authoritative native rejection without conversation content does not leave an empty history entry; an uncertain native dispatch remains inspectable and is never replayed.
- Resume uses the saved directory. On clean exit, a scratch directory may be removed only if empty and unreferenced. Files and previously saved conversations are not cleaned up.
- The working directory does not impose a sandbox. No automatic scavenging of workspaces left by crashes is introduced.

## Current contracts affected

Session lifecycle, application transcript storage, and local application composition.

## Result

Delivered `e new` for fresh scratch workspaces and deferred persistence for blank and draft-only conversations. Windows ConPTY with a disposable Pi fixture verified scratch cleanup, file retention, accepted input, draft restore and recovery after uncertain delivery. The application build, CLI checks and Clippy passed. Live providers were not exercised.
