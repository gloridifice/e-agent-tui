# Implementation design

## 1. Baseline and goals

- The e-runtime timeline module already has scheduled, started, finished and progress facts. Pi’s fallback adapter flattens fallback attempt, timer and error into one English string, losing the error at dispatch. Native Pi reports start/end in the Pi adapter; distinguish successive sequences rather than reusing the constant native activity ID across turns. The DSH bridge adapter maps scheduled and started; it does not supply a dedicated finished event.
- The Codex worker filters `error` on thread and active turn, then emits only `RuntimeEventKind::Retrying(bool)`. The child coordinator consumes this edge. The interactive runner already forwards `RuntimeEventKind::Agent` timeline records scoped to the current binding.
- The TUI retry projector constructs ordinary activity rows. The working indicator component selects a Braille spinner for running and a dot for waiting. The frontend reducer currently settles ordinary retries on assistant chunks but excludes fallback progress from generic turn settlement. `app_task_strip.rs` already defines the four target glyphs. Do not change the child strip's timing or contents.
- At planning time the checkout has unrelated edits including the workspace runner, its module, the workspace Cargo configuration and current documents. Recheck before implementation; do not overwrite or revert them.

## 2. Overall approach

Adapters report facts; the interactive transcript consumes those facts and supplies the per-pane, ephemeral animation. Use the same activity projection for all qualified sources; leave child reporting alone.

## 3. APIs and data model

1. Keep the shared semantic timeline as the only route into transcript projection. Carry typed attempt, optional maximum, phase, bounded error text and optional wait information; do not split human-readable strings to recover fields. Reuse scheduled/started/finished facts where they carry the necessary data, and extend fallback progress to carry attempt, wait and error separately from outcome detail. Keep native JSON, retry scheduling and retry dispatch in the adapters. Missing error text uses the last known reason for that sequence, then a short localized fallback. Do not invent a limit or time.
2. Pi fallback publishes the current remaining seconds from its existing monotonic deadline. Retain the latest display error across continuation dispatch; do not reuse it as a new failure trigger. Partial assistant output does not settle fallback. Native Pi and DSH use supplied attempt/limit/delay, with the same stable identity across schedule/start/update for one sequence. For a live relative delay, compute a presentation deadline once per scheduled attempt. Clamp at zero, hide elapsed countdown, and wait for evidence rather than dispatching or declaring success from the UI clock. A later adapter update supersedes the estimate. Never start a countdown from replay time.
3. Codex keeps retry reporting on the owning `Active` turn. An affirmative, owned `willRetry` error starts/updates the row; report only the bounded, display-safe error message, not the notification body or debug fields. Use an authoritative attempt if available; otherwise count affirmative retry notifications for this sequence from one (deduplicate by native event identity if supplied). Do not count deltas or draw ticks. No maximum or countdown without protocol evidence. Keep the existing child boolean route. Emit semantic facts for the interactive projection through the existing `timeline` helper. A resumed model/tool event ends the active animation, not the turn; keep final outcome tied to correlated terminal evidence. A negative notification, interruption, disconnection or retirement cannot leave a rotating row or mark an unknown outcome successful; stale events cannot affect a new turn.
## 4. Algorithms and rules

4. Store presentation fields on the existing correlated activity, not in a second transcript store or the composer. Use retry-specific rendering for a single clipped, grapheme-safe row; localize the UI-owned text, not the provider error. Use the same four glyphs and error color as the child strip. Advance a four-phase index from the existing animation cadence, not modulo four of the ten-frame Braille index (it skips frames on wrap). Patch active row ranges only; do not emit semantic events, append transcript rows, or write durable history on animation ticks. Stop retry-only wakeups on settlement, reset or binding replacement. Keep history and held selection static.
5. Update the same activity to a static outcome: localized success/cancel text or final error. If a distinct turn-end error surface represents the same correlated final failure, project that failure once, without deduplicating by text across turns. Preserve ordinary turn errors, distinguish Pi native and fallback lifecycles when they overlap, and never let generic partial-output handling mark a fallback successful. Do not add a persistence format or change what goes into execution history.

## 5. Fixed decisions and discretion

Fixed: Pi, DSH and Codex; known delays only; one correlated activity and no policy changes. Field/type names, module placement and helper extraction are discretionary within these boundaries.

## 6. Verification and documentation impact

Exercise waiting → attempting → terminal, repeated failures, zero/unknown delay, no attempt ceiling, narrow panes, history and cancellation. Check stale Codex notifications, Pi fallback on partial output, side-pane ownership, and simultaneous delegated retry. Use scoped existing tests and a deterministic local terminal/fixture exercise where available; record actual evidence and any unverified paths. No new or edited tests without explicit permission. Update the presentation contract and the normalized-event boundary in the runtime and adapter contract only after delivery. No new keys, bridge wire events, README or ADR changes.
