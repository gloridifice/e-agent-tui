"""Windows ConPTY gate for application delegation, task storage and switch controls.

Uses scripted native workers, the materialized Pi companion and disposable homes.
"""
from contextlib import closing
import json
import os
from pathlib import Path
import runpy
import sqlite3
import tempfile
import uuid

wave3 = runpy.run_path(str(Path(__file__).with_name("wave3-conpty.py")))
ROOT, DEBUG, EXE = (wave3[key] for key in ("ROOT", "DEBUG", "EXE"))
run, eventually = wave3["run"], wave3["eventually"]


def main(root):
    fixture = root / "protocol-fixture.exe"
    deps = DEBUG / "deps"
    serde = max(deps.glob("libserde_json-*.rlib"), key=lambda path: path.stat().st_mtime)
    run("rustc", "--edition=2021", "-L", f"dependency={deps}", "--extern", f"serde_json={serde}",
        ROOT / "tools" / "wave3-fixture.rs", "-o", fixture)
    state, cwd, config = (root / name for name in ("state", "workspace", "config"))
    cwd.mkdir()
    config.mkdir()
    (config / "config.toml").write_text('language = "en"\n', encoding="utf-8")
    db_path, log = state / "history.sqlite3", root / "wire.jsonl"
    env = {"EAGENT_PI_EXECUTABLE": fixture, "EAGENT_CODEX_EXECUTABLE": fixture,
           "PI_CODING_AGENT_DIR": root / "pi-profile", "CODEX_HOME": root / "codex-profile",
           "DSH_HOME": root / "dsh-profile", "EAGENT_CONFIG_DIR": config, "WAVE3_WIRE": log}
    session = "eagent-wave4-" + uuid.uuid4().hex[:8]

    def tui(*args, **options):
        return run("tui-test", "--session", session, *args, **options)

    def open_app(*args):
        options = [item for key, value in env.items() for item in ("--env", f"{key}={value}")]
        tui("run", "--restart", "--cols", 148, "--rows", 48, "--cwd", cwd, *options,
            EXE, "--state-dir", state, *args)

    def expect(text):
        tui("expect", "text", text, "--timeout", 10000, "--no-strict")

    def command(text):
        tui("write", "\x1b[200~" + text + "\x1b[201~")
        tui("key", "press", "Enter")

    def close_app(kill=False):
        if kill:
            tui("kill")
        else:
            tui("key", "press", "Ctrl+q")
        tui("wait", "exit", "--timeout", 12000)
        tui("close", capture_output=True)

    def sql(statement, *params):
        with closing(sqlite3.connect(db_path)) as db, db:
            db.execute("PRAGMA foreign_keys = ON")
            return db.execute(statement, params).fetchall()

    def wire():
        return [json.loads(line) for line in log.read_bytes().split(b"\n")[:-1]] if log.exists() else []

    def starts():
        return [row["backend"] for row in wire() if row["data"].get("start")]

    def packets(backend, field, value):
        return [row["data"] for row in wire() if row["backend"] == backend and row["data"].get(field) == value]

    def inspect(*args):
        return [json.loads(line) for line in run(EXE, "--state-dir", state, "history", "tasks",
                                                 cid, *args, capture_output=True).stdout.splitlines()]

    def seed(child, delivery="Pending"):
        task = uuid.uuid4().hex
        sql("""INSERT INTO app_tasks (id, conversation, parent_binding, parent_epoch, target_agent,
               depth, child_state, delivery_state, prompt_summary, result_summary, created_unix_ms, updated_unix_ms)
               VALUES (?, ?, ?, 1, 'codex', 1, ?, ?, 'fixture brief', ?, 1, 1)""",
            task, cid, sql("SELECT active_binding FROM conversations WHERE id = ?", cid)[0][0],
            child, delivery, "fixture outcome" if child == "Completed" else None)
        return task

    def tasks():
        return {row["id"]: row for row in inspect()}

    try:
        open_app("--cwd", cwd)
        expect("Detached")
        command("migration baseline")
        expect("Pi fixture reply 1")
        eventually(lambda: sql("SELECT state FROM deliveries WHERE state = 4"))
        close_app()
        cid, = sql("SELECT id FROM conversations")[0]
        tables = ("conversations", "bindings", "runs", "records", "deliveries", "drafts")
        original_rows = [sql(f"SELECT * FROM {table}") for table in tables]
        with closing(sqlite3.connect(db_path)) as db:
            db.executescript("BEGIN; DROP TABLE app_tasks; PRAGMA user_version = 4; COMMIT;")
        original_bytes = db_path.read_bytes()
        assert not inspect(), "a v4 store has no task rows"
        assert db_path.read_bytes() == original_bytes, "inspection migrated or wrote the store"
        open_app("resume", cid)
        expect("Detached")
        assert sql("PRAGMA user_version") == [(5,)]
        assert [sql(f"SELECT * FROM {table}") for table in tables] == original_rows
        assert starts() == ["pi"]
        print("PASS: v4 task inspection is read-only; v5 migration preserves existing application rows", flush=True)

        command("attach to exercise switch guards")
        eventually(lambda: len(sql("SELECT state FROM deliveries WHERE state = 4")) == 2)
        running = seed("Running")
        command("/agent codex")
        expect("Unsettled application tasks or results block switching")
        assert starts() == ["pi", "pi"]
        sql("UPDATE app_tasks SET child_state = 'Completed', delivery_state = 'Delivered' WHERE id = ?", running)
        command("/agent codex")
        eventually(lambda: tui("text", capture_output=True).stdout.count(
            "Unsettled application tasks or results block switching") >= 2)
        assert starts() == ["pi", "pi"], "delivery without consumption must block"
        sql("UPDATE app_tasks SET delivery_state = 'Consumed' WHERE id = ?", running)
        (cwd / "candidate-holds").touch()
        command("/agent codex")
        expect("Preparing codex")
        eventually(lambda: starts() == ["pi", "pi", "codex"])
        queued = seed("Queued")
        (cwd / "release-candidate").touch()
        expect("Switch cancelled; source and draft retained")
        assert sql("SELECT agent_instance FROM bindings JOIN conversations ON bindings.id = active_binding") == [("pi",)]
        print("PASS: active work and unconsumed results block reservation; commit rechecks the ledger", flush=True)

        cancelling, pending, delivered = seed("Cancelling"), seed("Completed"), seed("Completed", "Delivered")
        active_at_exit = seed("Running")
        snapshots = tasks()
        assert snapshots[delivered]["delivery_state"] == "Delivered"
        assert snapshots[queued]["child_state"] == "Queued", "inspection must not reconcile a live owner"
        assert [row["id"] for row in inspect(queued)] == sorted(key for key in snapshots if key > queued)
        close_app(kill=True)
        before = starts()
        open_app("resume", cid)
        expect("Detached")
        recovered = tasks()
        for task in (queued, cancelling, active_at_exit):
            assert recovered[task]["child_state"] == "Uncertain"
            assert recovered[task]["delivery_state"] == "Unreconciled"
        for task in (pending, delivered):
            assert recovered[task]["child_state"] == "Completed"
            assert recovered[task]["delivery_state"] == "Unreconciled"
            assert recovered[task]["result_summary"] == "fixture outcome"
        assert recovered[running] == snapshots[running]
        expect("attach to exercise switch guards")
        tui("key", "press", "Ctrl+c")  # The first-send checkpoint survived abrupt exit.
        command("/tasks")
        expect("Application tasks (native Pi tasks are separate):")
        expect("Uncertain / Unreconciled")
        command("/agent codex")
        expect("Unsettled application tasks or results block switching")
        for task in (queued, cancelling, active_at_exit, pending, delivered):
            command(f"/tasks dismiss {task}")
            eventually(lambda: sql("SELECT dismissed_unix_ms FROM app_tasks WHERE id = ?", task)[0][0])
        assert tasks()[queued]["delivery_state"] == "Unreconciled", "dismissal is not consumption"
        command("/agent codex")
        expect("e·codex")
        command("/delegate pi unavailable-task")
        expect("Delegation needs an attached interactive Pi, Codex, or Antigravity parent")
        assert starts() == before, "recovery, dismissal, and detached selection must not launch workers"
        close_app()
        print("PASS: seeded interrupted work is not replayed; explicit dismissal releases the switch hold", flush=True)

        state, cwd, log = root / "live-state", root / "live-workspace", root / "live-wire.jsonl"
        db_path = state / "history.sqlite3"
        cwd.mkdir()
        env.update(WAVE3_WIRE=log, WAVE4_PI_JS=ROOT / "tools" / "wave4-pi-fixture.mjs")

        def row(brief):
            rows = sql("SELECT id, child_state, delivery_state, parent_run FROM app_tasks WHERE prompt_summary = ?", brief)
            return rows[0] if rows else None

        def task(brief):
            return eventually(lambda: row(brief))[0]

        def state_is(task_id, child, delivery=None):
            actual_child, actual_delivery = sql("SELECT child_state, delivery_state FROM app_tasks WHERE id = ?", task_id)[0]
            return actual_child == child and (delivery is None or actual_delivery == delivery)

        def turn_count():
            return len(packets("codex", "method", "turn/start"))

        def launch(brief):
            previous = turn_count()
            command(f"/delegate codex {brief}")
            eventually(lambda: turn_count() == previous + 1)
            return task(brief)

        open_app("--cwd", cwd)
        expect("Detached")
        command("/delegate codex detached")
        expect("Delegation needs an attached interactive Pi, Codex, or Antigravity parent")
        assert not starts()
        command("interactive parent")
        expect("Pi fixture reply 1")
        eventually(lambda: sql("SELECT state FROM deliveries WHERE state = 4"))
        cid, = sql("SELECT id FROM conversations")[0]
        command("/delegate antigravity not-qualified")
        expect("Antigravity child confinement is not qualified")
        assert starts() == ["pi"]
        live = launch("await-release-cli")
        expect(f"[App Task {live[:8]} · codex]")
        expect("pi-model")
        assert sql("SELECT count(*) FROM conversations") == [(1,)] and starts() == ["pi", "codex"]
        assert packets("codex", "constrained_env_ok", True)
        command("/agent codex")
        expect("Unsettled application tasks or results block switching")
        (cwd / "hold-receipt").touch()
        (cwd / "release-cli").touch()
        eventually(lambda: state_is(live, "Completed", "Delivered"))
        offered = eventually(lambda: [msg for msg in packets("pi", "task_id", live) if "offered" in msg])[0]
        payload = json.loads(offered["offered"].split("<e_task_result>\n")[1].split("\n</e_task_result>")[0])
        assert payload == {"task_id": live, "agent": "codex", "status": "Completed", "result": "Codex fixture reply 1", "error": None}
        assert tasks()[live]["result_summary"] == payload["result"]
        eventually(lambda: packets("pi", "refused_receipt", live))
        assert state_is(live, "Completed", "Delivered"), "a mismatched receipt must not consume the result"
        command("/tasks")
        expect("Completed / Delivered")
        command("/agent codex")
        eventually(lambda: tui("text", capture_output=True).stdout.count(
            "Unsettled application tasks or results block switching") >= 2)
        assert starts() == ["pi", "codex"]
        (cwd / "hold-receipt").unlink()
        eventually(lambda: state_is(live, "Completed", "Consumed"))
        expect("Pi fixture received application task")
        command("/agent codex")
        expect("codex-model")
        assert starts() == ["pi", "codex", "codex"] and turn_count() == 1
        command("/agent pi")
        expect("e·pi pi-model")
        tui("wait", "idle", "--timeout", 10000)
        command("parent after switch back")
        eventually(lambda: len(sql("SELECT state FROM deliveries WHERE state = 4")) == 2)
        print("PASS: CLI child is pane-free and confined on wire; SQLite outcome precedes the Pi receipt and switch release", flush=True)

        command("bridge delegate")
        from_tool = task("await-release-tool")
        eventually(lambda: packets("pi", "bridge_running", from_tool))
        assert row("await-release-tool")[3], "bridge admission did not retain parent run identity"
        assert packets("pi", "auth_rejections", [401, 401, 403])
        assert turn_count() == 2, "retry of one tool call started another child"
        (cwd / "release-tool").touch()
        eventually(lambda: state_is(from_tool, "Completed", "Consumed"))
        assert packets("pi", "task_id", from_tool)
        print("PASS: materialized Pi bridge tools, authenticated scope, idempotent admission and receipt; no bridge secrets in Codex", flush=True)

        ids = [launch(f"await-interrupt-{i}") for i in range(3)]
        command("/delegate codex fourth-at-cap")
        expect("three application tasks are already active")
        assert not row("fourth-at-cap") and turn_count() == 5
        (cwd / "hold-interrupt").touch()
        command(f"/tasks cancel {ids[0]}")
        expect("Cancellation requested; waiting for child settlement")
        eventually(lambda: packets("codex", "method", "turn/interrupt"))
        assert state_is(ids[0], "Cancelling", "Pending"), "interrupt reply is not settlement"
        command("/delegate codex still-at-cap")
        eventually(lambda: tui("text", capture_output=True).stdout.count("three application tasks are already active") >= 2)
        assert not row("still-at-cap")
        (cwd / "release-interrupt").touch()
        eventually(lambda: state_is(ids[0], "Cancelled", "Consumed"))
        command(f"bridge cancel {ids[1]}")
        eventually(lambda: packets("pi", "bridge_cancel", ids[1]))
        eventually(lambda: state_is(ids[1], "Cancelled", "Consumed"))
        (cwd / "hold-result-turn").touch()
        command(f"/tasks cancel {ids[2]}")
        expect("Pi fixture result run held")
        assert state_is(ids[2], "Cancelled", "Delivered") and len(packets("codex", "interrupt_settled", True)) == 3
        print("PASS: global cap includes cancelling children; CLI and Pi cancellations await native settlement", flush=True)

        (cwd / "widen-child").touch()
        command("/delegate codex rejected-policy")
        widened = task("rejected-policy")
        assert row("rejected-policy")[3], "delegate during a Pi result turn lost its run identity"
        (cwd / "hold-result-turn").unlink()
        eventually(lambda: state_is(ids[2], "Cancelled", "Consumed") and state_is(widened, "Failed", "Consumed"))
        assert turn_count() == 5 and "did not confirm" in tasks()[widened]["error_reason"]
        (cwd / "widen-child").unlink()

        tui("wait", "idle", "--timeout", 10000)
        command("mcp delegate pi")
        pi_task = task("held Pi brief")
        eventually(lambda: packets("pi", "mcp_cancelled", pi_task))
        eventually(lambda: packets("pi-child", "child_abort", True))
        assert state_is(pi_task, "Cancelling", "Pending"), "Pi abort reply is not settlement"
        assert len(packets("pi-child", "child_prompt", "held Pi brief")) == 1
        (cwd / "release-pi-interrupt").touch()
        eventually(lambda: state_is(pi_task, "Cancelled", "Consumed"))
        command("/delegate pi completed Pi brief")
        completed = task("completed Pi brief")
        eventually(lambda: state_is(completed, "Completed", "Consumed"))
        assert tasks()[completed]["result_summary"] == "Pi child fixture reply"
        print("PASS: MCP auth, tools and idempotency; confined Pi child completion and cancellation await settlement", flush=True)

        lost = launch("lose-transport")
        eventually(lambda: state_is(lost, "Uncertain", "Unreconciled"))
        assert not packets("pi", "task_id", lost)
        command(f"/tasks dismiss {lost}")
        eventually(lambda: tasks()[lost]["dismissed_unix_ms"])
        crashed = launch("await-interrupt-restart")
        assert state_is(crashed, "Running", "Pending")
        before = starts()
        close_app(kill=True)
        open_app("resume", cid)
        expect("Detached")
        assert state_is(crashed, "Uncertain", "Unreconciled")
        draft = sql("SELECT body FROM drafts WHERE conversation = ?", cid)
        if draft and json.loads(draft[0][0])["composer"]["text"]:
            tui("key", "press", "Ctrl+c")
        command("/agent codex")
        expect("Unsettled application tasks or results block switching")
        command(f"/tasks dismiss {crashed}")
        expect("dismissed, not consumed")
        command("/agent codex")
        expect("e·codex")
        assert starts() == before and state_is(crashed, "Uncertain", "Unreconciled")
        close_app()
        print("PASS: widening rejected before turn/start; transport loss and abrupt restart hold switch without replay", flush=True)
    except Exception:
        print(tui("text", capture_output=True).stdout)
        print(json.dumps(wire()[-15:], ensure_ascii=True, indent=2))
        raise
    finally:
        tui("close", capture_output=True)


if __name__ == "__main__":
    if os.name != "nt":
        raise SystemExit("Windows ConPTY required")
    with tempfile.TemporaryDirectory(prefix="eagent-wave4-") as tmp:
        main(Path(tmp))
