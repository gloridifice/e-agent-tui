# Execution tasks

- [x] 1.1 Implement bounded ACP transport and v1 negotiation.
  - Design: [implementation](implement.md)
  - Acceptance: bound frames and startup deadlines, correlate requests, and negotiate the actual ACP capability set.
  - Evidence: the local ACP process fixture exercised version/capability negotiation, session startup and missing-executable error handling. Live agy qualification remains open.
- [x] 1.2 Implement streaming prompt, catalogs, permission decisions and cancellation.
  - Dependencies: 1.1
  - Acceptance: preserve native permission/error authority and distinguish prompt completion from background settlement.
  - Evidence: the fixture supplied model/mode metadata and streamed text. It verified allow-once, refusal, withdrawal, active-prompt cancellation, and that an open tool call prevents settlement and another prompt.
- [x] 1.3 Implement qualified continuation and explicit capability limits.
  - Dependencies: 1.2
  - Acceptance: enforce workspace scope and report unavailable controls without fabricating child identities or reading private databases.
  - Evidence: the fixture exercised <code>session/load</code> and rejected a different workspace through negotiated <code>session/list</code>. Loaded sessions stay held without an idle fence. History export, host-tool callbacks and native-child controls are unavailable; the adapter does not inspect private storage.
- [x] 2.1 Integrate e-runtime/eagent and verify the delivered surface.
  - Dependencies: 1.3
  - Acceptance: maintain the adapter dependency boundary, register startup selection, and document verified and unrun capabilities.
  - Evidence: Windows ConPTY with the local fixture verified zero launch while detached, first send, streaming, scrolling to the end of a long approval, explicit approval, cancellation, and exit 0. The application stored the fixture's continuation on the matching binding; application reopen is still local-only.

## Verification and limits

- `cargo test --offline --locked -p e-antigravity` passed, including the `native` ACP fixture. DSH and Pi architecture gates passed (11/11 and 2/2), as did the e-tui library and eagent binary suites, workspace Clippy, and formatting.
- Live `agy` compatibility was not tested because the CLI is not installed on this machine. No paid or real model turn ran. Real native continuation, permission and background-work behavior remain unqualified. The change stays active.
