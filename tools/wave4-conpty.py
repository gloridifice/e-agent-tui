"""Windows ConPTY gate for the delivered task ledger and switch/recovery controls.

Seeds ledger states rather than simulating a working delegation coordinator.
Uses only the existing scripted executable and disposable native/application homes.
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
    env = {"PIE_PI_COMMAND": fixture, "EAGENT_CODEX_EXECUTABLE": fixture,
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

    def starts():
        if not log.exists():
            return []
        rows = log.read_bytes().split(b"\n")[:-1]
        return [row["backend"] for line in rows if (row := json.loads(line))["data"].get("start")]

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
        expect("no child route is qualified")
        assert starts() == before, "recovery, dismissal, and detached selection must not launch workers"
        close_app()
        print("PASS: seeded interrupted work is not replayed; explicit dismissal releases the switch hold", flush=True)
        print("NOT EXERCISED: child execution, approval, authenticated tool callbacks, cancellation or live consumption", flush=True)
    finally:
        tui("close", capture_output=True)


if __name__ == "__main__":
    if os.name != "nt":
        raise SystemExit("Windows ConPTY required")
    with tempfile.TemporaryDirectory(prefix="eagent-wave4-") as tmp:
        main(Path(tmp))
