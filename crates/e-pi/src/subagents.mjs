import { spawn, execFile } from "node:child_process";
import { randomUUID } from "node:crypto";
import { readFileSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { basename, join } from "node:path";

const TOOL = "spawn_agent";
const ALIAS_TOOL = "resolve_model_alias";
const GUIDANCE = `Use ${TOOL} for independent tasks. Include the context the child needs; its result returns automatically.
If the user names a model letter, call ${ALIAS_TOOL} and pass the returned provider/model to ${TOOL}. Use the user's requested thinking level, then the saved default; otherwise choose a level for the task and pass it explicitly.`;
const MAX_ACTIVE = 3;
const SLOTS = 6;
const SETTLED_DISPLAY_MS = 5000;
const MAX_BYTES = 32 * 1024;
const LIMIT_MS = 15 * 60 * 1000;
const THINKING_LEVELS = ["off", "minimal", "low", "medium", "high", "xhigh", "max"];
const parameters = {
  type: "object", additionalProperties: false, required: ["label", "task"], properties: {
    label: { type: "string", description: "One short work word, e.g. Search or Build", maxLength: 20 },
    task: { type: "string", description: "Self-contained task. The child does not share this conversation." },
    model: { type: "string", description: "Exact provider/model-id, or a model ID on the parent's provider. Defaults to the parent model." },
    thinking: { type: "string", enum: THINKING_LEVELS, description: "Child thinking level. Defaults to the parent's level; Pi clamps it to the selected model's capabilities." },
  },
};

function childModel(ctx, requested) {
  if (requested === undefined) {
    if (!ctx.model) throw new Error("No parent model is selected.");
    return ctx.model;
  }
  const available = ctx.modelRegistry.getAvailable();
  const model = available.find((m) => `${m.provider}/${m.id}` === requested)
    ?? available.find((m) => m.provider === ctx.model?.provider && m.id === requested);
  if (!model) throw new Error("Unknown or unavailable child model. Use an exact provider/model-id from pi --list-models.");
  return model;
}

function launch(root, pi, ctx, task, model, thinking) {
  // RPC entry points are not necessarily CLI entry points. Use this exact
  // installation's declared binary rather than resolving a second pi on PATH.
  const args = [];
  if (/^(node|bun)(\.exe)?$/i.test(basename(process.execPath))) {
    const bin = JSON.parse(readFileSync(join(root, "package.json"), "utf8")).bin;
    args.push(join(root, typeof bin === "string" ? bin : bin.pi));
  }
  const builtins = new Set(["read", "edit", "write", "bash", "powershell", "ls", "find", "grep"]);
  const tools = pi.getActiveTools().filter((name) => builtins.has(name));
  args.push("--print", "--mode", "text", "--no-session", "--provider", model.provider,
    "--model", model.id, "--thinking", thinking,
    ctx.isProjectTrusted() ? "--approve" : "--no-approve", ...(tools.length ? ["--tools", tools.join(",")] : ["--no-tools"]));
  const child = spawn(process.execPath, args, { cwd: ctx.cwd, windowsHide: true, stdio: ["pipe", "pipe", "ignore"] });
  const buffer = Buffer.alloc(MAX_BYTES);
  let used = 0, truncated = false, stopped = false, timedOut = false, inputError = false;
  child.stdout.on("data", (chunk) => {
    const copied = chunk.copy(buffer, used);
    used += copied;
    truncated ||= copied < chunk.length;
  });
  let force;
  const stop = () => {
    if (stopped || !child.pid || child.exitCode !== null || child.signalCode !== null) return;
    stopped = true;
    if (process.platform === "win32") {
      execFile("taskkill.exe", ["/PID", `${child.pid}`, "/T", "/F"], { windowsHide: true, timeout: 3000 }, () => {});
    } else child.kill("SIGTERM"); // Pi disposes its own tracked shell children.
    force = setTimeout(() => child.kill("SIGKILL"), 3500);
  };
  child.stdin.on("error", () => { inputError = true; stop(); });
  child.stdin.end(`Delegated task:\n${task}`);
  const deadline = setTimeout(() => { timedOut = true; stop(); }, LIMIT_MS);
  const result = new Promise((resolve) => {
    child.once("error", () => resolve({ status: "failed", text: "Could not launch Pi." }));
    child.once("close", (code) => {
      const text = buffer.toString("utf8", 0, used).trim();
      resolve(code === 0 && text && !inputError && !timedOut
        ? { status: "done", text: text + (truncated ? "\n[Result truncated]" : "") }
        : { status: "failed", text: timedOut ? "Child timed out." : `Child returned no usable answer (exit ${code ?? "signal"}).` });
    });
  }).finally(() => { clearTimeout(deadline); clearTimeout(force); });
  return { stop, result };
}

export function createDelegation(pi, publish, root) {
  let enabled = false, registered = false;
  const tasks = new Map();
  const running = () => [...tasks.values()].filter((t) => t.status === "running");
  const remove = (entry) => {
    clearTimeout(entry.expiry);
    tasks.delete(entry.id);
  };
  const retire = async () => {
    const pending = running().flatMap((entry) => entry.child ? [entry.child] : []);
    for (const entry of tasks.values()) remove(entry); // Fence callbacks before signalling processes.
    for (const child of pending) child.stop();
    await Promise.allSettled(pending.map((child) => child.result));
  };
  pi.on("message_start", (event, ctx) => {
    if (event.message.role !== "user") return;
    let changed = false;
    for (const t of tasks.values()) if (t.status !== "running") { remove(t); changed = true; }
    if (changed) publish(ctx);
  });
  pi.on("agent_end", (event, ctx) => {
    let changed = false;
    for (const message of event.messages ?? []) {
      if (message.customType !== "pie-subagent-result") continue;
      const entry = tasks.get(message.details?.id);
      if (entry?.status !== "running" || !entry.resultStatus) continue;
      entry.status = entry.resultStatus;
      entry.expiry = setTimeout(() => {
        if (tasks.get(entry.id) !== entry) return;
        remove(entry);
        publish(ctx);
      }, SETTLED_DISPLAY_MS).unref();
      changed = true;
    }
    if (changed) publish(ctx);
  });
  pi.on("before_agent_start", (event) => {
    if (enabled) return { systemPrompt: `${event.systemPrompt}\n\n${GUIDANCE}` };
  });
  const lookup = {
    name: ALIAS_TOOL, label: "Resolve model alias",
    description: "Look up a frontend model letter and its saved default thinking level.",
    parameters: {
      type: "object", additionalProperties: false, required: ["letter"],
      properties: { letter: { type: "string", pattern: "^[a-z]$" } },
    },
    async execute(_call, { letter }, signal, _update, ctx) {
      if (!enabled || signal?.aborted) throw new Error("Delegation is disabled or interrupted.");
      const path = process.env.PIE_MODEL_ALIASES_FILE;
      if (!path) throw new Error("Model aliases are unavailable.");
      const aliases = JSON.parse(await readFile(path, { encoding: "utf8", signal }));
      const alias = aliases.find((entry) => entry.letter === letter);
      if (!alias) throw new Error(`No model is marked '${letter}'.`);
      const model = `${alias.provider}/${alias.model}`;
      if (!ctx.modelRegistry.getAvailable().some((m) => m.provider === alias.provider && m.id === alias.model)) {
        throw new Error(`The model marked '${letter}' (${model}) is unavailable.`);
      }
      return { content: [{ type: "text", text: JSON.stringify({ model, thinking: alias.thinking }) }] };
    },
  };
  const definition = {
    name: TOOL, label: "Delegate", parameters,
    description: "Delegate an independent task to a background Pi agent in the same workspace. Returns an ID immediately. The result arrives automatically; do not poll or assign conflicting writes.",
    async execute(_call, { label, task, model, thinking }, signal, _update, ctx) {
      if (!enabled || signal?.aborted) throw new Error("Delegation is disabled or interrupted.");
      if (typeof label !== "string" || !/^[\p{L}][\p{L}\p{N}]{0,19}$/u.test(label) || typeof task !== "string" || !task.trim() || Buffer.byteLength(task) > MAX_BYTES)
        throw new Error("Supply a one-word label (up to 20 characters) and a nonempty task up to 32 KiB.");
      if (running().length >= MAX_ACTIVE) throw new Error("Three child agents are already working.");
      const selected = childModel(ctx, model);
      if (thinking !== undefined && !THINKING_LEVELS.includes(thinking))
        throw new Error(`Child thinking level must be one of: ${THINKING_LEVELS.join(", ")}.`);
      if (tasks.size === SLOTS) remove([...tasks.values()].find((t) => t.status !== "running"));
      let slot = 0;
      while ([...tasks.values()].some((t) => t.slot === slot)) slot++;
      const owner = ctx.sessionManager.getSessionId();
      const id = randomUUID();
      const child = launch(root, pi, ctx, task, selected, thinking ?? pi.getThinkingLevel());
      const entry = { id, label, slot, status: "running", child };
      tasks.set(id, entry);
      publish(ctx);
      const isCurrent = () => enabled && tasks.get(id) === entry && ctx.sessionManager.getSessionId() === owner;
      void child.result.then(({ status, text }) => {
        if (!isCurrent()) return;
        entry.resultStatus = status;
        delete entry.child;
        pi.sendMessage({ customType: "pie-subagent-result", display: false,
          content: `Child ${label} (${id}) ${status}:\n${text}`, details: { id, label, status } },
        { deliverAs: "followUp", triggerTurn: true });
      }).catch(() => ctx.ui.notify("Could not deliver the child result.", "error"));
      return { content: [{ type: "text", text: `Started ${label}: ${id}. Its result will arrive automatically.` }], details: { id } };
    },
  };
  const definitions = [definition, lookup];
  const names = definitions.map((tool) => tool.name);
  return {
    get enabled() { return enabled; },
    entries: () => [...tasks.values()].map(({ slot, label, status }) => ({ slot, label, status })),
    enable() {
      if (enabled) return;
      const conflict = !registered && pi.getAllTools().find((tool) => names.includes(tool.name));
      if (conflict) throw new Error(`${conflict.name} is already registered.`);
      for (const tool of definitions) pi.registerTool({ ...tool, exposure: "direct" });
      const active = pi.getActiveTools();
      const missing = names.filter((name) => !active.includes(name));
      if (missing.length) pi.setActiveTools([...active, ...missing]);
      registered = enabled = true;
    },
    async disable(ctx) {
      enabled = false;
      const cleaned = retire();
      try {
        for (const tool of definitions) pi.registerTool({ ...tool, exposure: "hidden" });
        pi.setActiveTools(pi.getActiveTools().filter((name) => !names.includes(name)));
      } finally {
        publish(ctx);
        await cleaned;
      }
    },
    shutdown() { enabled = false; return retire(); },
  };
}
