<!-- doco:lifecycle v=1 created-at=- completed-at=2026-12-07T08:56:54Z archived-at=2026-12-07T08:57:28Z -->
# e-agent-runtime

## Purpose

Introduce `e-runtime` as the shared, headless runtime contract/infrastructure library and `e-agent` as the only executable application. Replace the current two executable-adapter architecture without making one adapter depend on another or on the TUI.

The user authorized creating and executing these changes, and subsequently authorized refactoring affected existing tests for the new version. That implementation authorization did not include root README edits, completion, or archival.

## Scope and acceptance

- Add the `e-runtime` library and the `e-agent` package (original binary name `eagent`). Convert `e-pi` and `e-dsh` to library-only native compatibility layers: no `pie`, `dshe`, forwarding shells, or adapter-owned frontend loops.
- Final dependency graph: `e-agent -> e-tui + e-runtime + all adapters`; `e-tui -> e-runtime`; every adapter -> `e-runtime`, never `e-tui`, `e-agent`, or another adapter. `e-runtime` imports no workspace crate. Codex and Antigravity libraries are delivered by separate changes.
- Move actual shared request/event/identity/capability contracts to `e-runtime`, keeping frontend-only state and rendering in `e-tui`. Native transport/DTO/auth/session authority remains adapter-owned. Common application filesystem effects and composition move to `e-agent`.
- Reuse existing Pi and DSH behavior behind one responsive application entry. Preserve Pi two-pane semantics and existing native capability restrictions. Do not replace functional runners with placeholder implementations.
- `cargo run` defaults to `e-agent`. `eagent --agent pi|dsh` selects startup adapter; a fresh unspecified selection defaults to Pi. `eagent dsh setup` and `eagent dsh clean` retain explicit DSH maintenance responsibilities. Invalid or unavailable selections fail explicitly. New adapter registrations follow dependency delivery.
- Remove product binary targets from adapter manifests and release/install paths. Package/archive tooling must reflect libraries plus the one product binary. Root README remains untouched pending permission.
- Migrate affected existing tests to the new binary and layer owners. Consolidate duplicated checks and remove obsolete implementation assertions with evidence; do not weaken behavior or safety requirements or add speculative coverage.

This is the foundation for `doco:e-agent-history`, `doco:e-agent-codex`, `doco:e-agent-antigravity`, `doco:e-agent-switching`, and `doco:e-agent-delegation`. Those changes own durable storage, new protocols, switching and children; this package is not a duplicate umbrella implementation.

## Result

Delivered the dependency-free workspace runtime layer, library-only native adapters, and application-owned composition and worker lifecycle. The sole product binary was later renamed from `eagent` to `e`.

Verification: independent archive builds for all seven crates, offline application and adapter checks, generated-artifact checks and Windows fixture runs passed in the integrated review. Cargo metadata confirmed the production graph and single binary. This does not qualify all native settlement paths.

The user accepted closure with two limits: legacy Pi/DSH operations do not all correlate command settlement and uncertain outcomes, and live Pi two-pane/native and DSH managed setup/connection parity was not established. DSH remains unqualified for durable task settlement.
