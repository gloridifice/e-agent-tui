<!-- doco:lifecycle v=1 created-at=- completed-at=2026-12-07T08:52:38Z archived-at=2026-12-07T08:52:40Z -->
# Display-math graphics in eagent

## Purpose

Character grids preserve LaTeX display math without terminal-specific dependencies at runtime, but large fractions and matrices are hard to read in cells alone. The graphics implementation from the terminal-math worktree needs to fit the current single-binary workspace and its multi-pane renderer.

## Scope and acceptance

- Negotiate direct Kitty or Sixel once at interactive startup through the existing input owner. Require confirmed support and usable cell dimensions; prefer Kitty and keep the text fallback.
- Center fitting display grids in their own pane body. Offer images only for fully visible settled grids in the transcript and Preview, and retire them when the text becomes obscured or moves. User cards and inline formulas remain text.
- Avoid a rectangular background on light or dark terminals. Kitty images must be transparent without showing the fallback glyphs underneath. Sixel uses the actual cell background, or the confirmed terminal default for reset cells. If that color cannot be determined, keep the character formula rather than guessing a color.
- Size displayed formulas and their raster resolution from measured terminal cell pixels; use a fresh measurement following a reported resize when available, without renegotiating the graphics protocol.
- Ship embedded font notices with the crate and the `eagent` binary archives.

## Non-goals

No changes to native adapter launch, semantic Markdown, history, copy, inline math, or terminal settings. No graphics passthrough through terminal multiplexers.

### Acceptance

Startup preserves ordinary input and ignores probe replies, including late replies; the negotiation shares one deadline. Graphics leave the same row geometry and source/copy behavior as character grids across transcript scrolling, parallel panes, and Preview. Validate locked workspace and scoped tests, help dispatch and release asset inclusion, and record any terminal checks not performed.

## Result

Delivered shared Kitty/Sixel negotiation and centered display-math overlays in the transcript and Preview, with unchanged text geometry and source copy. Kitty retains transparency; Sixel uses a confirmed background or falls back to text. The binary and crate packaging include the font notice. Scoped checks, Windows PTY negotiation and resize probes, WezTerm image injection, and a Rio-hosted Herdr comparison verified the delivered paths. The Linux frontend cross-check passed; live Linux terminal behavior was not exercised.
