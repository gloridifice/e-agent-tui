// Scripted Pi JSONL boundary. Loads the installed companion, without a model or native tools.
import assert from "node:assert/strict";
import { appendFileSync, existsSync, readFileSync, writeFileSync } from "node:fs";
import { createInterface } from "node:readline";
import { request } from "node:http";
import { dirname, join } from "node:path";
import { pathToFileURL } from "node:url";
import { setTimeout as sleep } from "node:timers/promises";

const args = process.argv.slice(2);
const sessionId = "pi-fixture-id";
const emit = (data) => process.stdout.write(`${JSON.stringify(data)}\n`);
const log = (data, backend = "pi") => appendFileSync(process.env.WAVE3_WIRE, `${JSON.stringify({ backend, data })}\n`);
if (args.includes("--no-session")) {
  await constrainedChild();
  process.exit(0);
}
const sessionFile = args.includes("--session") ? args[args.indexOf("--session") + 1]
  : join(args[args.indexOf("--session-dir") + 1], "pi-fixture.jsonl");
const url = process.env.EAGENT_APP_BRIDGE_URL, token = process.env.EAGENT_APP_BRIDGE_TOKEN;
assert.match(url, /^http:\/\/127\.0\.0\.1:/);
assert.match(token, /^[a-f0-9]{64}$/);
const nativeAsset = args.find((arg) => arg.endsWith("pie-auth-companion.mjs"));
assert(nativeAsset, "Missing materialized Pi extension");
const appendPrompt = args.indexOf("--append-system-prompt");
assert(appendPrompt >= 0, "Missing Rust orchestration prompt");
const guidance = readFileSync(args[appendPrompt + 1], "utf8");
assert.match(guidance, /spawn_agent/);
assert.match(guidance, /e_capabilities/);
assert.match(guidance, /Never poll e_task_status/);
const { createDelegation } = await import(pathToFileURL(join(dirname(nativeAsset), "pie-subagents.mjs")));
assert(!process.env.EAGENT_APP_BRIDGE_URL && !process.env.EAGENT_APP_BRIDGE_TOKEN);

const model = { id: "pi-model", name: "Pi Fixture Model", provider: "pi-fixture", contextWindow: 65536 };
let turn = 0, busy = false;
const ctx = { sessionManager: { getSessionId: () => sessionId, getSessionFile: () => sessionFile }, isIdle: () => !busy,
  ui: { notify: (message) => log({ notify: message }) } };
const tools = new Map(), handlers = new Map();
let active = [];
const fire = (name, event) => { for (const handler of handlers.get(name) ?? []) handler(event, ctx); };
const finish = (text) => {
  const message = { role: "assistant", stopReason: "stop", content: [{ type: "text", text }] };
  emit({ type: "message_end", message });
  emit({ type: "turn_end", message });
};
const until = async (check) => {
  const deadline = Date.now() + 15000;
  for (;;) {
    const result = await check();
    if (result) return result;
    assert(Date.now() < deadline, "Fixture gate timed out");
    await sleep(30);
  }
};
const pi = {
  on(name, handler) { handlers.set(name, [...(handlers.get(name) ?? []), handler]); },
  registerTool(tool) { tools.set(tool.name, tool); },
  getAllTools: () => [...tools.values()],
  getActiveTools: () => active,
  setActiveTools(names) { active = names; },
  sendMessage(message, options) {
    assert.deepEqual(options, { deliverAs: "followUp", triggerTurn: true });
    log({ offered: message.content, task_id: message.details.task_id });
    void (async () => {
      if (existsSync("hold-receipt")) {
        const wrongReceipt = `${message.details.receipt[0] === "0" ? "1" : "0"}${message.details.receipt.slice(1)}`;
        const code = await bridgeStatus(token, sessionFile, { action: "receipt", task_id: message.details.task_id, receipt: wrongReceipt });
        assert.equal(code, 409);
        log({ refused_receipt: message.details.task_id });
      }
      await until(() => !existsSync("hold-receipt") && !busy);
      busy = true;
      emit({ type: "agent_start" });
      emit({ type: "turn_start" });
      if (existsSync("hold-result-turn")) {
        emit({ type: "message_update", assistantMessageEvent: { type: "text_delta", delta: "Pi fixture result run held" } });
        await until(() => !existsSync("hold-result-turn"));
      }
      finish("Pi fixture received application task");
      fire("agent_end", { messages: [message] });
      emit({ type: "agent_settled" });
      busy = false;
    })().catch((error) => { console.error(error); process.exit(1); });
  },
};
const native = createDelegation(pi, () => {}, ".");
native.enable();
assert(tools.has("spawn_agent"));
const promptOptions = { sections: {} };
fire("before_agent_start", { systemPromptOptions: promptOptions });
assert.deepEqual(Object.keys(promptOptions.sections), ["pie_native_subagents"]);
assert.doesNotMatch(promptOptions.sections.pie_native_subagents, /e_(capabilities|delegate|task_status|task_cancel)|e_delegated_child/);
log({ start: true, appendedGuidance: true });
fire("session_start", {});
const invoke = async (name, id, args) => JSON.parse((await tools.get(name).execute(id, args, undefined, undefined, ctx)).content[0].text);
const bridgeStatus = (supplied, owner, call = { action: "status", task_id: "0".repeat(32) }) => new Promise((resolve, reject) => {
  const body = JSON.stringify({ session_id: owner, ...call });
  const headers = { "Content-Length": Buffer.byteLength(body) };
  if (supplied) headers.Authorization = `Bearer ${supplied}`;
  const req = request(url, { method: "POST", agent: false, headers, signal: AbortSignal.timeout(5000) },
    (res) => { res.resume(); res.once("end", () => resolve(res.statusCode)); });
  req.once("error", reject);
  req.end(body);
});
const mcp = (packet, credential = token) => new Promise((resolve, reject) => {
  const body = typeof packet === "string" ? packet : JSON.stringify({ jsonrpc: "2.0", ...packet });
  const headers = { "Content-Type": "application/json", "Content-Length": Buffer.byteLength(body) };
  if (credential) headers.Authorization = `Bearer ${credential}`;
  const req = request(new URL("/mcp", url), { method: "POST", agent: false, headers, signal: AbortSignal.timeout(5000) }, (res) => {
    let text = "";
    res.setEncoding("utf8").on("data", (chunk) => text += chunk);
    res.on("end", () => resolve({ status: res.statusCode, body: text ? JSON.parse(text) : undefined }));
    res.on("error", reject);
  });
  req.on("error", reject);
  req.end(body);
});
const mcpTool = async (id, name, args) => {
  const { status, body } = await mcp({ id, method: "tools/call", params: { name, arguments: args } });
  assert.equal(status, 200);
  assert.equal(body.id, id);
  assert.equal(body.result.content[0].type, "text");
  return body.result;
};

for await (const line of createInterface({ input: process.stdin })) {
  const msg = JSON.parse(line);
  log(msg);
  const reply = (data = {}) => emit({ id: msg.id, type: "response", command: msg.type, success: true, data });
  switch (msg.type) {
    case "get_state": reply({ sessionId, sessionFile, isStreaming: busy, model, thinkingLevel: "off" }); break;
    case "get_messages": reply({ messages: [] }); break;
    case "get_commands": reply({ commands: [] }); break;
    case "get_available_models": reply({ models: [model] }); break;
    case "get_session_stats": reply({ sessionId, cost: 0 }); break;
    case "prompt": {
      if (!existsSync(sessionFile)) {
        writeFileSync(sessionFile, `${JSON.stringify({ type: "session", version: 3, id: sessionId, cwd: process.cwd() })}\n`);
      }
      busy = true;
      reply({ disposition: "started" });
      emit({ type: "agent_start" });
      emit({ type: "message_end", message: { role: "user", content: [{ type: "text", text: msg.message }] } });
      emit({ type: "turn_start" });
      if (msg.message === "bridge delegate") {
        const codes = await Promise.all([bridgeStatus(null, sessionFile), bridgeStatus("wrong", sessionFile), bridgeStatus(token, "retired-session")]);
        assert.deepEqual(codes, [401, 401, 403]);
        log({ auth_rejections: codes });
        const caps = await invoke("e_capabilities", "caps-fixture", {});
        assert.equal(caps.parent_agent, "pi");
        assert.equal(caps.max_active_tasks, 3);
        assert.equal(caps.active_tasks, 0);
        assert.deepEqual(caps.targets.map(({ agent, available }) => [agent, available]), [["codex", true], ["pi", true]]);
        const args = { agent: "codex", prompt: "await-release-tool" };
        const task = await invoke("e_delegate", "delegate-fixture", args);
        assert.equal(task.status, "running");
        assert.match(task.next, /Do not wait on it or poll e_task_status/);
        assert.equal((await invoke("e_delegate", "delegate-fixture", args)).task_id, task.task_id);
        await until(async () => {
          const status = await invoke("e_task_status", "status-fixture", { task_id: task.task_id });
          assert.match(status.next, /Continue independent work/);
          return status.status === "running";
        });
        log({ bridge_running: task.task_id });
      } else if (msg.message === "mcp delegate pi") {
        for (const invalid of [null, "wrong"]) assert.equal((await mcp("{", invalid)).status, 401);
        const init = await mcp({ id: 1, method: "initialize" });
        assert.equal(init.body.result.protocolVersion, "2025-03-26");
        assert.deepEqual(await mcp({ method: "notifications/initialized" }), { status: 202, body: undefined });
        const list = await mcp({ id: 2, method: "tools/list" });
        const definitions = list.body.result.tools;
        assert.deepEqual(definitions.map(({ name }) => name), ["e_capabilities", "e_delegate", "e_task_status", "e_task_cancel"]);
        assert.deepEqual(definitions[1].inputSchema.properties.agent.enum, ["codex", "pi"]);
        const invalid = await mcpTool(3, "e_capabilities", { unknown: true });
        assert(invalid.isError);
        const childArgs = { agent: "pi", prompt: "held Pi brief" };
        const task = await until(async () => {
          const result = await mcpTool("pi-delegate", "e_delegate", childArgs);
          if (result.isError && result.content[0].text === "Application tools require an active parent run") return;
          assert(!result.isError, result.content[0].text);
          return JSON.parse(result.content[0].text);
        });
        assert.match(task.next, /Do not wait on it or poll e_task_status/);
        const retry = JSON.parse((await mcpTool("pi-delegate", "e_delegate", childArgs)).content[0].text);
        assert.equal(retry.task_id, task.task_id);
        const status = JSON.parse((await mcpTool(4, "e_task_status", { task_id: task.task_id })).content[0].text);
        assert.match(status.next, /Continue independent work/);
        await until(() => existsSync("pi-child-started"));
        const cancel = JSON.parse((await mcpTool(5, "e_task_cancel", { task_id: task.task_id })).content[0].text);
        assert.match(cancel.next, /Cancellation requested/);
        log({ mcp_cancelled: task.task_id });
      } else if (msg.message.startsWith("bridge cancel ")) {
        const task_id = msg.message.split(" ")[2];
        const result = await invoke("e_task_cancel", "cancel-fixture", { task_id });
        assert.equal(result.status, "cancellation_requested");
        assert.match(result.next, /Cancellation requested/);
        log({ bridge_cancel: task_id });
      }
      finish(`Pi fixture reply ${++turn}`);
      fire("agent_end", { messages: [] });
      emit({ type: "agent_settled" });
      busy = false;
      break;
    }
    default: reply();
  }
}
fire("session_shutdown", {});
await native.shutdown();

async function constrainedChild() {
  for (const flag of ["--no-session", "--no-approve", "--no-extensions", "--no-mcp", "--no-prompt-templates", "--no-themes", "--offline"]) assert(args.includes(flag));
  assert.deepEqual(args.slice(args.indexOf("--tools") + 1), ["read,grep,find,ls"]);
  for (const flag of ["--approve", "--extension", "--append-system-prompt", "--session", "--session-dir"]) assert(!args.includes(flag));
  for (const key of ["EAGENT_APP_BRIDGE_URL", "EAGENT_APP_BRIDGE_TOKEN", "EAGENT_MODEL_ALIASES_FILE"]) assert(!process.env[key]);
  let started = false;
  for await (const line of createInterface({ input: process.stdin })) {
    const msg = JSON.parse(line);
    const reply = (data = {}) => emit({ id: msg.id, type: "response", command: msg.type, success: true, data });
    switch (msg.type) {
      case "get_state": reply({ sessionId: "pi-constrained", isStreaming: false }); break;
      case "prompt": {
        assert(!started);
        started = true;
        assert.match(msg.message, /^<e_delegated_child>\n/);
        const brief = msg.message.split("\n<delegated_task>\n")[1]?.split("\n</delegated_task>")[0];
        assert(brief === "held Pi brief" || brief === "completed Pi brief");
        log({ child_prompt: brief }, "pi-child");
        reply({ disposition: "started" });
        emit({ type: "agent_start" });
        if (brief === "completed Pi brief") {
          const deadline = Date.now() + 15000;
          while (existsSync("hold-wave5-pi")) {
            assert(Date.now() < deadline, "Pi child completion gate timed out");
            await sleep(30);
          }
          const message = { role: "assistant", stopReason: "stop", content: [{ type: "text", text: "Pi child fixture reply" }] };
          emit({ type: "message_end", message });
          emit({ type: "agent_settled", aborted: false });
        } else {
          writeFileSync("pi-child-started", "");
        }
        break;
      }
      case "abort": {
        assert(started);
        reply();
        log({ child_abort: true }, "pi-child");
        const deadline = Date.now() + 15000;
        while (!existsSync("release-pi-interrupt")) {
          assert(Date.now() < deadline, "Pi child interrupt gate timed out");
          await sleep(30);
        }
        emit({ type: "agent_settled", aborted: true });
        break;
      }
      default: assert.fail(`Unexpected Pi child RPC: ${msg.type}`);
    }
  }
}
