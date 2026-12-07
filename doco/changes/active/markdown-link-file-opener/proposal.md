<!-- doco:lifecycle v=1 created-at=2026-12-04T09:55:09Z completed-at=- archived-at=- -->
# Markdown links and a local file opener

## Purpose
Let a reader copy or open a Markdown link without exposing its destination in the transcript. Local text files should open in the user's preferred editor when e runs inside Herdr; no editor is assumed installed or preferred.

## Scope and acceptance
- In message Markdown, including older messages and Reading, render an explicit inline link as its underlined label. Left click copies the original destination; middle click or left double-click opens once without copying. Drag still selects visible text. Preserve source, history and existing keyboard quick-link behavior.
- Open HTTP(S) with the system browser. Resolve local paths and local file URIs against the originating conversation's execution directory. Report unsupported targets and failures locally.
- A configurable local opener applies ordered filename, extension and basename glob rules to select a pane, external, system or disabled handler. Without a matching rule, Herdr routes **all detected text** to the preferred editor; nontext uses the configured default (system out of the box). Outside Herdr the unmatched default is system out of the box. Protect against inadvertent execution of dangerous file types.
- Detect Herdr automatically. Ask for an editor only when the text fallback is invoked with no preference. Offer Neovim, Vim, Emacs, Helix, Nano and Cancel. Selection persists and opens the pending file; cancellation has no side effects.
- Open beside the originating e pane without taking focus by default; reuse per handler when supported. All five presets and custom handlers share one declarative command runner. Verify session ownership before reuse or close. Show a clickable count of associated panes, confirm batch close once, and leave panes alone on e exit.
- Prewarm one shell by default in Herdr while the opener is enabled; allow opting out. Park it in an unfocused background tab, without picking an editor. Consume a verified ready pane on demand or take the ordinary cold path immediately. Exclude the reserve from the close count and clean up an unused owned reserve on exit, never an opened editor.
- Non-goals: new mouse activation for bare paths/URLs, line-number jumps, backend-side opening, editor-specific RPC clients, config hot reload and forced custom multiplexer layouts.

## Result
Pending — not completed.
