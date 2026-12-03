# Execution tasks

- [x] 1.1 Normalize retry display data and lifetime for Pi and DSH.
  - Design: [implementation design](implement.md)
  - Acceptance: attempts, limits, wait and error remain separate; attempts in one sequence correlate and independent sequences do not overwrite each other. Dispatch retains the error; retry budgets, Pi fallback settlement and the DSH wire stay unchanged.
- [x] 1.2 Publish scoped Codex retry details to the interactive timeline.
  - Dependencies: 1.1
  - Acceptance: a matching affirmative notification displays its error and count; unknown limit/delay are omitted. Resumption and terminal/retirement paths stop rotation; stale notifications and ordinary failures cannot start it. The delegated task strip still receives its existing signal.
- [x] 2.1 Project and animate the retry row in the owning conversation.
  - Dependencies: 1.1, 1.2
  - Acceptance: consecutive animation ticks show all four red frames in order; one row retains count and reason across backoff/attempting. Known wait text is localized and changes by seconds. Terminal states are static, with one correlated final error. Narrow and split views respect pane boundaries; replay does not restart the clock.
- [x] 3.1 Verify delivery and update current contracts.
  - Dependencies: 2.1
  - Acceptance: run `cargo check -p e-agent`, scoped existing adapter/TUI tests and applicable formatting/lint per repository policy. Verify layout and lifecycle cases from the [design](implement.md); distinguish observed behavior from unexercised live providers. Synchronize delivered contracts and run `doco check conversation-retry-indicator`; do not complete or archive the package.

## Verification

- `cargo check -p e-agent`, `cargo build -p e-agent`, `cargo fmt --all --check`, `git diff --check`, and `doco check conversation-retry-indicator` passed. `cargo clippy --workspace --all-targets` finished with warnings and no errors. The current presentation and runtime contracts describe the delivered behavior.
- Built the product and exercised the production Pi adapter, DSH normalizer, transcript reducer and Ratatui renderer through local, disposable diagnostic drivers. Ferra emitted a single red cell (RGB 224, 107, 117) in all four phases and returned to the first phase. On the same row, a Chinese 17-second native Pi backoff became attempt 2/5 with the same error, then static success. A child label animated separately and a second pane state had neither indicator. A 24-column frame clipped the reason without wrapping. Pi fallback showed 1/5 at 01:00, retained the reason at dispatch and on partial output, then became static on cancellation. DSH fixture records rendered 1/2 waiting and attempting; snapshot replay stayed static across a tick.
- Exercised the Codex worker against a disposable local JSON-RPC peer. Wrong-thread and wrong-turn errors produced no rows; two affirmative owned notifications yielded attempts 1 and 2, no cap or countdown. Output paused the row; the final failure was shown once with the final reason. The separate child signal still reported active/inactive.
- Existing checks exercised the Pi adapter unit group (28), the Codex native fixture, the DSH wire-contract suite (2), and targeted TUI activity, animation, selection and history-prepend cases. The DSH fixture snapshot example and generated protocol check passed. No repository tests were added or modified. Real network provider failures, physical terminal rendering and a live two-conversation run were not exercised.
