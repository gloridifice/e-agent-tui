# Execution tasks

- [x] 1.1 Carry explicit link metadata through Markdown and implement gesture arbitration.
  - Acceptance: Old and new message/Reading labels hit the correct target; single, middle, double and drag are mutually exclusive; source copy and keyboard tags survive.
- [x] 1.2 Implement local target classification, validated configuration, safe routing and text fallback.
  - Acceptance: First match wins, protected types do not execute implicitly, and extensionless text reaches the special editor route only inside Herdr.
- [x] 2.1 Wire correlated open effects, deferred editor selection and preference persistence.
  - Dependencies: 1.1, 1.2
  - Acceptance: No prompt on startup or explicit routes. Selection saves and continues; cancel does neither. External and system opens do not block the TUI.
- [x] 2.2 Implement Herdr detection, verified pane lifecycle, template runner and five presets.
  - Dependencies: 1.2
  - Acceptance: From the source pane, launch and reuse per handler with isolated identities; never inject into uncertain panes or silently substitute programs. Distinguish experimental or platform-limited support.
- [x] 2.3 Wire live owned-pane count and confirmed batch close.
  - Dependencies: 2.1, 2.2
  - Acceptance: Includes non-reused panes, excludes foreign panes, reconciles manual closes, and does not close on exit.
- [x] 2.4 Prewarm one shell asynchronously by default inside Herdr with explicit opt-out.
  - Dependencies: 2.2
  - Acceptance: Disabled/outside Herdr creates nothing. Background readiness does not delay input, open, or editor choice; a verified ready reserve moves to the requested split without restarting the shell. Unready/unusable reserve falls back to cold open; unused reserve is not counted and is safely retired on exit. Preserve consumed editors.
- [x] 3.1 Synchronize current contracts and verify delivered behavior.
  - Dependencies: 2.3, 2.4
  - Acceptance: Record actual checks, environments, failures and deferrals; run Doco validation. Keep change active.

## Verification
Existing Windows regression checks: `cargo test --offline -p e-tui --lib quick_links` (17 passed) and `cargo test --offline -p e-tui --lib runtime::input` (38 passed). These cover legacy tag and input behavior, not end-to-end editor launches.

Isolated TUI picker smoke: clicks require a matching press/release on a visible control. Cancellation did not write config; an accepted choice persisted for the pending file. Physical click-through from Markdown to each live editor was not exercised. Workspace `cargo fmt --all --check`, `cargo check --offline -p e-agent`, `cargo clippy --offline --all-targets` (with warnings) and `git diff --check` passed. With user approval, the existing selection test now expects the visible label on drag and retains the original keyboard URL assertion. `cargo test --offline -p e-tui --lib runtime::controller::selection_tests` passed all 12 tests.

Cold-path integration: a disposable Windows harness using the production opener and presets against Herdr 0.9.5 exercised Neovim launch/reuse, independent handler sessions, focus, owned close and manual-close reconciliation. Vim (+clientserver), Helix and Nano each opened a second file. Emacs was not installed; the missing program produced an error without splitting. One loaded Neovim trial timed out after opening the file; it did not send duplicate input. Linux compile was checked, not a Linux runtime launch. These checks bypassed the e UI.

Prewarm implementation smoke, Windows/Herdr 0.9.5: the actual e executable parked one ready unfocused shell by default. Normal application exit succeeded and cleaned the unused tab and state directory. `prewarm = false` created none; e started and exited outside Herdr. A temporary production-engine harness consumed the reserve into Neovim with unchanged terminal ID and shell PID; the owned count rose from zero to one and the editor survived e-owner shutdown. A cold split remained available both before readiness and after external takeover, without closing the taken-over shell. Force-killing a consumed pane after ownership ended can leave private session markers. No Linux runtime or full Markdown-to-warm-editor gesture was measured.

Pre-implementation feasibility probe (Windows, Herdr 0.9.5, profile-free pwsh 7.7.0; three interleaved trials per path): median cold split to marker file 1355 ms, ready pane move to marker 210 ms, background readiness 1195 ms. The pane and terminal IDs, shell PID, start time and in-memory nonce survived the move. Source focus and tab were preserved; the emptied reserve tab disappeared. This is not validation of the e implementation. Follow the checks in [implementation design](implement.md).
