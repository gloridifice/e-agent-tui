# Tasks

- [x] 1.1 Open and manage a visible loading side pane independently of native startup.
  - Acceptance: the pane is interactive immediately, selection remains source-owned, and stale preparation cannot attach.
  - Verification: Pi terminal smoke with a local model stub exercised all four creation forms and confirmed that closing a loading fork dismisses the source chooser.
- [x] 1.2 Preserve composer and queue state through readiness or failure.
  - Acceptance: startup sends are explicit, FIFO, and held until readiness; draft and focus do not change unexpectedly.
  - Verification: Pi terminal smoke confirmed ordered submissions, preserved focus and drafts, and no dispatch on forced startup failure.
- [x] 2.1 Synchronize the contracts and help; run focused validation.
  - Dependencies: 1.1, 1.2
  - Acceptance: record build, mechanical checks, and any unexercised runtime paths.
  - Verification: existing TUI controller tests (71), Pi architecture checks (2), workspace formatting and Clippy, Pi companion syntax, and `doco check side-session-loading`. The optimized binary was compiled and exercised under `tui-test` with real Pi and a localhost model stub. All four creation forms, focus toggle and swap, FIFO delivery, draft retention, closing with queued work, and launch failure were observed. No remote model was used. Windows did not replace the in-use `eagent.exe`; the tested release binary was saved separately as `eagent-side.exe`.
