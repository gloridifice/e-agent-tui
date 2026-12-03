# Tasks

- [x] 1.1 Persist conversation project identity and resolve existing worktrees.
  Acceptance: linked-tree recovery and exact same-repository selection.
- [x] 1.2 Integrate local command and qualified workspace detachment.
  Dependencies: 1.1
  Acceptance: retain e ID and transcript, switch future effects, and block unsettled work.
- [x] 1.3 Route and record delegated workspaces.
  Dependencies: 1.1
  Acceptance: both tool transports and the manual command qualify before admission.
- [x] 1.4 Synchronize current contracts and verify the feature.
  Dependencies: 1.2, 1.3
  Acceptance: scoped build and practical checks with results recorded.

## Verification

- Cargo check, workspace formatting check, Clippy (with unrelated warnings), and the 11 existing e-tui command tests passed. The Pi companion passed Node syntax validation.
- Windows ConPTY smoke checks used disposable Git worktrees: list from a checkout subdirectory, reject a missing or ambiguous name, select by absolute path, run local shell in the selected tree, and recover the same e ID after removal even when the old directory was recreated inside the main checkout.
- With the existing scripted Codex worker, the manual command and MCP tool each accepted a valid worktree and rejected a missing one. The child launched in the target tree, left the parent in place, and delivered its result. A busy switch was refused; a later idle switch preserved the transcript and sent the next prompt once in a fresh native binding. The Pi tool schema was not exercised against a live Pi parent.
- The final Windows Cargo link produced the executable in <code>target/debug/deps/</code>, which was used for verification. Cargo could not replace the existing <code>target/debug/eagent.exe</code> (access denied); no binary was installed.
