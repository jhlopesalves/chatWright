"""Render a disposable schema-12 history in the normal release desktop app.

Run with /usr/bin/python3. Reuses the repository's isolated GTK/AT-SPI helpers;
never resolves or copies the owner's application directory. Two actual launches
prove migration, timeline order and reopening with the production frontend.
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
import tempfile
import time
from pathlib import Path

sys.dont_write_bytecode = True

# Clean before starting D-Bus: cleaning only the app leaves activated portal and
# accessibility services with the editor's incompatible Snap library paths.
if os.environ.get("CHATWRIGHT_IDENTITY_QA_SESSION") != "1":
    allowed = {"HOME", "USER", "LOGNAME", "PATH", "DISPLAY", "XAUTHORITY", "XDG_RUNTIME_DIR", "LANG", "TERM"}
    clean = {key: value for key, value in os.environ.items() if key in allowed}
    clean.update(
        CHATWRIGHT_IDENTITY_QA_SESSION="1", CHATWRIGHT_CLEAN_QA="1",
        XDG_DATA_DIRS="/usr/local/share:/usr/share", GSETTINGS_BACKEND="memory", GDK_BACKEND="x11",
    )
    os.execvpe("dbus-run-session", ["dbus-run-session", "--", "/usr/bin/python3", *sys.argv], clean)

spec = importlib.util.spec_from_file_location(
    "native_qa", Path(__file__).with_name("branding-native-qa.py")
)
qa = importlib.util.module_from_spec(spec)
spec.loader.exec_module(qa)


def main() -> None:
    repo = Path(__file__).resolve().parents[1]
    root = Path(tempfile.mkdtemp(prefix="chatwright-03a-native-"))
    output = repo / "test-results/campaign-03a1/native"
    output.mkdir(parents=True, exist_ok=True)
    database = root / "data/dev.jhonatan.personalchat/personal-chat.sqlite3"
    database.parent.mkdir(parents=True)
    expected = ["First preserved question", "Second preserved answer", "Third preserved question"]
    with sqlite3.connect(database) as connection:
        connection.executescript((repo / "tests/fixtures/schema-v12.sql").read_text())
        connection.execute("PRAGMA foreign_keys=ON")
        connection.execute(
            "INSERT INTO conversations(id,title,provider_id,model_id,created_at,updated_at) "
            "VALUES ('synthetic','Campaign 03A preserved history','openai','synthetic-no-inference',?,?)",
            ("2026-11-11T10:00:00Z", "2026-11-11T10:00:00Z"),
        )
        for identity, role, text in zip(["z", "a", "m"], ["user", "assistant", "user"], expected):
            connection.execute(
                "INSERT INTO messages(id,conversation_id,role,content,status,created_at) "
                "VALUES (?,'synthetic',?,?,'complete','2026-11-11T10:00:00Z')",
                (identity, role, text),
            )
        connection.execute("UPDATE messages SET provider_id='openai',model_id='synthetic-no-inference' WHERE role='assistant'")
        for identity, title in [("deleted", "Deleted original"), ("orphan", "Historical uncertain origin"), ("branch", "Confirmed surviving branch")]:
            connection.execute("INSERT INTO conversations(id,title,provider_id,model_id,created_at,updated_at) VALUES (?,?,'openai','synthetic-no-inference','t','t')", (identity, title))
        connection.execute("INSERT INTO messages(id,conversation_id,role,content,status,created_at) VALUES ('deleted-message','deleted','assistant','Deleted synthetic original','complete','t')")
        connection.execute("UPDATE conversations SET branched_from_conversation_id='deleted',branched_from_message_id='deleted-message' WHERE id='orphan'")
        connection.execute("UPDATE conversations SET branched_from_conversation_id='synthetic',branched_from_message_id='a' WHERE id='branch'")
        for chat in ["orphan", "branch"]:
            for index, role in enumerate(["user", "assistant"]):
                connection.execute("INSERT INTO messages(id,conversation_id,role,content,status,created_at,history_copy) VALUES (?,?,?,?,'complete','2026-11-11T10:00:00Z',1)", (f"{chat}-{index}", chat, role, f"{chat} preserved copy {index}"))
        connection.execute("DELETE FROM conversations WHERE id='deleted'")
        assert connection.execute("SELECT branched_from_conversation_id,branched_from_message_id FROM conversations WHERE id='orphan'").fetchone() == (None, None)
        before = connection.execute("SELECT id,content,created_at FROM messages ORDER BY conversation_id,created_at,rowid").fetchall()
    env = os.environ.copy()
    env.update(
        XDG_DATA_HOME=str(root / "data"),
        XDG_CONFIG_HOME=str(root / "config"),
        XDG_CACHE_HOME=str(root / "cache"),
        XDG_STATE_HOME=str(root / "state"),
        HTTP_PROXY="http://127.0.0.1:9",
        HTTPS_PROXY="http://127.0.0.1:9",
        ALL_PROXY="http://127.0.0.1:9",
        NO_PROXY="localhost,127.0.0.1,::1",
        WEBKIT_DISABLE_COMPOSITING_MODE="1",
    )
    for launch in range(2):
        with (output / f"launch-{launch}.log").open("w") as log:
            process = subprocess.Popen(
                [str(repo / "src-tauri/target/release/personal-chat")],
                env=env, stdout=log, stderr=subprocess.STDOUT, start_new_session=True,
            )
            try:
                app = None
                desktop = qa.Atspi.get_desktop(0)
                deadline = time.monotonic() + 45
                while app is None and time.monotonic() < deadline:
                    assert process.poll() is None, "Synthetic desktop exited"
                    for index in range(desktop.get_child_count()):
                        candidate = desktop.get_child_at_index(index)
                        try:
                            if os.getpgid(candidate.get_process_id()) == process.pid:
                                app = candidate
                                break
                        except (ProcessLookupError, PermissionError):
                            pass
                    time.sleep(0.2)
                assert app is not None, "Synthetic desktop did not register"
                qa.wait_text(app, "Enter an API key")
                (output / f"launch-{launch}-initial-accessible.txt").write_text(qa.visible_text(app))
                qa.activate(app, "Close")
                time.sleep(0.5)
                for chat, title, values, notice in [
                    ("synthetic", "Campaign 03A preserved history", expected, None),
                    ("orphan", "Historical uncertain origin", ["orphan preserved copy 0", "orphan preserved copy 1"], "Historical content; origin unconfirmed. Excluded from local request usage."),
                    ("branch", "Confirmed surviving branch", ["branch preserved copy 0", "branch preserved copy 1"], 'Branched from “Campaign 03A preserved history”'),
                ]:
                    qa.wait_text(app, title)
                    qa.activate(app, title)
                    qa.wait_text(app, values[-1])
                    text = qa.visible_text(app)
                    indices = [text.index(value) for value in values]
                    assert indices == sorted(indices), text
                    if notice:
                        assert notice in text, text
                    if chat != "branch":
                        assert "Branched from" not in text
                    if chat == "synthetic":
                        assert "origin unconfirmed" not in text
                    qa.activate(app, "Request details")
                    qa.wait_text(app, {"synthetic":"Cost unknown", "orphan":"Historical origin unconfirmed; excluded from local request usage.", "branch":"Copied history; this branch incurred no request cost."}[chat])
                    (output / f"launch-{launch}-{chat}-accessible.txt").write_text(qa.visible_text(app))
                    time.sleep(1)
                    tree = subprocess.check_output(["xwininfo", "-root", "-tree"], text=True)
                    for candidate in re.findall(r'(0x[0-9a-f]+) "ChatWright"', tree):
                        props = subprocess.check_output(["xprop", "-id", candidate, "_NET_WM_PID"], text=True)
                        if f"= {app.get_process_id()}" in props:
                            window = qa.GdkX11.X11Window.foreign_new_for_display(qa.Gdk.Display.get_default(), int(candidate, 16))
                            _, _, width, height = window.get_geometry()
                            qa.Gdk.pixbuf_get_from_window(window, 0, 0, width, height).savev(str(output / f"launch-{launch}-{chat}.png"), "png", [], [])
                            break
            finally:
                os.killpg(process.pid, signal.SIGTERM)
                process.wait(timeout=15)
        with sqlite3.connect(f"file:{database}?mode=ro", uri=True) as connection:
            assert connection.execute("PRAGMA user_version").fetchone()[0] == 13
            assert connection.execute("PRAGMA integrity_check").fetchone()[0] == "ok"
            assert connection.execute("PRAGMA foreign_key_check").fetchall() == []
            assert connection.execute("SELECT id,content,created_at FROM messages ORDER BY conversation_id,position").fetchall() == before
            assert connection.execute("SELECT count(*) FROM messages WHERE provenance='legacy_unknown' AND usage_local=1").fetchone()[0] == 3
            assert connection.execute("SELECT count(*) FROM messages WHERE provenance='legacy_unknown' AND usage_local=0").fetchone()[0] == 2
            assert connection.execute("SELECT count(*) FROM messages WHERE provenance='branch_copy' AND usage_local=0").fetchone()[0] == 2
            assert connection.execute("SELECT count(*) FROM settings WHERE key LIKE '%api_key%' AND value<>''").fetchone()[0] == 0
    result = {"syntheticRoot": str(root), "launches": 2, "schema": 13, "order": expected, "integrity": "ok", "foreignKeyViolations": 0}
    (output / "results.json").write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps(result))


if __name__ == "__main__":
    main()
