# Execution tasks

- [ ] 1.1 Record ACP/native baseline and implement negotiation/transport.
  - Design: [implementation](implement.md)
  - Acceptance: bounded framing, request IDs, startup deadlines and actual capability negotiation.
- [ ] 1.2 Implement prompt streaming, modes/models, permissions and settlement/cancellation.
  - Dependencies: 1.1
  - Acceptance: background work cannot be mistaken for completed task; native authority and error states preserved.
- [ ] 1.3 Implement qualified history/host-tool/native-child capability projection.
  - Dependencies: 1.2
  - Acceptance: unavailable controls explicit; no fake child IDs or private database control dependency.
- [ ] 2.1 Integrate e-runtime/eagent and verify delivered capabilities.
  - Dependencies: 1.3
  - Acceptance: compile boundary and startup registration after doco:e-agent-runtime; actual/unrun native checks recorded; current-doc synchronization coordinated.

## Verification

`cargo build --offline --locked -p e-agent --bin eagent` passed. Windows `tui-test run … eagent --state-dir … --agent antigravity --cwd … --executable <missing exe>` reached the native startup error and recorded no attachment. Startup/catalog integration exists; prompt and permission handling are disabled in the application. Integration re-ran startup with the repaired adapter and isolated PATH containing no agy; eagent exited with the native absence diagnostic and no application attachment. Permission review remains off in the TUI. Blocked: an installed official `agy` executable is required to verify the handshake version, workspace ownership on continuation, and settlement. No native permissions, ACP success, live turn, completion or archive verified.
