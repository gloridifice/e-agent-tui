# Implementation design

## 1. Baseline and goals

Baseline: branch feat/e-agent, commit 911feff.

Existing seams:
- e-runtime lifecycle contracts define LaunchRequest, LaunchPolicy (NativeDefault, ConstrainedChild), LaunchBoundary, SandboxMode, ApprovalCeiling, HostToolSpec, and RuntimeFactory.
- e-agent delegation coordinator, loopback bridge, child runner, and workspace delegation hooks implement SQLite v5 app_tasks, an authenticated loopback bridge (127.0.0.1:0, 256-bit Bearer token), and Pi-parent -> read-only Codex-child execution.
- e-pi process launcher and companion script launch Pi RPC with --extension and pass PIE_APP_BRIDGE_URL and PIE_APP_BRIDGE_TOKEN only to parent Pi; subagents.mjs currently contains no cross-agent system prompt guidance and handles tool forwarding plus result receipt delivery.
- e-codex worker and policy enforce ConstrainedChild (readOnly + networkAccess false + approvalPolicy never) on thread/start and reject widened responses, but do not yet inject parent MCP config or additionalContext.
- e-antigravity implements ACP initialize, session/new, session/prompt, permissions, and rejects LaunchPolicy::ConstrainedChild.

Goals:
1. Move cross-agent orchestration guidance into e-runtime as one neutral source (sectioned static guidance <= 4,000 UTF-8 bytes, e_capabilities, dynamic next anti-polling field, and constrained-child prompt envelope).
2. Inject Pi's orchestration prompt from Rust via --append-system-prompt (removing cross-agent prompt guidance from subagents.mjs).
3. Serve Streamable HTTP MCP (HTTP POST /mcp) from delegation/bridge.rs with zero new Cargo dependencies so Pi, Codex, and Antigravity parents share one authenticated delegation coordinator.
4. Implement read-only ConstrainedChild in e-pi and generalize parent delegation and confirmed result delivery to Pi, Codex, and Antigravity parents.

## 2. Overall approach

Crate dependency DAG remains unchanged and acyclic (e-agent -> e-tui + e-runtime + four library adapters; adapters depend only on e-runtime; e-runtime has zero workspace dependencies):

- e-runtime gains delegation_guidance (neutral prompt constants and builders) and parent-only runtime launch fields on LaunchRequest:
  - host_mcp: Option<HostMcpServer> (name, url, bearer_token) — strictly rejected when policy is ConstrainedChild.
  - system_guidance: Vec<String> — sectioned parent orchestration instructions (each <= 4,000 UTF-8 bytes), never attached to ConstrainedChild.
- e-agent:
  - delegation/bridge.rs accepts both HTTP POST /mcp (JSON-RPC 2.0 Streamable HTTP MCP: initialize, notifications/initialized, tools/list, tools/call) and HTTP POST /tasks (existing Pi companion route, extended with Action::Capabilities). Both require Authorization Bearer token matching and enforce the same authenticated Parent ownership check.
  - delegation.rs adds capabilities(...), attaches RUNNING_TASK_NEXT to non-terminal start, status, and cancel responses, and routes child spawning to Codex or Pi constrained child runners.
  - delegation/child.rs wraps every child brief with e_runtime::delegation_guidance::format_child_task_prompt and supports both BackendId::Codex and BackendId::Pi constrained read-only children.
  - pi/delegation_tasks.rs and pi/workspace_runner.rs generalize parent delegation from Pi-only to attached interactive Pi, Codex, and Antigravity parents:
    - All three receive host_mcp and system_guidance on NativeDefault launch (never on ConstrainedChild, never while detached).
    - Pi keeps its confirmed companion receipt path; Codex and Antigravity parents receive settled child result payloads via queued or idle AgentRequest::Input on the active parent binding and transition Delivered -> Consumed only after confirmed parent turn settlement for that correlated delivery (or Unreconciled on disconnect or timeout, keeping the /agent switch barrier intact).
- e-pi:
  - PiLaunchOptions adds append_system_prompt_files emitting --append-system-prompt <path> (materialized in the per-process private temp dir alongside the companion, permissions 0600 on Unix).
  - subagents.mjs registers e_capabilities alongside e_delegate, e_task_status, and e_task_cancel (all direct exposure), updates tool descriptions, refines result wrapper text, and contains zero cross-agent prompt guidance.
  - Adds a constrained read-only child launcher enforcing SandboxMode::ReadOnly, ApprovalCeiling::Never, no continuation, empty host_tools, empty host_mcp, and empty system_guidance, launching Pi with --mode rpc --no-session --no-approve --no-extensions --no-mcp --no-prompt-templates --no-themes --tools read,grep,find,ls and explicitly removing PIE_APP_BRIDGE_URL and PIE_APP_BRIDGE_TOKEN.
- e-codex:
  - Rejects host_mcp or system_guidance when policy is ConstrainedChild.
  - For NativeDefault parents:
    - Injects config entry mcp_servers.e-agent (url, tool_timeout_sec 30, http_headers Authorization Bearer, omit_tools_from code_mode and deferred) into thread/start and thread/resume.
    - Injects additionalContext into turn/start using numbered keys e_agent_orchestration_01, e_agent_orchestration_02, ... with kind application and section value <= 4,000 UTF-8 bytes.
- e-antigravity:
  - Continues rejecting LaunchPolicy::ConstrainedChild (unqualified without live agy verification).
  - For NativeDefault parents:
    - Passes mcpServers on ACP session/new when host_mcp is present (HTTP MCP server entry with Authorization Bearer header when supported by initialize capabilities; omitted cleanly if explicitly unsupported).
    - Reads initialize agentCapabilities._meta.antigravity.systemPrompt.append === true: when true, sends _meta.antigravity.systemPrompt.append on session/new and session/load; when false or absent, wraps the first non-slash user prompt in <e_agent_instructions> and <user_request> tags while leaving leading-slash commands untouched.

## 3. APIs and data model

- e_runtime::lifecycle:
  - HostMcpServer { name: String, url: String, bearer_token: String } with redacted Debug implementation.
  - LaunchRequest gains host_mcp: Option<HostMcpServer> and system_guidance: Vec<String> (default None / empty).
- e_runtime::delegation_guidance:
  - MAX_SECTION_BYTES = 4_000.
  - RUNNING_TASK_NEXT and CANCELLING_TASK_NEXT constants.
  - parent_orchestration_sections(native_subagent_tool: Option<&str>) -> Vec<String> (every section <= MAX_SECTION_BYTES).
  - format_child_task_prompt(workspace: &str, brief: &str) -> String.
  - codex_additional_context(sections: &[String]) and acp_prompt_with_instructions(prompt: &str, sections: &[String], already_delivered: bool).
- MCP tool catalog exposed at /mcp (all 4 tools return JSON text content and set isError true on rejection):
  - e_capabilities: empty object -> parent_agent, max_active_tasks, active_tasks, targets (agent, available, optional reason, mode, sandbox, network_access, approval_ceiling, max_prompt_bytes), unavailable_agents.
  - e_delegate: agent ("codex" or "pi") and prompt (1..=16384 UTF-8 bytes) -> task_id, agent, status "running", next.
  - e_task_status: task_id (32 lowercase hex chars) -> task_id, agent, status, delivery_state, result, error, and next when non-terminal.
  - e_task_cancel: task_id (32 lowercase hex chars) -> task_id, status "cancellation_requested", next (or terminal status without next).
- SQLite schema remains at v5; no migration required.

## 4. Algorithms and rules

1. Parent ownership and authentication:
   - One loopback Bridge per attached parent binding epoch (127.0.0.1:0 + fresh 256-bit token). Stopping or switching the parent aborts the previous bridge immediately so stale sessions or tools cannot act on a new binding.
   - /mcp calls bind to the bridge's owning parent binding and epoch; mutating calls (e_delegate, e_task_status, e_task_cancel) require an active parent run and derive idempotent task IDs from (bridge_token, parent_run_id, request_call_id).
   - e_capabilities is read-only and idempotent; it inspects native launch availability for Codex and Pi, checks active count against cap 3, and always reports antigravity and dsh as unavailable with honest reasons.
2. Depth=1 and zero escalation:
   - Every child launch sets host_tools empty, host_mcp None, system_guidance empty, continuation None, and LaunchPolicy::ConstrainedChild with ReadOnly and ApprovalCeiling::Never.
   - e-codex and e-pi independently reject any ConstrainedChild launch that carries host_mcp, system_guidance, host_tools, continuation, or broadened sandbox/approval parameters.
3. Result delivery to Codex and Antigravity parents:
   - Child terminal outcome is committed to SQLite first (delivery_state Pending).
   - Once the parent binding is ready and idle (not mid-turn, not awaiting user approval, not switching), e-agent transitions Pending -> Delivered and submits one correlated AgentRequest::Input containing the bounded untrusted child result payload.
   - Upon confirmed parent turn settlement for that correlated operation, e-agent transitions Delivered -> Consumed and lifts the /agent switch barrier.
   - If dispatch fails or the parent disconnects before confirmation, delivery becomes Unreconciled without automatic replay; users inspect /tasks and may run /tasks dismiss.
4. Pi prompt injection:
   - e-pi writes parent system_guidance sections to a private file inside the per-process companion directory and passes --append-system-prompt to Pi.
   - subagents.mjs contains zero cross-agent prompt guidance and keeps only native spawn_agent guidance (when enabled) plus thin forwarding for e_capabilities, e_delegate, e_task_status, and e_task_cancel.

## 5. Fixed decisions and discretion

Fixed decisions:
- Approach A: neutral guidance in e-runtime, Pi --append-system-prompt, thin tool shim in subagents.mjs, unified authenticated Streamable HTTP MCP endpoint.
- Ship bidirectional Pi <-> Codex read-only (Never) delegation plus Antigravity (ACP parent, fixture-verified) -> Pi or Codex.
- Keep Antigravity rejected as a constrained child target by default until real agy confinement is verified.
- Keep guidance copy in English; keep every section <= 4,000 UTF-8 bytes; zero new Cargo dependencies; keep all Doco changes active; never edit root README.md or run paid live model calls.

Local discretion:
- Internal helper split inside e-agent delegation modules and e-pi constrained child runner.
- Supporting /delegate pi and /delegate codex symmetrically from attached Pi, Codex, and Antigravity parents.
- Exact fixture file layout for Wave 5 bidirectional ConPTY verification.

## 6. Verification and documentation impact

Verification gates (offline locked):
- Format and lint: cargo fmt --all --check and cargo clippy --offline --locked --workspace --all-targets.
- Architecture and packaging: e-dsh architecture (11/11), e-pi architecture (2/2), and verify-crate-packages.mjs (7/7 crates).
- Crate suites: e-runtime, e-pi --lib, e-codex --test native, e-antigravity --test native, e-tui --lib, e-agent --bin eagent, and node --check on subagents.mjs.
- Windows ConPTY end-to-end drivers: wave3-conpty.py, wave4-conpty.py, and new wave5-multidelegation-conpty.py covering:
  1. Pi -> Codex (verifying --append-system-prompt content, e_capabilities, next field, child envelope, zero cross-agent prompt logic in subagents.mjs).
  2. Codex -> Pi (verifying mcp_servers.e-agent on thread/start, additionalContext <= 4,000 bytes on turn/start, MCP initialize/tools/list/tools/call, Pi child flags and zero bridge env vars, confirmed delivery to Codex -> Consumed, /agent switch barrier hold and release).
  3. Antigravity ACP fixture -> Pi and Codex (verifying mcpServers on session/new, both _meta.antigravity.systemPrompt.append and fallback prompt wrapping while keeping leading-slash commands intact, MCP delegation to Pi and Codex, and honest refusal of antigravity as child target).
- Mechanical Doco check on all active changes including e-agent-multi-delegation.

Current documentation impact:
- Update [architecture](../../../../architecture.md), [runtime and adapters](../../../../specs/runtime-and-adapters.md), and [interaction and sessions](../../../../specs/interaction-and-sessions.md) for delivered unified MCP bridge, native prompt guidance channels, e_capabilities, next, and bidirectional delegation boundaries. Do not touch root README.md.
