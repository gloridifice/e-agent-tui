# Tasks

- [x] 1.1 Integrate terminal negotiation and its input handoff.
  Acceptance: Only `eagent` starts negotiation; confirmed protocol, metrics, startup input, and late replies have independent handling.
- [x] 1.2 Integrate centered grids and bounded graphics composition with the current pane layouts.
  Dependencies: 1.1
  Acceptance: Fully visible fitting settled grids use the same origin for text and images, and no graphics enter copy or semantic state.
- [x] 1.3 Stage the font license and synchronize current contracts.
  Dependencies: 1.2
  Acceptance: Crate and binary release paths include the notice, and docs describe the delivered behavior.
- [x] 1.4 Blend graphics into the actual terminal background.
  Acceptance: Kitty uses alpha with no fallback glyphs showing through. Sixel uses a confirmed default or explicit cell RGB. An unavailable background reply does not disable Kitty or extend the shared deadline; no probe response reaches the composer.
- [x] 2.1 Validate the port and record limits.
  Dependencies: 1.3
  Acceptance: Run relevant locked checks, scoped tests and help dispatch. Attempt cross-target and terminal smoke checks; record any gaps.

- [x] 3.1 Fit the displayed formula and sample its vector glyphs using measured cell dimensions.
  Acceptance: Compare the same formula at multiple cell sizes. The displayed canvas matches the allocated cell rectangle without stretching, clipping, or compositing on an assumed background; temporary rasterization stays bounded.
- [x] 3.2 Refresh the raster after a reported zoom/resize without renegotiating the graphics protocol.
  Acceptance: Reuse the previous measurement if the host cannot report a valid replacement. Verify changed and unchanged measurements, cache replacement and applicable platform paths.

- [x] 3.3 Preserve source detail for confirmed Kitty placements inside Herdr.
  Acceptance: Compare the rendering equation in an actual Rio-hosted Herdr pane at the same cell placement; improve sharpness without changing the displayed bounds, exceeding raster budgets, or enlarging ordinary Kitty/Sixel payloads.

- [x] 3.4 Preserve glyph proportions when Herdr exposes its fallback cell shape instead of the outer cell shape.
  Acceptance: Use an optional locally measured cell aspect only for fallback-metric Kitty placements in Herdr. Compare the same physical square or formula at identical cell placement in the external terminal, retain the density improvement and leave unaffected paths alone.

## Verification

- Herdr coerced every attempted Kitty placement form (both dimensions, width-only, height-only and native size) to its virtual grid. A square appeared as 38×47 px in a 12×3 placement on this Rio/Herdr host. With the locally measured 25:10 outer cell aspect, a real `eagent` replay of a synthetic rendering equation in the same pane changed from 306×65 ink pixels to 306×51 at identical width, matching the correction from the 16:8 virtual aspect. Neither centered placement nor density had to change.

- Rio 0.5.32 reported 10×25 pixels per cell directly; a Herdr 0.9.5 pane in the same Rio configuration reported 8×16. In a fresh Rio-hosted Herdr session, the rendering equation at 58×3 cells had visibly sharper subscripts and integral strokes with the final 928×96 Kitty source than with the old 464×48 source at identical placement. An isolated wire check also verified transparent margins, resize replacement, native-density fallback at the pixel limit and unchanged Sixel output. The locked workspace check, root help launch, formatting and Linux frontend cross-check passed.

- Metric refresh: a controlled Windows ConPTY resize run exercised changed, duplicate, absent and late responses with key delivery. Kitty wire output for a 28×4 slot changed from 280×80 to 336×96, deleting the old placement first; unchanged metrics sent no image. Native workspace and Linux `e-tui` cross-checks, formatting, 42 scoped input/terminal tests and 38 render tests passed. The freshly linked binary printed help directly; a running debug binary prevented Cargo from replacing the default Windows executable. Live Linux zoom was not exercised.
- Font fitting: decoded Kitty output for four formulas using their actual character-grid dimensions across five cell sizes (6×12, 9×18, 12×27, 16×32, 24×52). All 20 images matched the expected pixel canvas with at least one pixel of ink margin. At 12×27 the fraction with numerator a and denominator b+c occupied 82×74 pixels instead of 69×62 in the same 84×81 slot; the longer quadratic formula remained width-limited. Injected Kitty and Sixel output into WezTerm to check rendering on light and dark fields; this does not exercise live resizing or negotiation.

- A Windows PTY harness using the production input source selected Kitty for both response orders and Sixel on Kitty timeout; a non-Sixel DA1 retained text, and the typed key was preserved. Direct, byte-fragmented OSC 11 replies with BEL and ST produced RGB (17, 34, 51); the local ConPTY smoke did not confirm a default color, so that host path exercised the missing-color fallback instead.
- Integrated background pass: locked workspace check and `eagent --help` dispatch passed on Windows, and locked `e-tui` cross-check passed for x86_64 Linux. Existing input, terminal, render, Preview, selection and transcript layout filters passed (99 tests). Workspace/all-target Clippy completed with warnings. A width sweep at 38, 39, 6 and 2 body columns confirmed whole-grid centering and left clipping. Injecting the final wire output into WezTerm 20240203 confirmed both formulas render without a background rectangle: sample pixels inside and outside the empty part of each image matched exactly on dark RGB (29, 34, 43) and light RGB (242, 239, 226). The Sixel encoder leaves the background unpainted and blends covered edges before quantization. Emulator injection is not end-to-end capability negotiation; live Linux terminal behavior was not checked.
- Port baseline, before the background extension: `cargo run --locked -- --help` launched `eagent`. The existing `render::tests`, `ui::region::preview` and `ui::selection` filters passed (38, 7 and 5 tests). `cargo package --list --allow-dirty --locked -p e-tui` included the [KaTeX font notice](../../../../../crates/e-tui/assets/licenses/KaTeX-OFL.txt), and the Linux/Windows binary release staging step copies the same notice.
