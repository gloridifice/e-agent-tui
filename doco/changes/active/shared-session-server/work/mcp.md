# Shared MCP manager

Restore the MCP panel for Pi and Codex, without provider-account login or a shared credential/config store. The panel identifies both backends and manages the current attached binding only; it never starts another agent for inspection. Unavailable operations stay absent. Codex initially exposes native inspection and configuration reload, not a Pi-style editor or per-server reconnect. Unsupported OAuth operations remain native CLI workflows. The frontend may show a bounded, explicitly non-live summary of the other backend from its last local inspection after a handoff; it does not retain credentials, tool metadata or live status in that summary.

Use a controller- and binding-scoped IPC operation. Private MCP replies, authorization links and callbacks are direct messages, never replayable updates or history. Losing control, closing the panel or detaching withdraws frontend access, but cannot undo committed effects. Hold conflicting native work until settlement; do not replay failed or ambiguous mutations. Use the existing Pi companion and Codex App Server, not independent MCP clients. Qualify Codex status fields against its native API and do not expose configured endpoints or transport secrets.

## Verification

- `cargo test -p e-agent --test pi_shared`: passed. The Pi process fixture exercises MCP discovery, inspection, private callback delivery, observer rejection, takeover-driven cancellation and absence of private events from replacement snapshots.
- `cargo test -p e-agent --test codex_native -- shared-mcp`: passed. The fixture observes a thread-scoped query and native reload, verifies unknown versus connected status and ensures unneeded endpoint/descriptor data is not forwarded.
- `cargo test -p e-tui --lib runtime::controller::key_mapping_tests`: 24 passed, including capability-specific `/mcp` routing and draft preservation on local rejection. `cargo test -p e-server --lib reload_`: 7 passed.
- Workspace all-target compilation, format, Clippy and diff checks passed; Clippy reports existing warnings. Doco's mechanical check passes with unrelated outstanding tasks and upstream blockers.

No live provider, real OAuth flow, installation, service restart or change completion was performed. IPC v24 requires matching frontend and server builds. The DSH bridge wire contract is unchanged.
