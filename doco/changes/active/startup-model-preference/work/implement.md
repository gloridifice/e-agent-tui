# Implementation design

## Baseline and goals
The picker selects a route for the current conversation; new conversations currently use the startup or focused backend. Honor a global mark without changing the current route or requiring an effort choice.

## Overall approach
`e-tui` owns the model preference, picker-only binding and display mark. `e-agent` owns new-conversation route selection and records a model only on authoritative user-input admission.

## APIs and data model
The shared frontend config stores one agent, provider and model. The state database stores one last-used route per state root; migration initializes no model and retains all existing conversation data. Neither field stores effort. The picker uses the normal config-persistence effect.

## Algorithms and rules
For a fresh opening and bare <code>/new</code>, select the qualified marked route first, then the last-used route in the selected state root, otherwise retain the existing backend default. An explicit agent or backend-specific launch arguments constrain initial preference lookup; <code>/new</code> has no explicit agent. Reopen restores its own conversation and draft. Resolve the chosen model's configured default effort with the existing catalog check. Store the last-used model in the same transaction that commits correlated interactive input admission.

## Fixed decisions and discretion
DSH cannot attach an exact initial route and remains backend-default only on this path. An unavailable stored model is not silently replaced before sending. Keep first-send laziness, draft safety, exact route verification and existing backend authority over unset effort.

## Verification and documentation impact
Verify through isolated terminal and adapter scenarios with no live model turns; run relevant existing checks. Update current interaction, presentation and storage contracts. No change to model letters, delegation, native authentication, README or adapter permissions.
