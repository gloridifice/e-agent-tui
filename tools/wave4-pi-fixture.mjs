// Scripted Pi JSONL boundary. Loads the installed companion, without a model or native tools.
import assert from "node:assert/strict";
import { appendFileSync, existsSync, writeFileSync } from "node:fs";
import { createInterface } from "node:readline";
import { request } from "node:http";
import { dirname, join } from "node:path";
import { pathToFileURL } from "node:url";
import { setTimeout as sleep } from "node:timers/promises";

const args = process.argv.slice(2);
const sessionId = "pi-fixture-id";
const sessionFile = args.includes("--session") ? args[args.indexOf("--session") + 1]
  : join(args[args.indexOf("--session-dir") + 1], "pi-fixture.jsonl");
const emit = (data) => process.stdout.write(`${JSON.stringify(data)}\n`);
const log = (data) => appendFileSync(process.env.WAVE3_WIRE, `${JSON.stringify({ backend: "pi", data })}\n`);
const url = process.env.PIE_APP_BRIDGE_URL, token = process.env.PIE_APP_BRIDGE_TOKEN;
assert.match(url, /^http:\/\/127\.0\.0\.1:/);
assert.match(token, /^[a-f0-9]{64}$/);
const nativeAsset = args.find((arg) => arg.endsWith("pie-auth-companion.mjs"));
assert(nativeAsset, "Missing materialized Pi extension");
const { createDelegation } = await import(pathToFileURL(join(dirname(nativeAsset), "pie-subagents.mjs")));
assert(!process.env.PIE_APP_BRIDGE_URL && !process.env.PIE_APP_BRIDGE_TOKEN);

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
log({ start: true });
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
        const args = { agent: "codex", prompt: "await-release-tool" };
        const task = await invoke("e_delegate", "delegate-fixture", args);
        assert.equal(task.status, "running");
        assert.equal((await invoke("e_delegate", "delegate-fixture", args)).task_id, task.task_id);
        await until(async () => (await invoke("e_task_status", "status-fixture", { task_id: task.task_id })).status === "running");
        log({ bridge_running: task.task_id });
      } else if (msg.message.startsWith("bridge cancel ")) {
        const task_id = msg.message.split(" ")[2];
        const result = await invoke("e_task_cancel", "cancel-fixture", { task_id });
        assert.equal(result.status, "cancellation_requested");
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
