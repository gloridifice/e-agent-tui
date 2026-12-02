"""Windows only. Build eagent first: cargo build --offline --locked -p e-agent --bin eagent."""
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import time
import uuid

ROOT = Path(__file__).resolve().parent.parent
DEBUG = ROOT / "target" / "debug"
EXE = DEBUG / "eagent.exe"


def run(*args, **kwargs):
    return subprocess.run(list(map(str, args)), check=True, text=True, encoding="utf-8", **kwargs)


def eventually(fn, seconds=12):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        if result := fn():
            return result
        time.sleep(0.05)
    raise AssertionError(f"timed out: {fn}")


def main(root):
    fixture = root / "protocol-fixture.exe"
    deps = DEBUG / "deps"
    serde = max(deps.glob("libserde_json-*.rlib"), key=lambda path: path.stat().st_mtime)
    run("rustc", "--edition=2021", "-L", f"dependency={deps}", "--extern", f"serde_json={serde}",
        ROOT / "tools" / "wave3-fixture.rs", "-o", fixture)
    state = root / "state"
    config = root / "config"
    config.mkdir()
    cwd = root / "test workspace"
    cwd.mkdir()
    log = root / "wire.jsonl"
    env = {"PIE_PI_COMMAND": fixture, "EAGENT_CODEX_EXECUTABLE": fixture,
           "PI_CODING_AGENT_DIR": root / "pi-profile", "CODEX_HOME": root / "codex-profile",
           "DSH_HOME": root / "dsh-profile", "EAGENT_CONFIG_DIR": config, "WAVE3_WIRE": log}
    session = "eagent-wave3-" + uuid.uuid4().hex[:8]

    def tui(*args, **options):
        return run("tui-test", "--session", session, *args, **options)

    def open_app(*args, storage=state):
        options = [item for key, value in env.items() for item in ("--env", f"{key}={value}")]
        tui("run", "--restart", "--cols", 148, "--rows", 48, "--cwd", cwd, *options,
            EXE, "--state-dir", storage, *args)

    def expect(text, *options):
        tui("expect", "text", text, "--timeout", 10000, "--no-strict", *options)

    def key(*keys):
        tui("key", "press", *keys)

    def command(text):
        paste(text)
        key("Enter")

    def rows():
        if not log.exists():
            return []
        return [json.loads(line) for line in log.read_bytes().split(b"\n")[:-1]]

    def ends(backend, field, value):
        return [row["data"] for row in rows() if row["backend"] == backend and row["data"].get(field) == value]

    def quiz(backend, count):
        field, value = ("type", "prompt") if backend == "pi" else ("method", "turn/start")
        def received():
            matches = ends(backend, field, value)
            return matches[count - 1] if len(matches) >= count else None
        return eventually(received)

    def close_app():
        key("Ctrl+q")
        tui("wait", "exit", "--timeout", 12000)
        tui("close", capture_output=True)

    def paste(text):
        tui("write", "\x1b[200~" + text + "\x1b[201~")

    def sql(query, storage=state):
        with sqlite3.connect(storage / "history.sqlite3") as db:
            return db.execute(query).fetchall()

    try:
        open_app("--cwd", cwd)
        expect("Detached")
        assert not rows()
        command("/agent")
        expect("Agent picker")
        expect("pi [pending]")
        expect("dsh")
        key("Down", "Enter")
        expect("e·codex")
        assert not rows(), "pending picker started a worker"
        command("/agent pi")
        expect("e·pi")
        tui("submit", "pi-first")
        assert quiz("pi", 1)["message"] == "pi-first"
        tui("type", "queued-while-working")
        tui("write", "\x1b[13;5u")
        expect("queued-while-working")
        command("/agent codex")
        expect("Wait for current work")
        assert not ends("codex", "start", True)
        key("Escape")
        expect("queued-while-working", "--not")
        (cwd / "release-pi").touch()
        expect("Pi fixture reply 1")
        eventually(lambda: sql("SELECT state FROM deliveries WHERE state = 4"))
        command("/agent codex")
        expect("codex-model")
        expect("Pi fixture reply 1")
        assert not ends("codex", "method", "turn/start"), "selection triggered a model turn"
        command("/model")
        expect("Codex Fixture Model")
        expect("Pi Fixture Model", "--not")
        key("Escape")
        expect("Model catalog (read-only)", "--not")
        tui("submit", "codex-first")
        body = quiz("codex", 1)["params"]["input"][0]["text"]
        assert body.startswith("codex-first\n\n<historical-reference>") and "Full application history" in body
        assert "pi-first" in body and "Pi fixture reply 1" in body
        expect("review-only-fixture")
        command("/agent pi")
        expect("review-only-fixture")
        assert len(ends("pi", "start", True)) == 1
        key("n")
        expect("Codex fixture reply 1")
        eventually(lambda: len(sql("SELECT * FROM deliveries WHERE state = 4")) == 3)
        (cwd / "hold-resume").touch()
        command("/agent pi")
        expect("Preparing pi")
        (cwd / "release-stale").touch()
        eventually(lambda: ends("codex", "stale", True))
        (cwd / "release-resume").touch()
        expect("pi-model")
        expect("RETIRED-CODEX-EVENT", "--not")
        expect("Codex fixture reply 1")
        assert ends("pi", "start", True)[-1]["resume"], "Pi binding was not reused"
        expect("NATIVE-SNAPSHOT-MUST-NOT-DISPLAY", "--not")
        tui("submit", "pi-again")
        text = quiz("pi", 2)["message"]
        assert text.startswith("pi-again\n\n<historical-reference>") and "Delta application history" in text
        assert "codex-first" in text and "Codex fixture reply 1" in text and "pi-first" not in text
        eventually(lambda: len(sql("SELECT * FROM deliveries WHERE state = 4")) == 5)
        assert sql("SELECT count(*) FROM deliveries WHERE handoff IS NOT NULL AND state = 4") == [(2,)]
        assert sql("SELECT count(*) FROM handoffs WHERE history_index IS NOT NULL") == [(2,)]
        print("PASS: detached picker; busy/queue/approval; Pi -> Codex -> Pi; stale Codex turn, model isolation, full/delta and ledgers", flush=True)

        (cwd / "candidate-fails").touch()
        command("/agent codex")
        expect("Preparing codex")
        tui("type", "draft-during-failed-switch")
        (cwd / "release-failure").touch()
        expect("Switch cancelled")
        expect("draft-during-failed-switch")
        expect("pi-model")
        assert len(ends("codex", "method", "turn/start")) == 1
        (cwd / "candidate-fails").unlink()
        close_app()
        cid, = sql("SELECT id FROM conversations")[0]
        starts = len(ends("pi", "start", True)) + len(ends("codex", "start", True))
        open_app("resume", cid)
        expect("Detached")
        expect("draft-during-failed-switch")
        expect("Codex fixture reply 1")
        assert len(ends("pi", "start", True)) + len(ends("codex", "start", True)) == starts
        key("Enter")
        assert quiz("pi", 3)["message"] == "draft-during-failed-switch", "settled history replayed"
        eventually(lambda: len(sql("SELECT * FROM deliveries WHERE state = 4")) == 6)
        assert ends("pi", "start", True)[-1]["resume"]
        command("/agent codex")
        expect("codex-model")
        assert ends("codex", "method", "thread/resume")
        expect("CODEX-SNAPSHOT-MUST-NOT-DISPLAY", "--not")
        assert len(ends("codex", "method", "turn/start")) == 1
        print("PASS: candidate failure and draft; restart detached; verified Pi and Codex reuse", flush=True)

        source = "AUTO-FILE-BODY\n" + "payload-" * 600
        tui("type", "left ")
        paste(source)
        expect(".txt")
        key("F8")
        expect("AUTO-FILE-BODY")
        # On unqualified Codex, the path and the body must not reach the worker.
        tui("type", " right")
        key("Enter")
        expect("does not confirm host read access")
        assert len(ends("codex", "method", "turn/start")) == 1
        expect(".txt")
        expect("right")
        close_app()

        auto = root / "auto-state"
        open_app("--cwd", cwd, storage=auto)
        expect("Detached")
        tui("type", "before ")
        paste(source)
        expect(".txt")
        auto_path, = list(auto.glob("**/*.txt"))
        assert auto_path.read_bytes() == source.encode()
        auto_path.write_bytes(b"!" + source.encode()[1:])
        key("Enter")
        expect("Draft not sent")
        assert len(ends("pi", "type", "prompt")) == 3, "tampered file was sent"
        expect(".txt")
        auto_path.write_bytes(source.encode())
        tui("type", " after")
        key("Enter")
        assert quiz("pi", 4)["message"] == "before " + json.dumps(auto_path.as_posix()) + " after"
        eventually(lambda: sql("SELECT artifact FROM record_artifacts", auto))
        close_app()

        (config / "config.toml").write_text("paste_file_bytes = 0\n", encoding="utf-8")
        manual = root / "manual-state"
        open_app("--cwd", cwd, storage=manual)
        expect("Detached")
        tui("type", "left ")
        paste("MANUAL-FILE-BODY\nexact")
        key("F7")
        expect(".txt")
        key("F8")
        expect("MANUAL-FILE-BODY")
        tui("type", " right")
        key("Enter")
        wire = quiz("pi", 5)["message"]
        assert "MANUAL-FILE-BODY" not in wire and "@" not in wire
        paths = list(manual.glob("**/*.txt"))
        assert len(paths) == 1 and paths[0].read_bytes() == b"MANUAL-FILE-BODY\nexact"
        assert wire == "left " + json.dumps(paths[0].as_posix(), ensure_ascii=False) + " right", wire
        eventually(lambda: sql("SELECT artifact FROM record_artifacts", manual))
        eventually(lambda: sql("SELECT state FROM deliveries WHERE state = 4", manual))
        close_app()
        print("PASS: auto/F7 conversion and Preview; unqualified and tampered files refused; exact qualified wire paths and SQLite links", flush=True)

        native_path, = manual.glob("native-pi/**/*.jsonl")
        native_path.unlink()
        manual_id, = sql("SELECT id FROM conversations", manual)[0]
        open_app("resume", manual_id, storage=manual)
        expect("Detached")
        tui("submit", "fresh-after-delete")
        assert quiz("pi", 6)["message"].startswith("fresh-after-delete\n\n<historical-reference>\nFull")
        assert ends("pi", "start", True)[-1]["resume"] is None
        eventually(lambda: len(sql("SELECT state FROM deliveries WHERE state = 4", manual)) == 3)
        close_app()

        uncertain = root / "uncertain-state"
        open_app("--cwd", cwd, storage=uncertain)
        expect("Detached")
        tui("submit", "uncertain-input")
        assert quiz("pi", 7)["message"] == "uncertain-input"
        expect("will not be replayed")
        assert sql("SELECT state FROM deliveries", uncertain) == [(1,)]
        close_app()
        uncertain_id, = sql("SELECT id FROM conversations", uncertain)[0]
        starts = len(ends("pi", "start", True)) + len(ends("codex", "start", True))
        open_app("resume", uncertain_id, storage=uncertain)
        expect("Detached")
        command("/agent codex")
        expect("Unsettled native delivery")
        tui("submit", "do-not-send")
        expect("Agent not started; draft retained")
        expect("do-not-send")
        assert len(ends("pi", "start", True)) + len(ends("codex", "start", True)) == starts
        assert len(ends("pi", "type", "prompt")) == 7
        close_app()
        print("PASS: deleted Pi file starts a fresh binding with full handoff; uncertainty blocks switching and restart admission", flush=True)

        split = root / "split-state"
        open_app("--cwd", cwd, storage=split)
        expect("Detached")
        tui("submit", "split-main-first")
        expect("Pi fixture reply 1")
        eventually(lambda: sql("SELECT state FROM deliveries WHERE state = 4", split))
        (cwd / "candidate-holds").touch()
        command("/agent codex")
        expect("Preparing codex")
        tui("submit", "source-moved-after-reserve")
        expect("Pi fixture reply 2")
        eventually(lambda: len(sql("SELECT state FROM deliveries WHERE state = 4", split)) == 2)
        (cwd / "release-candidate").touch()
        expect("Source history or delivery changed")
        expect("pi-model")
        (cwd / "release-candidate").unlink()
        candidates = len(ends("codex", "start", True))
        command("/agent codex")
        eventually(lambda: len(ends("codex", "start", True)) == candidates + 1)
        tui("type", "cancelled-switch-draft")
        key("Escape")
        eventually(lambda: any(line.strip().startswith("Switch cancelled; source and draft retained")
                               for line in tui("text", capture_output=True).stdout.splitlines()))
        (cwd / "release-candidate").touch()
        expect("cancelled-switch-draft")
        expect("pi-model")
        key("Ctrl+c")
        (cwd / "candidate-holds").unlink()

        pi_starts = len(ends("pi", "start", True))
        command("/side new")
        eventually(lambda: len(ends("pi", "start", True)) == pi_starts + 1)
        eventually(lambda: sql("SELECT count(*) FROM conversations WHERE active_binding IS NOT NULL", split) == [(2,)])
        command("/side")
        tui("submit", "split-main-progress")
        eventually(lambda: ends("pi", "message", "split-main-progress"))
        command("/side")
        command("/agent codex")
        expect("e·codex")
        expect("e·pi")
        (cwd / "release-split-main").touch()
        expect("Pi fixture reply 3")
        assert sql("SELECT count(*) FROM conversations c JOIN bindings b ON c.active_binding = b.id GROUP BY b.agent_instance ORDER BY b.agent_instance", split) == [(1,), (1,)]
        key("Ctrl+q")
        expect("e·codex", "--not")
        close_app()
        print("PASS: commit rechecks the reserved watermark; Esc preserves source/draft; focused side switch leaves a working sibling attached", flush=True)
    except BaseException:
        subprocess.run(["tui-test", "--session", session, "text"])
        raise
    finally:
        subprocess.run(["tui-test", "--session", session, "close"], capture_output=True)


if __name__ == "__main__":
    if os.name != "nt":
        sys.exit("Windows ConPTY required")
    with tempfile.TemporaryDirectory(prefix="eagent-wave3-", ignore_cleanup_errors=True) as path:
        main(Path(path))
