"""Exercise real Tauri Android controls through its debug WebView CDP socket.

Requires websocket-client (uv run --with websocket-client). Refuses every AVD
except the dedicated Campaign 02B emulator, and always uses an explicit serial.
No physical device commands, database writes or provider inference are performed.
"""

from __future__ import annotations

import base64
import http.client
import json
import sqlite3
import subprocess
import sys
import tempfile
import time
import urllib.request
from pathlib import Path

import websocket

ADB = Path.home() / ".local/share/chatwright-android-tools/sdk/platform-tools/adb"
SERIAL = "emulator-5580"
OUTPUT = Path(__file__).resolve().parents[1] / "test-results/sync-campaign"
CONVERSATION = "11111111-1111-4111-8111-111111111111"


def adb(*args: str) -> str:
    return subprocess.check_output([str(ADB), "-s", SERIAL, *args], text=True)


class Page:
    def __init__(self) -> None:
        assert adb("emu", "avd", "name").splitlines()[0] == "chatwright_sync_02b"
        deadline = time.monotonic() + 30
        while time.monotonic() < deadline:
            try:
                pid = adb("shell", "pidof", "dev.jhonatan.personalchat").strip()
                assert pid.isdigit()
                adb("forward", "tcp:9223", f"localabstract:webview_devtools_remote_{pid}")
                targets = json.load(urllib.request.urlopen("http://127.0.0.1:9223/json/list", timeout=2))
                target = next(item for item in targets if item["url"] == "http://tauri.localhost/")
                self.socket = websocket.create_connection(target["webSocketDebuggerUrl"], suppress_origin=True, timeout=20)
                break
            except (OSError, http.client.HTTPException, StopIteration, AssertionError):
                time.sleep(0.2)
        else:
            raise AssertionError("Android debug WebView did not become ready")
        self.sequence = 0

    def call(self, method: str, params: dict) -> dict:
        self.sequence += 1
        self.socket.send(json.dumps({"id": self.sequence, "method": method, "params": params}))
        while True:
            response = json.loads(self.socket.recv())
            if response.get("id") == self.sequence:
                assert "error" not in response, response
                return response["result"]

    def evaluate(self, expression: str):
        result = self.call(
            "Runtime.evaluate",
            {"expression": expression, "returnByValue": True, "awaitPromise": True},
        )
        assert "exceptionDetails" not in result, result
        return result["result"].get("value")

    def close_settings(self) -> None:
        self.evaluate("document.querySelector('[aria-label=\"Close\"]')?.click()")

    def action(self, action: str) -> str:
        deadline = time.monotonic() + 15
        while time.monotonic() < deadline:
            if self.evaluate(
                f"!!document.querySelector('[data-sync-action={json.dumps(action)}]')"
            ):
                break
            time.sleep(0.2)
        else:
            raise AssertionError("Lab controls did not load")
        self.evaluate(
            f"document.querySelector('[data-sync-action={json.dumps(action)}]').click()"
        )
        deadline = time.monotonic() + 15
        while time.monotonic() < deadline:
            time.sleep(0.2)
            if self.evaluate(
                f"!document.querySelector('[data-sync-action={json.dumps(action)}]').disabled"
            ):
                return self.evaluate(
                    "document.getElementById('synthetic-sync-result').textContent"
                )
        raise AssertionError("Lab operation timed out")


def main() -> None:
    stage = sys.argv[1]
    global OUTPUT
    if len(sys.argv) > 2:
        OUTPUT = Path(sys.argv[2])
    OUTPUT.mkdir(parents=True, exist_ok=True)
    page = Page()
    page.close_settings()
    if stage == "disabled":
        assert page.evaluate("document.getElementById('synthetic-sync-lab')===null")
        conversations = page.evaluate("window.__TAURI_INTERNALS__.invoke('list_conversations')")
        assert conversations == []
        error = page.evaluate(
            "window.__TAURI_INTERNALS__.invoke('sync_experiment',{action:'inspect'}).then(()=>null,e=>String(e))"
        )
        assert error and "not found" in error.lower(), error
        OUTPUT.mkdir(parents=True, exist_ok=True)
        (OUTPUT / "android-disabled.json").write_text(
            json.dumps(
                {"labAbsent": True, "conversations": conversations, "commandError": error},
                indent=2,
            )
        )
        print(json.dumps({"stage": stage, "labAbsent": True, "commandError": error}))
        return
    actions = {
        "initial": ["sync", "sync"],
        "offline": ["append-android", "sync"],
        "diverge": ["append-android", "inspect"],
        "reconnect": ["sync"],
        "linear": ["sync", "append-android", "sync", "inspect"],
        "conflict": ["sync", "sync"],
        "final": ["sync", "sync", "inspect"],
    }[stage]
    trace = []
    for action in actions:
        result = page.action(action)
        if stage == "conflict":
            assert "Conflict" in result, result
        elif stage == "offline" and action == "sync":
            assert "local changes retained" in result, result
        else:
            assert json.loads(result)["conversationCount"] == 1, result
        trace.append({"action": action, "result": result})
    messages = page.evaluate(
        f"window.__TAURI_INTERNALS__.invoke('list_messages',{{conversationId:{json.dumps(CONVERSATION)}}})"
    )
    assert len(messages) == {"initial": 2, "diverge": 3, "offline": 3, "reconnect": 3, "linear": 4, "conflict": 3, "final": 4}[stage]
    conversations = page.evaluate("window.__TAURI_INTERNALS__.invoke('list_conversations')")
    assert len(conversations) == 1 and conversations[0]["id"] == CONVERSATION
    page.call("Page.reload", {})
    time.sleep(2)
    page.close_settings()
    # Use the normal mobile navigation and saved-conversation controls.
    page.evaluate("document.getElementById('synthetic-sync-lab').open=false")
    text = page.evaluate("document.querySelector('main')?.innerText || document.body.innerText")
    assert "Synthetic Ubuntu question" in text and "SQLite remains the local source" in text
    assert "Branched from" not in text
    for message in messages:
        local = message["id"] == "55555555-5555-4555-8555-555555555555"
        assert message["provenance"] == ("local" if local else "imported")
        assert message["usageLocal"] == local and not message["historyCopy"]
        assert message["promptTokens"] is None and message["completionTokens"] is None and message["costUsd"] is None
    if stage in {"linear", "final"}:
        assert (
            "Synthetic Ubuntu continuation" in text and "Synthetic Android continuation" in text
        )
    (OUTPUT / f"android-{stage}-visible.txt").write_text(text)
    page.evaluate(
        "const scroller=document.querySelector('.chat-scroll'); if(scroller)scroller.scrollTop=scroller.scrollHeight"
    )
    time.sleep(0.5)
    OUTPUT.mkdir(parents=True, exist_ok=True)
    (OUTPUT / f"android-{stage}.json").write_text(
        json.dumps(
            {
                "serial": SERIAL,
                "actions": trace,
                "conversations": conversations,
                "messages": messages,
            },
            indent=2,
        )
    )
    image = page.call("Page.captureScreenshot", {"format": "png"})
    (OUTPUT / f"android-{stage}.png").write_bytes(base64.b64decode(image["data"]))
    page.socket.close()
    # Stop our disposable emulator app before copying its SQLite/WAL pair.
    # Reading the files, rather than IPC alone, verifies the persisted metadata.
    adb("shell", "am", "force-stop", "dev.jhonatan.personalchat")
    relative = "synthetic-sync-v2/"
    assert "synthetic data only" in adb("shell", "run-as", "dev.jhonatan.personalchat", "cat", relative + "SYNTHETIC-ONLY")
    snapshot = Path(tempfile.mkdtemp(prefix=f"android-{stage}-sqlite-", dir=OUTPUT))
    for suffix in ["", "-wal"]:
        name = "personal-chat.sqlite3" + suffix
        result = subprocess.run([str(ADB), "-s", SERIAL, "exec-out", "run-as", "dev.jhonatan.personalchat", "cat", relative + name], capture_output=True)
        if result.returncode == 0:
            (snapshot / name).write_bytes(result.stdout)
        else:
            assert suffix == "-wal", result.stderr
    database = snapshot / "personal-chat.sqlite3"
    with sqlite3.connect(f"file:{database}?mode=ro", uri=True) as connection:
        connection.row_factory = sqlite3.Row
        rows = [dict(row) for row in connection.execute("SELECT id,content,position,predecessor_id,provenance,usage_local,prompt_tokens,completion_tokens,cost_usd FROM messages ORDER BY position")]
        assert connection.execute("PRAGMA integrity_check").fetchone()[0] == "ok"
        assert connection.execute("PRAGMA foreign_key_check").fetchall() == []
    for row, message in zip(rows, messages, strict=True):
        assert row == {"id":message["id"], "content":message["content"], "position":message["position"], "predecessor_id":message["predecessorId"], "provenance":message["provenance"], "usage_local":int(message["usageLocal"]), "prompt_tokens":None, "completion_tokens":None, "cost_usd":None}
    (OUTPUT / f"android-{stage}-sqlite.json").write_text(json.dumps(rows, indent=2))
    (OUTPUT / f"android-{stage}-sqlite-source.txt").write_text(str(database.resolve()) + "\n")
    print(json.dumps({"stage": stage, "messages": len(messages), "tauriCommands": True}))


if __name__ == "__main__":
    main()
