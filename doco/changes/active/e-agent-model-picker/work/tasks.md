# Execution tasks

- [x] 1.1 Implement bounded adapter discovery without native conversation activation.
  - Design: [implementation](implement.md)
  - Acceptance: Each adapter reports defensible availability and available provider/model/effort data or an explicit limitation, without prompts or sessions.
- [x] 1.2 Implement the unified model menu and remove the separate agent command.
  - Acceptance: Status dots follow agent labels, provider column is conditional, browse/cancel has no side effects, and confirmation identifies the entire route.
- [x] 1.3 Make persisted model-letter marks agent-qualified.
  - Acceptance: Each shortcut represents exactly agent/provider/model; ambiguous legacy routes and incompatible consumers never select another agent by mistake.
- [x] 2.1 Connect concurrent startup discovery and guarded route selection to the workspace runner.
  - Dependencies: 1.1, 1.2, 1.3
  - Acceptance: Interactive startup and selection are lazy, exact routes are checked before sending or committing a switch, failures retain drafts and owning bindings.
- [x] 3.1 Verify the integrated workflows and synchronize current contracts.
  - Dependencies: 2.1
  - Acceptance: Record actual mechanical, scoped and no-turn verification, including gaps; update only delivered current behavior.

- [x] 4.1 Verify live turns and switching for Pi, Codex and Antigravity.
  - Dependencies: 3.1
  - Acceptance: Reproduce and fix the Codex turn rejection, qualify exact Antigravity variant selection and fresh candidate handoff, and observe a reply after each ordered switch pair.

- [x] 5.1 Separate model and effort selection.
  - Dependencies: 2.1
  - Acceptance: One model confirmation, same-model no-op, target defaults, independent effort controls for current or exact pending routes, unchanged startup marks and native variant identity, and no detached backend activation. Verify and synchronize the relevant interaction and presentation contracts.
  - Verification: Built the current worktree and exercised isolated Windows terminal fixtures for one-step selection, valid and unsupported defaults, same-model confirmation by menu, letter and slash command, Tab persistence, independent effort selection, draft preservation and zero detached bindings. Attached Pi sent only the thinking-level setter for an effort change; attached Codex retained the e conversation and model when changing effort. Antigravity without independent levels showed a notice instead of either picker. Read-only Pi SDK discovery returned built-in, global and per-model defaults without changing its disposable settings or creating a session. Existing effort (21), model-mark (6), Pi admission (1), and architecture (13) checks passed. No real model turns or repository test edits.

## Verification
- Real Windows run: the previous binary reproduced Codex <code>turn/start</code> code -32600 after a real Pi reply and switch. Codex CLI 0.172.0 gates `additionalContext` behind experimental initialization. `agy` 1.5.22 exposed the same combined hydrogen variants as its CLI alongside separate ACP config options; use its native variant selection without doubling the effort control. The fixed binary ran Pi → Codex → Antigravity → Pi → Antigravity → Codex → Pi in one isolated e conversation; all seven prompts received replies and all input and context deliveries settled. Pi and Codex used GPT-6.1 Terra; Antigravity used Gemini 4 Hydrogen Low. Pi and Codex each reused one binding, Antigravity attached twice with full bounded handoffs, and six handoffs settled. No tools were requested. Native fixtures, architecture gates (11 and 2), formatting, and workspace Clippy (warnings) passed.
- Header follow-up: all 10 existing status tests passed. In an isolated Windows terminal, confirming Pi's `gpt-5.6-luna` with `high` changed the composer rule to `e·pi gpt-5.6-luna high · Detached` immediately. Browsing another agent and cancelling left that header unchanged. No prompt was sent.
- `cargo build --locked --offline -p e-agent --bin eagent` passed. Scoped existing model-mark tests passed (6); e-dsh and e-pi architecture gates passed (11 and 2); Codex and Antigravity standalone native fixture binaries exited successfully. No test files were added or changed.
- Windows `tui-test`, disposable frontend config/state: observed three columns for Pi and two for Antigravity, marked the first flat Antigravity model with Shift+S, cancelled, and selected it from the Pi menu with `s`. The resulting pane remained detached. The config retained `antigravity` scope, provider and exact model. Two legacy scoped `s` assignments were diagnosed at startup; a bare `s` kept the picker open, and reassigning with Shift+S left exactly one persisted agent/provider/model association. A fresh process resolved the saved letter after its catalog arrived. One separate Antigravity probe timed out and displayed a reason instead of a stale directory.
- A normal close checkpoint retained the exact pending Pi route and unsent draft. Reopening with the existing disposable Wave 3 fixture returning a different provider/model displayed a refusal, kept the draft and emitted no native `prompt`. With a manually seeded matching fixture route and effort in that disposable checkpoint, the same first draft reached the fixture exactly once and settled. No real inference ran.
- Workspace Clippy completed with warnings; workspace formatting check passed. Runtime, interaction, storage, architecture and launch-guide text synchronized. A Windows ConPTY attached Pi fixture switched to the exact letter-marked Codex model using an isolated native Codex home without sending a Codex turn. A second run invalidated only its disposable Codex configuration after discovery: native thread/start refused and the original Pi binding and transcript remained in the pane. Existing runtime command checks passed (11). That earlier run did not exercise live inference, Unix terminal parity, or live DSH model enumeration. The prior Wave 3 driver expects the removed /agent command and zero metadata processes, so it cannot certify this picker unchanged.
