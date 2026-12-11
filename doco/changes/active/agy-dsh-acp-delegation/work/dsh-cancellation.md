# DSH ACP cancellation mismatch

## Assumption

The approved design waits for the original `session/prompt` reply after `session/cancel`. For a prompt that starts native descendants, the correlated `cancelled` result must not be used to release normal dispatch unless the owned descendants have also settled.

## Observed in DSH 0.2.2-rc.5

The [standalone probe](../../../../../tools/probe-dsh-acp.py) used a temporary workspace and `DSH_HOME` with a loopback Messages fixture. It selected the one-time permission option only for the fixture's native `subagent` call. No live model, user profile, or e-server adapter was used.

The base probe verified consecutive prompts, overlap rejection, ordinary cancellation and recovery, a successful parent prompt waiting on the native child, and process death without a terminal response. It also received `cancelled` while its child model handler was blocked. That observation alone did not prove the child had stopped.

After receiving the exact `cancelled` reply, the additional check released the blocked child handler without sending another prompt or closing the session. DSH then emitted an `agent_message_chunk` (`reply probe-child`) for the **same parent ACP session**. The check failed as intended. A matched cancelled reply proves foreground cancellation but does not fence descendant-triggered output. In the installed `@deepseek-ai/dsh-acp/src/session.ts`, `cancelPrompt` waits for the root's idle and drains its current output tail; `settleAfterQuiescence` skips waiting for tree work on cancellation. This differs from natural completion.

```powershell
$launcher = Join-Path (npm root -g) '@deepseek-ai/dsh/lib/bin.js'
python tools/probe-dsh-acp.py $launcher
python tools/probe-dsh-acp.py $launcher --check-cancel-descendant-settlement
```

## Approved revision and pending qualification

The design owner approved the bounded alternative for DSH 0.2.2-rc.5: isolate the old binding after cancellation, with no reuse, dispatch, result delivery, replay or retry. Foreground `cancelled` proves neither descendant termination nor child success. A separately verified teardown fence covering the old session and its descendants is required before fresh activation. `session/close`, transport EOF and silence do not by themselves establish that fence. Natural settlement and approvals are unchanged.

### Native teardown preflight: session-scoped stdio MCP descendant

Windows, installed DSH 0.2.2-rc.5, Node 25.8.0, Python 3.11.15. From the repository root in Bash:

```bash
timeout 55s python -u tools/probe-dsh-acp.py "$(npm root -g | tr -d '\r')\@deepseek-ai\dsh\lib\bin.js" --check-close-mcp-descendant
```

The probe created one isolated ACP session, registered a local stdio MCP fixture that spawned a helper, and blocked the only prompt on the loopback model. It opened the helper's Windows process handle before cancellation and checked that same handle after the matching `cancelled` reply, after `session/close` returned `{}`, and after closing stdin and waiting for DSH to exit with code 0. The helper (PID 2732) was live at all three checkpoints (`WAIT_TIMEOUT` on a zero-time wait). The probe exited 1 on the intended assertion; fixture cleanup released the helper after measurement. No further prompt or replacement session was sent.

This is a counterexample to both close alone and close followed by a clean launcher exit as descendant-inclusive fences. It tracks one real local descendant, not the whole tree; it does not test forced process-tree containment, the e-server adapter, other platforms, or live providers. It does not evaluate how long the helper would survive without fixture cleanup.

### Qualified Windows Job Object fence

Windows, installed DSH 0.2.2-rc.5, Node 25.8.0, Python 3.11.15. The test launched the installed DSH package with `--profile acp` through the server's actual `OwnedProcess`, assigned to its Job Object while suspended. It opened handles for the launcher and the session-scoped stdio MCP helper and verified both were in the same job and still live after the matching `cancelled` response. It held stdin and a duplicate job handle open during explicit teardown, so stdin EOF and kill-on-last-handle-close could not explain the result.

```bash
E_TEST_DSH_LAUNCHER="$(npm root -g | tr -d '\r')\@deepseek-ai\dsh\lib\bin.js" \
  cargo test -p e-server --lib dsh_cancellation_empties_job_with_live_stdio_mcp_helper -- --ignored --nocapture
```

Observed: `DSH PID 35200, helper PID 9616; matched cancelled; ActiveProcesses 9 -> 0; launcher wait=0, helper wait=0` (both `WAIT_OBJECT_0`). The test passed (1 passed; 0 failed). This qualifies the Windows fence for the tested descendant scenario, not other platforms or live delegation.

### Native one-time approval preflight

`python -u tools/probe-dsh-acp.py <installed lib/bin.js> --check-approval-context` passed under an isolated `workspace-write` permission mode. The request for `toolu_probe_approval` contained only that tool ID, but the earlier same-session `tool_call` supplied `title: pwsh` and the exact command, working directory, description, requested scope and justification. The request offered `allow_once` and `reject_once`. The probe selected `reject_once` and received `end_turn`; it did not grant access.
