# e-agent-multi-delegation

## Purpose

Unify cross-agent orchestration guidance across runtimes and expand application-owned read-only delegation from Pi-only to bidirectional Pi <-> Codex plus ACP-parent Antigravity -> Pi or Codex through one authenticated local MCP endpoint.

## Scope and acceptance

- Depends on doco:e-agent-delegation, doco:e-agent-runtime, doco:e-agent-codex, and doco:e-agent-antigravity.
- Define one neutral orchestration guidance source in e-runtime: sectioned instructions (each section strictly <= 4,000 UTF-8 bytes), dynamic running-task next anti-polling guidance, and a constrained-child prompt envelope.
- Remove all cross-agent orchestration prompt logic from e-pi subagents.mjs; inject Pi's orchestration prompt from Rust via Pi's native --append-system-prompt option while keeping subagents.mjs as a thin tool-forwarding shim for e_capabilities, e_delegate, e_task_status, and e_task_cancel.
- Upgrade the loopback application bridge in e-agent to expose a standard authenticated Streamable HTTP MCP endpoint at path /mcp (initialize, notifications/initialized, tools/list, tools/call) alongside the existing authenticated Pi shim route, with zero new Cargo dependencies.
- Add e_capabilities reporting available delegation targets, read-only/zero-network/never-approval limits, and active capacity, and attach next to non-terminal e_delegate, e_task_status, and e_task_cancel responses.
- Implement LaunchPolicy::ConstrainedChild (ReadOnly sandbox, ApprovalCeiling::Never, zero extensions/MCP/shell/write tools, zero bridge credentials) in e-pi so eagent can spawn read-only Pi children (Codex -> Pi, Antigravity -> Pi).
- Enable attached Codex and Antigravity parents to call eagent's authenticated MCP endpoint and receive orchestration guidance through their native channels:
  - Codex: mcp_servers.e-agent in thread/start and thread/resume config, and sectioned additionalContext in turn/start (never attached to constrained children).
  - Antigravity (ACP): mcpServers in session/new, and _meta.antigravity.systemPrompt.append when advertised by initialize, falling back to wrapping the first non-slash prompt when unsupported (never attached to constrained children).
- Deliver settled child outcomes back to attached Pi, Codex, and Antigravity parents with confirmed receipt before marking Consumed, preserving the /agent switch barrier, global active cap (3), depth=1 isolation, and restart-without-replay.
- Keep Antigravity rejected as a constrained child target by default (LaunchPolicy::ConstrainedChild refused in e-antigravity and reported unavailable in e_capabilities) until real agy confinement is verified on a host with agy installed.
- Verify with offline locked builds, e-dsh (11/11) and e-pi (2/2) architecture checks, crate unit/native suites, and Windows ConPTY end-to-end tests covering Pi <-> Codex bidirectional delegation and ACP-fixture Antigravity -> Pi or Codex. Do not modify root README.md, user credentials, or run paid live model calls.

## Result

Pending — created on feat/e-agent at commit 911feff; awaiting implementation and independent verification.
