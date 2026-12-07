<!-- doco:lifecycle v=1 created-at=2026-12-03T08:15:53Z completed-at=2026-12-07T08:52:50Z archived-at=2026-12-07T08:52:52Z -->
# Remember the model for new conversations

## Purpose
New application conversations cannot remember a user's preferred starting model or fall back to the last model that actually handled input.

## Scope and acceptance
- In the <code>/model</code> model column, Tab marks one exact model as the global startup default; marking another replaces it, and marking it again clears it. Show the distinct mark and binding hint. Do not change the current route or ask the user to select effort.
- Ordinary startup and bare <code>/new</code> choose the marked agent, provider and model, or the last model used by an admitted input, or the existing default when neither applies. An explicit startup backend takes precedence over cross-backend preferences; reopening a conversation restores its own route. Use the existing supported model-level default effort, never a manually chosen last effort.
- Preserve detached startup and the exact-route verification barrier. Backends without an exact initial-route capability cannot set a model startup default. Do not add live model turns to validation or alter credentials and session data outside the isolated verification state.

## Result
Delivered an exact startup model mark, last-admitted-model fallback and supported model-level effort for new conversations. Explicit backend choice constrains the preference; reopening keeps its saved route. Isolated Windows fixtures verified toggling and clearing the mark, detached startup, refused admission, effort defaults, resume and migration. The build and scoped checks passed without live model turns.
