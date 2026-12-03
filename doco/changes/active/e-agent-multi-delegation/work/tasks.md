# Execution tasks

- [x] 1.1 Add neutral orchestration guidance and parent-only launch fields in e-runtime
  - Design: [implementation](implement.md)
  - Acceptance: e-runtime delegation_guidance provides sectioned orchestration guidance (every section <= 4,000 UTF-8 bytes), RUNNING_TASK_NEXT, CANCELLING_TASK_NEXT, format_child_task_prompt, and Codex/ACP formatting helpers; LaunchRequest carries host_mcp (redacted Debug) and system_guidance with zero new workspace dependencies.

- [x] 1.2 Upgrade loopback bridge to Streamable HTTP MCP and add e_capabilities, next, and constrained-child prompt envelope
  - Dependencies: 1.1
  - Design: [implementation](implement.md)
  - Acceptance: e-agent delegation bridge serves authenticated JSON-RPC 2.0 Streamable HTTP MCP (initialize, notifications/initialized, tools/list, tools/call) alongside the Pi shim route; e_capabilities reports live availability and caps; non-terminal e_delegate, e_task_status, and e_task_cancel responses include next; child runner wraps child briefs with format_child_task_prompt.

- [x] 1.3 Move Pi orchestration prompt injection to --append-system-prompt and implement Pi read-only ConstrainedChild
  - Dependencies: 1.1, 1.2
  - Design: [implementation](implement.md)
  - Acceptance: e-pi materializes private prompt files and passes --append-system-prompt for parent Pi; subagents.mjs contains zero cross-agent prompt logic and exposes e_capabilities as a direct tool; e-pi implements read-only ConstrainedChild (--mode rpc --no-session --no-approve --no-extensions --no-mcp --no-prompt-templates --no-themes --tools read,grep,find,ls) rejecting broadened policies, host tools, host MCP, or system guidance.

- [x] 1.4 Enable Codex and Antigravity parent MCP and guidance injection plus generalized parent delegation delivery
  - Dependencies: 1.1, 1.2, 1.3
  - Design: [implementation](implement.md)
  - Acceptance: e-codex injects mcp_servers.e-agent on parent thread/start and thread/resume and sectioned additionalContext on turn/start (rejecting both on ConstrainedChild); e-antigravity injects mcpServers on parent session/new and uses _meta.antigravity.systemPrompt.append or first-non-slash prompt wrapping fallback (continuing to reject ConstrainedChild); e-agent supports attached Pi, Codex, and Antigravity parents delegating to read-only codex and pi children with confirmed result delivery, /tasks, /delegate, and /agent switch barriers.

- [x] 2.1 Verify end-to-end Pi <-> Codex and ACP-fixture Antigravity -> Pi or Codex and synchronize current Doco specs
  - Dependencies: 1.4
  - Design: [implementation](implement.md)
  - Acceptance: Offline locked build, fmt, clippy, DSH (11/11) and Pi (2/2) architecture tests, all crate unit/native suites, 7/7 crate package verification, node --check on subagents.mjs, wave3-conpty.py, wave4-conpty.py, and wave5-multidelegation-conpty.py pass; current [architecture](../../../../architecture.md), [runtime and adapters](../../../../specs/runtime-and-adapters.md), and [interaction and sessions](../../../../specs/interaction-and-sessions.md) reflect delivered facts and honest live/Antigravity limits; doco check e-agent-multi-delegation passes.

## Verification

Wave 1: offline locked `eagent` build, workspace formatting and Clippy (existing warnings), `e-runtime` (4 tests), DSH architecture (11/11), Pi architecture (2/2), `e-pi --lib` (76 tests), Codex and Antigravity native fixtures, `e-agent --bin eagent` (61 tests), and `node --check` on [the Pi companion](../../../../../crates/e-pi/src/subagents.mjs) passed. Windows [Wave 3](../../../../../tools/wave3-conpty.py) and [Wave 4](../../../../../tools/wave4-conpty.py) passed; Wave 4 also exercised the authenticated MCP route, duplicate call identity, and Pi child completion and cancellation against scripted workers. No live model calls were made in Wave 1.

Wave 2:

| Gate | Result |
| --- | --- |
| Offline locked `eagent` build; workspace format and Clippy | Passed; Clippy reported existing warnings. |
| Offline locked DSH and Pi architecture suites | 11/11 and 2/2, respectively. |
| Offline locked runtime, Pi library, TUI library, and `eagent` suites | 4/4, 76/76, 623/623, and 61/61, respectively. |
| Offline locked Codex and Antigravity native suites | Both exited 0. Codex fixtures checked fresh and resumed MCP registration, UTF-8 context limits, and child rejection. ACP fixtures checked append, absent and explicitly disabled HTTP capabilities, and unchanged slash input before the one-time fallback. |
| Offline locked crate archive verification | 7/7 passed. The verifier now isolates the archive build target after the shared target reused stale registry metadata. On Windows, the successful run used `CARGO_NET_OFFLINE=true`, `CARGO_BUILD_JOBS=3`, `CARGO_INCREMENTAL=0`, and `CARGO_PROFILE_DEV_DEBUG=0` after paging-file and metadata-read failures. |
| Pi companion syntax | `node --check` passed. |
| Windows ConPTY | Waves 3 and 4 passed (five and eight scenarios). Wave 5 passed five scenarios: Codex → Pi, Codex disconnect, ACP append and fallback → Pi and Codex, and Pi → Codex and Pi. The driver exercised HTTP negotiation, child confinement, the pending/delivered/consumed ledger, sequential delivery, switch holds, bridge retirement, and no replay on disconnect. |
| Doco | Mechanical checks passed for this change and the six related active changes: delegation, runtime, Codex, Antigravity, history, and switching. Existing warnings in runtime and switching remain. |

Live Windows ConPTY boundary: real `agy 1.5.22` ran with a disposable CLI home, workspace, and application state. The ACP/HTTP trace relay observed no backend launch while detached and confirmed `systemPrompt.append` on startup. Agy presented the correct bearer on server/discover (HTTP 200, JSON-RPC `-32601`), initialize (HTTP 200, version `2025-11-25`), notifications/initialized (HTTP 202), and tools/list (HTTP 200). After selecting `gemini-4-hydrogen-low`, one explicit approval allowed tools/call for `e_capabilities` (HTTP 200). ACP returned `stopReason: end_turn`; the answer named Codex and Pi, and reported Antigravity and DSH as unavailable. Native background account lookups logged `You are not logged into Antigravity.` without blocking the Hydrogen turn. The initial relay attempt with an absolute `--app-data-dir` failed with ACP `-32603` (`must not be absolute`); the successful retry used relative native directories under the disposable home. No live children, Pi turns, or Codex turns were run.
