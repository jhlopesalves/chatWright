"""Exercise real Tauri Android controls through its debug WebView CDP socket.

Requires websocket-client (uv run --with websocket-client). Refuses every AVD
except the dedicated Campaign 02B emulator, and always uses an explicit serial.
No physical device commands, database writes or provider inference are performed.
"""

from __future__ import annotations

import base64
import json
import subprocess
import sys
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
        pid = adb("shell", "pidof", "dev.jhonatan.personalchat").strip()
        assert pid.isdigit()
        adb("forward", "tcp:9223", f"localabstract:webview_devtools_remote_{pid}")
        targets = json.load(urllib.request.urlopen("http://127.0.0.1:9223/json/list"))
        target = next(item for item in targets if item["url"] == "http://tauri.localhost/")
        self.socket = websocket.create_connection(
            target["webSocketDebuggerUrl"], suppress_origin=True, timeout=20
        )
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
        "reconnect": ["sync"],
        "linear": ["sync", "append-android", "sync", "inspect"],
        "conflict": ["sync"],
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
    assert len(messages) == {"initial": 2, "offline": 3, "reconnect": 3, "linear": 4, "conflict": 3, "final": 4}[stage]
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
    assert all(message["provenance"] == "imported" and not message["historyCopy"] and not message["usageLocal"] for message in messages)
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
    print(json.dumps({"stage": stage, "messages": len(messages), "tauriCommands": True}))


if __name__ == "__main__":
    main()
