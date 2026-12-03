<!-- doco:lifecycle v=1 created-at=2026-12-03T04:44:51Z completed-at=- archived-at=- -->
# Discover agents and choose a route in /model

## Purpose
Users need to see which agents, models and reasoning efforts are available before sending their first message. The separate agent picker and attached-only model list cannot express that choice.

## Scope and acceptance
- On interactive startup, check Pi, DSH, Codex and Antigravity independently without blocking the first frame. Allow bounded read-only CLI queries and service handshakes, never create/resume a native conversation, run inference or send a prompt during discovery.
- Replace the <code>/agent</code> conversation command with <code>/model</code>. Keep the `--agent` launch option. The first menu column lists agents with a trailing availability dot (pending grey, available green, unavailable red); distinguish selection from status and explain failures. Availability does not promise quota or inference success.
- Use three linked columns (agent, provider, model) when multiple providers are selectable; otherwise omit the provider column entirely without dropping the true native route. Discover configured Codex providers and their models; Antigravity's flat model choices are not providers. Preserve native model IDs without synthetic groupings. The model picker confirms in one step. A separate reasoning-effort picker exposes only the current model's qualified levels, without model navigation or model names.
- Browsing or cancelling has no backend side effects. Confirming a model selects the complete route. A detached choice is applied and verified at first send. Attached changes respect task/switch/idle barriers; a failed selection must not silently use a default model, send a draft or discard the working binding. An available agent without a discoverable catalog may use its explicitly labeled backend default. Each letter mark is global and identifies the complete agent + provider + model route, even with a hidden provider column. Resolving a mark selects that exact route through the same barriers as a menu confirmation. Never match an identical model name on a different agent. Existing two-part marks must not silently bind to a different backend.
- Validate sending after switches in both directions among Pi, Codex and Antigravity using the explicitly requested models. Antigravity targets a fresh ACP session with application history; it does not resume native sessions. DSH switch eligibility, credentials, native history, README, and test files are unchanged. Synchronize the delivered user and runtime contracts.

## Result
Pending — not completed.
