# Execution coordination

This file coordinates the six active changes. It does not supersede their acceptance criteria or grant completion/archive authority.

## Selected changes and dependency order

| Change | Ownership | Prerequisites | Execution wave |
| --- | --- | --- | --- |
| doco:e-agent-runtime | Headless e-runtime, sole eagent entry, Pi/DSH library conversion, shared composition and package tooling | Existing current contracts | 1: foundation worker |
| doco:e-agent-history | Application store, exports and immutable text artifacts; later composer integration | Runtime identity/API for integration | 1: independent storage; 2: integration |
| doco:e-agent-codex | Codex app-server library | Runtime API for integration | 1: protocol/library; 2: registration |
| doco:e-agent-antigravity | Antigravity ACP library | Runtime API for integration | 1: protocol/library; 2: registration |
| doco:e-agent-switching | Conversation/binding transitions, /agent, full/delta history delivery | Runtime + history + qualified target adapters | 2 |
| doco:e-agent-delegation | Application-owned task lifecycle, scoped host tools and result delivery | Runtime + history + qualified adapters; switch guard integration | 2, with final integration serialized |

No dependency cycle: task coordination does not depend on the switch engine; the switch engine consumes a task-settlement/barrier view. UI/store integration is serialized after private modules are ready.

## Initial execution settings and file ownership

The user requested Pi subprocesses using provider openai-codex, model gpt-6.2-sol, thinking high. The installed model catalog includes the exact route and native auth readiness reported ready without printing credentials.

Four one-shot JSON-mode children were launched with explicit model/thinking, no session persistence, no MCP or extensions, and only read/bash/edit/write tools. Launch prompts, stderr, event logs, PID files, exit statuses and handoffs are outside the worktree in the sibling e-agent-execution directory. These are local operational artifacts, not product files or acceptance evidence by themselves.

- Foundation alone owns root Cargo.toml/Cargo.lock, e-runtime, existing Pi/DSH/TUI source, main application composition, package tooling and current-doc synchronization during wave 1.
- History owns e-agent storage/history/artifacts subdirectories and its own work documents; it cannot edit shared entry files or manifests.
- Codex and Antigravity each own only their new crate and change work documents. They consume the foundation API after publication, not by inventing incompatible shared interfaces.
- No worker edits the original worktree, root README, another worker's scope, or test content. No worker commits, rebases, completes or archives. New tests still require user authorization.

## Initial integration gates

1. Foundation publishes its real runtime API for adapter integration; source-preserving migration and Cargo dependency checks must establish that adapters no longer import e-tui.
2. Private modules compile against that API and workspace manifest registration is serialized by the foundation/integration owner.
3. A fifth Pi integration child waits for all four writer exit files before modifying any product source. It then inspects actual handoffs/code/checks, repairs shared integration, executes switching/delegation and finishes storage/composer integration in dependency order. Its launch does not mean these dependent tasks have started. It stops with an explicit blocker if writer termination cannot be established within its bounded wait.
4. Run formatting/Clippy and existing scoped checks only once concurrent source edits settle. Record stale old-binary test expectations without changing tests.
5. Native capabilities require explicit actual evidence. Installed-version/schema/source inspection is not a model-turn or terminal-compatibility run. Native paid calls, authentication mutations and deployment are not part of worker autonomous qualification.
6. Keep all changes active. Implemented contracts are synchronized as delivered; never copy speculative research into current architecture wholesale.

## Current execution state

The initial workers exited and the integration child timed out before running the original wave 2. The [initial](acceptance.md) and [round 2](acceptance-round-2.md) reviews describe earlier checkouts, not the current feature branch.

Delivery-04 Wave 1 started from `feat/e-agent` at `a972f44`. The current `eagent` opens new or saved e conversations detached. An eligible send can activate Pi, DSH or Codex when its prerequisites are met; Antigravity remains blocked before activation. Local conversation reopen and composer paste-file publication, Preview and recovery are implemented. Native paste-file delivery, attached-backend switching and application-owned cross-agent delegation are not delivered.

Wave 1 restored the existing cycle and leaf gate, fixed local draft rejection on a closed command channel, and removed stale executable references. See [tasks](tasks.md) for verification and open issues. No native qualification was performed in this wave. All six changes remain active.
