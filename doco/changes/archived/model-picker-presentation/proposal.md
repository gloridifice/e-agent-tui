<!-- doco:change mode=proposal-only -->
<!-- doco:lifecycle v=1 created-at=2026-12-03T07:11:28Z completed-at=2026-12-03T07:19:45Z archived-at=2026-12-07T08:44:51Z -->
# Stabilize the /model picker layout and cursor

## Purpose
The picker changes height as users browse catalogs of different sizes. Its status dots follow names of different lengths, and selected-route glyphs compete with the navigation cursor.

## Scope and acceptance
- At each opening, reserve the largest list height needed by the then-known agent, provider, model, and effort lists, including any live catalog. Cap the reservation to the available pane height. Shorter lists leave blank rows and longer lists scroll with the cursor. Navigation and late catalog updates do not change the reservation; resizing still applies the current pane limit, and reopening measures again.
- Replace the Agent status glyph with a smaller `•`, right-aligned inside the Agent column. Preserve grey, green, and red status colors.
- Show `›` and bold the row label only at the keyboard cursor, including the backend default and effort options. All other row prefixes are blank with the same space reserved, while existing foreground colors still distinguish the active route and browsing state.
- Check the behavior in an isolated terminal and update the current presentation contract. Do not change routing, discovery, shortcuts, or other menus.

## Result
Delivered stable picker height, right-aligned small status dots, and a single bold navigation cursor without changing routing or shortcuts. The current presentation contract reflects these changes.

Verification: an isolated Windows ConPTY run with local catalog fixtures checked that a delayed 30-model list scrolls to its last row without resizing the picker, reopening measures the larger list, and shrinking then enlarging the terminal reapplies the viewport limit. Cell inspection confirmed aligned grey, green, and red dots, one cursor with a bold label, and blank prefixes elsewhere during agent, provider, model, effort, and backend-default navigation. The eagent build, all six existing model-mark tests, formatting, and diff checks passed. No model turns ran.
