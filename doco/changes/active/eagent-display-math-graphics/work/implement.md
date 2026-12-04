# Implementation design

## Baseline and goals

The e-agent branch owns the sole `eagent` binary and allocates separate conversation viewports in the [workspace runner](../../../../../crates/e-agent/src/pi/workspace_runner.rs). Use the read-only `e-terminal-math-images` worktree at `fc0b94f`, including its working changes and untracked modules, for graphics behavior, not for application composition. Existing Unicode math eligibility remains the first gate.

## Overall approach

The application initializes negotiation; the frontend owns terminal input and presentation.

## APIs and data model

After terminal/input setup the runner asks `TerminalOwner` to negotiate once. The Windows byte reader feeds the existing VT parser; on Unix the bounded startup read takes place before constructing the crossterm stream. Preserve queued input and any in-progress byte sequence before the handoff. Track direct Kitty query response, primary device attributes and cell metrics independently under the same deadline. Only the exact Kitty success outranks Sixel. Leave late reply filtering with the input owner and keep diagnostics under the existing startup timing flag.

## Algorithms and rules

Shared Markdown assigns the same column to every row of a fitting display grid and attaches a first-row candidate. Preserve copy metadata, code-body wrapping, user folding and the existing reveal tracks. Resolve candidates using final display-row indices in each transcript or Preview viewport. Do not offer clipped or partially revealed grids. Terminal composition checks the final frame's cells and excludes competing or covered regions. Apply overlays after capturing text-only presentations and within the existing frame transaction. Use a terminal-lifetime bounded cache for rasterizer results; use placement-specific Kitty deletion, including on terminal restore.

## Background handling

Use a direct RGBA Kitty query and preserve the alpha channel through rasterization and transmission. For a successful placement only, replace the underlying glyphs with spaces in the terminal submission buffer after the text snapshot. Leave the cells' background intact. For Sixel on default-color cells, request OSC 11 in the existing startup batch; its optional reply is neither proof of graphics support nor a prerequisite for Kitty. Match explicit cell RGB without a query result. Never substitute a theme estimate for an unknown terminal default.

## Font size and image density

Use the terminal's measured cell pixels, not a configured point size or OS DPI. Keep the character grid's rows and columns authoritative. Fit the formula's natural aspect ratio inside that rectangle, making use of a multirow block's height for display math. Choose the vector sampling density separately from the displayed dimensions: small glyphs and scripts benefit from a bounded higher-resolution render, but display geometry must not grow with sampling density. Preserve alpha coverage while filtering and apply the Sixel matte only afterward.

In Herdr a confirmed Kitty placement's logical pixel measurements can describe the pane rather than the outer display. Keep the negotiated grid and ink fit, but retain bounded extra source samples for transmission instead of reducing the vector render to the virtual pane's pixels first. This is a sampling policy, not protocol detection or an estimate of the host DPI. Sixel has no separate cell placement scaler and must stay at its measured pixel size.

Refresh cell metrics when the terminal reports a resize; do not renegotiate protocols or wait on a timeout inside frame rendering. Invalidate encoded formulas when cell metrics change so placements use fresh pixels, including when the cell rectangle is unchanged. Without a reliable new measurement, retain the last confirmed dimensions.

## Fixed decisions and discretion

The startup deadline, capability precedence, and placement eligibility are fixed. Cache representation and helper naming are local choices. No new tests.

## Verification and documentation impact

Stage the font notice in the active release workflow and include it in the frontend crate. Synchronize the implemented presentation contract, owner boundary and binary archive contents. Validate with the scoped tests and product checks in [tasks](tasks.md).
