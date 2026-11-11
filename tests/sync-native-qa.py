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

spec = importlib.util.spec_from_file_location(
    "native_qa", Path(__file__).with_name("branding-native-qa.py")
)
qa = importlib.util.module_from_spec(spec)
spec.loader.exec_module(qa)


def main() -> None:
    stage = sys.argv[1]
    assert stage in {"initial", "offline", "publish", "final", "conflict", "disabled"}
    repo = Path(__file__).resolve().parents[1]
    root = Path(
        "/tmp/chatwright-sync-disabled" if stage == "disabled" else "/tmp/chatwright-sync-native"
    )
    output = repo / "test-results/sync-campaign"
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
        time.sleep(2)
        if "Enter an API key" in qa.visible_text(app):
            qa.activate(app, "Close")
        if stage == "disabled":
            assert "Campaign 02B" not in qa.visible_text(app)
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
            "conflict": ["Synchronise emulator"],
            "final": ["Synchronise emulator", "Synchronise emulator", "Inspect local store"],
        }[stage]
        for label in actions:
            qa.activate(app, label)
            time.sleep(1)
            text = qa.visible_text(app)
            if stage == "conflict":
                assert "Conflict" in text, text[-3000:]
            elif label == "Test disconnected":
                assert "local changes retained" in text
            else:
                assert '"conversationCount": 1' in text, text[-3000:]
        qa.activate(app, "Reload chats")
        time.sleep(2)
        if "Enter an API key" in qa.visible_text(app):
            qa.activate(app, "Close")
        qa.find(app, "Seed synthetic chat")
        qa.activate(app, "Campaign 02B synthetic conversation")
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
                "SELECT id,role,content,created_at FROM messages ORDER BY position"
            ).fetchall()
            assert len(rows) == {"initial": 2, "offline": 3, "publish": 3, "conflict": 3, "final": 4}[stage]
            assert connection.execute("PRAGMA foreign_key_check").fetchall() == []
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
