"""Drive the feature-enabled GTK app against a synthetic-only lab directory.

Run stages in order: initial, offline, final. Each starts and closes its own
native process, so the final stage also proves persistence across restart.
Uses the existing native QA module's clean-environment and AT-SPI helpers.
"""

from __future__ import annotations

import importlib.util
import json
import os
import re
import signal
import sqlite3
import subprocess
import sys
import time
from pathlib import Path

sys.dont_write_bytecode = True

# Start a private accessibility bus with a clean host GTK environment.
if os.environ.get("CHATWRIGHT_SYNC_QA_SESSION") != "1":
    allowed = {"HOME", "USER", "LOGNAME", "PATH", "DISPLAY", "XAUTHORITY", "XDG_RUNTIME_DIR", "LANG", "TERM"}
    clean = {key: value for key, value in os.environ.items() if key in allowed}
    clean.update(CHATWRIGHT_SYNC_QA_SESSION="1", CHATWRIGHT_CLEAN_QA="1",
                 XDG_DATA_DIRS="/usr/local/share:/usr/share", GSETTINGS_BACKEND="memory", GDK_BACKEND="x11")
    os.execvpe("dbus-run-session", ["dbus-run-session", "--", "/usr/bin/python3", *sys.argv], clean)

spec = importlib.util.spec_from_file_location(
    "native_qa", Path(__file__).with_name("branding-native-qa.py")
)
qa = importlib.util.module_from_spec(spec)
spec.loader.exec_module(qa)


def main() -> None:
    stage = sys.argv[1]
    assert stage in {"initial", "offline", "publish", "final", "conflict", "disabled"}
    repo = Path(__file__).resolve().parents[1]
    root = Path(sys.argv[2]) if len(sys.argv) > 2 else Path(
        "/tmp/chatwright-sync-disabled" if stage == "disabled" else "/tmp/chatwright-sync-native"
    )
    output = Path(sys.argv[3]) if len(sys.argv) > 3 else repo / "test-results/sync"
    output.mkdir(parents=True, exist_ok=True)
    env = os.environ.copy()
    env.update(
        XDG_DATA_HOME=str(root / "data"),
        XDG_CONFIG_HOME=str(root / "config"),
        XDG_CACHE_HOME=str(root / "cache"),
        XDG_STATE_HOME=str(root / "state"),
        WEBKIT_DISABLE_COMPOSITING_MODE="1",
    )
    log = (output / f"desktop-{stage}.log").open("w")
    process = subprocess.Popen(
        [str(repo / "src-tauri/target/debug/personal-chat")],
        env=env,
        stdout=log,
        stderr=subprocess.STDOUT,
        start_new_session=True,
    )
    try:
        app = None
        deadline = time.monotonic() + 40
        desktop = qa.Atspi.get_desktop(0)
        while app is None and time.monotonic() < deadline:
            assert process.poll() is None, "Synthetic app exited during launch"
            for index in range(desktop.get_child_count()):
                candidate = desktop.get_child_at_index(index)
                try:
                    if os.getpgid(candidate.get_process_id()) == process.pid:
                        app = candidate
                        break
                except (ProcessLookupError, PermissionError):
                    pass
            time.sleep(0.2)
        assert app is not None, "Synthetic app did not register with AT-SPI"
        qa.wait_text(app, "Enter an API key")
        qa.activate(app, "Close")
        time.sleep(0.5)
        if stage == "disabled":
            visible = qa.visible_text(app)
            assert "Synchronisation lab" not in visible
            assert "Synthetic sync conversation" not in visible
            database = root / "data/dev.jhonatan.personalchat/personal-chat.sqlite3"
            with sqlite3.connect(f"file:{database}?mode=ro", uri=True) as connection:
                assert connection.execute("PRAGMA user_version").fetchone()[0] == 13
                assert connection.execute("SELECT count(*) FROM conversations").fetchone()[0] == 0
            assert not (database.parent / "synthetic-sync-v2").exists()
            print(json.dumps({"stage": stage, "normalSchema": 13, "labAbsent": True}))
            return
        qa.find(app, "Seed synthetic chat")
        actions = {
            "initial": ["Seed synthetic chat", "Synchronise emulator"],
            "offline": ["Append Ubuntu", "Test disconnected"],
            "publish": ["Synchronise emulator"],
            "conflict": ["Synchronise emulator", "Synchronise emulator"],
            "final": ["Synchronise emulator", "Synchronise emulator", "Inspect local store"],
        }[stage]
        for label in actions:
            qa.activate(app, label)
            time.sleep(1)
            text = qa.visible_text(app)
            if "Enter an API key" in text:
                qa.activate(app, "Close")
                time.sleep(0.5)
                text = qa.visible_text(app)
            try:
                qa.wait_text(app, "Conflict" if stage == "conflict" else "local changes retained" if label == "Test disconnected" else '"conversationCount": 1')
            except AssertionError:
                (output / f"desktop-{stage}-failure.txt").write_text(qa.visible_text(app))
                raise
            text = qa.visible_text(app)
            if stage == "conflict":
                assert "Conflict" in text, text[-3000:]
            elif label == "Test disconnected":
                assert "local changes retained" in text
            else:
                assert '"conversationCount": 1' in text, text[-3000:]
        try:
            qa.activate(app, "Reload chats")
        except AssertionError as error:
            # WebKit can invalidate the action's accessibility node while the
            # navigation is already in progress. Verify the resulting page.
            assert str(error) == "Reload chats", error
        qa.wait_text(app, "Enter an API key")
        qa.activate(app, "Close")
        time.sleep(0.5)
        qa.find(app, "Seed synthetic chat")
        qa.activate(app, "Synthetic sync conversation")
        time.sleep(1)
        # Collapse the test controls; the ordinary message UI must render history.
        qa.activate(app, "Hide lab controls")
        text = qa.visible_text(app)
        assert "Synthetic Ubuntu question" in text
        assert "SQLite remains the local source" in text
        assert "Branched from" not in text
        if stage == "final":
            assert "Synthetic Android continuation" in text
        (output / f"desktop-{stage}-accessible.txt").write_text(text)
        database = root / "data/dev.jhonatan.personalchat/synthetic-sync-v2/personal-chat.sqlite3"
        with sqlite3.connect(f"file:{database}?mode=ro", uri=True) as connection:
            rows = connection.execute(
                "SELECT id,role,content,created_at,position,predecessor_id,provenance,usage_local,prompt_tokens,completion_tokens,cost_usd FROM messages ORDER BY position"
            ).fetchall()
            assert len(rows) == {"initial": 2, "offline": 3, "publish": 3, "conflict": 3, "final": 4}[stage]
            assert connection.execute("PRAGMA foreign_key_check").fetchall() == []
            assert [(r[6], r[7]) for r in rows] == [("local", 1)] * min(len(rows), 3) + ([("imported", 0)] if len(rows) == 4 else [])
            assert all(r[8:] == (None, None, None) for r in rows)
            assert [r[4] for r in rows] == list(range(len(rows)))
            assert [r[5] for r in rows] == [None] + [r[0] for r in rows[:-1]]
        (output / f"desktop-{stage}.json").write_text(
            json.dumps({"database": str(database), "rows": rows}, indent=2)
        )
        tree = subprocess.check_output(["xwininfo", "-root", "-tree"], text=True)
        for candidate in re.findall(r'(0x[0-9a-f]+) "ChatWright"', tree):
            props = subprocess.check_output(["xprop", "-id", candidate, "_NET_WM_PID"], text=True)
            if f"= {app.get_process_id()}" in props:
                window = qa.GdkX11.X11Window.foreign_new_for_display(
                    qa.Gdk.Display.get_default(), int(candidate, 16)
                )
                _, _, width, height = window.get_geometry()
                qa.Gdk.pixbuf_get_from_window(window, 0, 0, width, height).savev(
                    str(output / f"desktop-{stage}.png"), "png", [], []
                )
                break
        print(json.dumps({"stage": stage, "messages": len(rows), "nativeInterface": True}))
    finally:
        os.killpg(process.pid, signal.SIGTERM)
        process.wait(timeout=15)
        log.close()


if __name__ == "__main__":
    main()
