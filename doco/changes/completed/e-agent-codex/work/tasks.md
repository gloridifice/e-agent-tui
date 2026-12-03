# Execution tasks

- [x] 1.1 Qualify the app-server schema baseline and implement bounded stdio transport.
  - Design: [implementation](implement.md)
  - Acceptance: record native schema/version; bound framing and correlate requests and deadlines.
  - Evidence: Windows `codex-cli 0.172.0` default schema and an isolated no-turn startup probe.
- [x] 1.2 Implement native lifecycle, streaming, approval and cancellation conversion.
  - Dependencies: 1.1
  - Acceptance: distinguish admission, rejection, and settlement; preserve approval ownership and explicit unsupported outcomes.
  - Evidence: the local process fixture exercised rejection versus uncertain admission, streamed text and tool results, one-time command and patch decisions, turn-scoped permission grants, stale decisions, withdrawal, and interrupt settlement after acknowledgement.
- [x] 1.3 Implement bounded history export and explicit capability limits.
  - Dependencies: 1.2
  - Acceptance: export provenance and coverage, represent capability limits, and distinguish native from application-owned child work.
  - Evidence: the fixture verified workspace checks before/after resume, bounded finalized text export with provenance and omissions, and read-only/workspace-write child policy requests. The adapter does not register dynamic host tools or expose native-child control.
- [x] 2.1 Integrate e-runtime/eagent and verify the delivered surface.
  - Dependencies: 1.3
  - Acceptance: maintain the adapter dependency boundary, register startup selection, and document verified and unrun capabilities.
  - Evidence: Windows ConPTY with the local fixture verified zero launch while detached, first send, streaming, scrolling to the end of a long approval, explicit approval, interrupt, and exit 0. The application stored the fixture's continuation on the matching binding; application reopen is still local-only.

## Verification

- `cargo test --offline --locked -p e-codex` passed, including the `native` stdio fixture. DSH and Pi architecture gates passed (11/11 and 2/2), as did the e-tui library and eagent binary suites, workspace Clippy, and formatting.
- The real CLI probe used an isolated Codex home and empty workspace: `--version`, `initialize`/`initialized`, ephemeral <code>thread/start</code>, <code>model/list</code>, and clean EOF shutdown. A separate no-turn probe confirmed read-only policy. The installed CLI returned read-only for a workspace-write request in the isolated Windows workspace; the adapter requires confirmation and rejects that fallback.
- No real model turn ran. Resume against a real saved thread, dynamic tool callbacks and real history paging were not exercised. Unsupported extended approvals and absent/oversized review details are declined. The adapter does not expose native-child controls.
- Later application integration verified attached Pi/Codex switching and authenticated host MCP with scripted workers (doco:e-agent-switching and doco:e-agent-multi-delegation). Those checks do not qualify live switching or dynamic native host-tool callbacks.
