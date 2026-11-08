"""Inspect the real GTK desktop app against an exported, synthetic legacy fixture.

Run with /usr/bin/python3; GTK/AT-SPI are system prerequisites, not app dependencies.
The default command is `pnpm tauri dev --no-watch`. --binary checks a built or
extracted executable instead. Every data/config/cache path is isolated; actions
are restricted to the accessibility application in our own process group.
--theme seeds the existing appearance preference in this synthetic fixture before
launch, proving that native startup still honours the legacy localStorage key.
"""

from __future__ import annotations

import argparse
import ctypes
import ctypes.util
import json
import logging
import os
import re
import signal
import sqlite3
import subprocess
import sys
import time
from pathlib import Path

# The editor is a Snap; its GTK/schema/library environment is incompatible with
# the host GTK stack. Re-exec before importing GI, keeping only session essentials.
if os.environ.get("CHATWRIGHT_CLEAN_QA") != "1":
    allowed = {
        "HOME",
        "USER",
        "LOGNAME",
        "PATH",
        "DISPLAY",
        "XAUTHORITY",
        "XDG_RUNTIME_DIR",
        "DBUS_SESSION_BUS_ADDRESS",
        "LANG",
        "TERM",
    }
    clean = {key: value for key, value in os.environ.items() if key in allowed}
    # Isolating the app cache must not hide the already installed pnpm from Corepack.
    cache = Path(os.environ.get("XDG_CACHE_HOME", str(Path.home() / ".cache")))
    clean["COREPACK_HOME"] = os.environ.get("COREPACK_HOME", str(cache / "node/corepack"))
    clean["COREPACK_ENABLE_NETWORK"] = "0"
    clean.update(
        CHATWRIGHT_CLEAN_QA="1",
        XDG_DATA_DIRS="/usr/local/share:/usr/share",
        GSETTINGS_BACKEND="memory",
        GDK_BACKEND="x11",
    )
    os.execve("/usr/bin/python3", ["/usr/bin/python3", *sys.argv], clean)

import gi

gi.require_version("Atspi", "2.0")
gi.require_version("Gdk", "3.0")
gi.require_version("GdkX11", "3.0")
from gi.repository import Atspi, Gdk, GdkX11, GLib
from PIL import Image

REPO = Path(__file__).resolve().parents[1]
LOGGER = logging.getLogger(__name__)


def nodes(root):
    """Walk only the selected synthetic app, bounding stale accessibility trees."""
    context = GLib.MainContext.default()
    while context.pending():
        context.iteration(False)
    root.clear_cache()
    stack = [root]
    count = 0
    while stack and count < 5000:
        node = stack.pop()
        count += 1
        try:
            yield node
            stack.extend(
                node.get_child_at_index(i) for i in range(node.get_child_count() - 1, -1, -1)
            )
        except (GLib.Error, RuntimeError, AttributeError) as error:
            LOGGER.debug("Stale accessibility node: %s", error)


def find(root, name, timeout=20):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        for node in nodes(root):
            try:
                if node.get_name() == name and node.get_state_set().contains(
                    Atspi.StateType.SHOWING
                ):
                    return node
            except (GLib.Error, RuntimeError, AttributeError) as error:
                LOGGER.debug("Stale accessibility node: %s", error)
        time.sleep(0.15)
    raise AssertionError(f"Native accessible control not found: {name}")


def activate(root, name):
    deadline = time.monotonic() + 20
    while time.monotonic() < deadline:
        for node in nodes(root):
            try:
                if (
                    node.get_name() == name
                    and node.get_state_set().contains(Atspi.StateType.SHOWING)
                    and node.is_action()
                    and Atspi.Action.get_n_actions(node)
                ):
                    assert Atspi.Action.do_action(node, 0), name
                    return
            except (GLib.Error, RuntimeError, AttributeError) as error:
                LOGGER.debug("Stale accessibility node: %s", error)
        time.sleep(0.1)
    raise AssertionError(f"Native actionable control not found: {name}")


def visible_text(root):
    values = []
    for node in nodes(root):
        try:
            values.append(node.get_name())
            if node.is_text():
                values.append(
                    Atspi.Text.get_text(node, 0, min(Atspi.Text.get_character_count(node), 8192))
                )
        except (GLib.Error, RuntimeError, AttributeError) as error:
            LOGGER.debug("Stale accessibility node: %s", error)
    return "\n".join(filter(None, values))


def wait_text(root, expected):
    deadline = time.monotonic() + 30
    while time.monotonic() < deadline:
        if expected in visible_text(root):
            return
        time.sleep(0.2)
    raise AssertionError(f"Native content not found: {expected}")


def stored_state(database):
    with sqlite3.connect(database) as connection:
        tables = [
            "settings",
            "assistants",
            "folders",
            "conversations",
            "messages",
            "attachments",
            "message_attachments",
            "model_cache",
        ]
        return {
            table: connection.execute(f"SELECT * FROM {table} ORDER BY rowid").fetchall()
            for table in tables
        }


def pixmap_image(identifier):
    """Read an icon pixmap advertised by this GTK window's WM_HINTS property."""
    xlib = ctypes.CDLL(ctypes.util.find_library("X11"))
    xlib.XOpenDisplay.argtypes = [ctypes.c_char_p]
    xlib.XOpenDisplay.restype = ctypes.c_void_p
    display = xlib.XOpenDisplay(None)
    assert display
    xlib.XGetGeometry.argtypes = [
        ctypes.c_void_p,
        ctypes.c_ulong,
        ctypes.POINTER(ctypes.c_ulong),
        ctypes.POINTER(ctypes.c_int),
        ctypes.POINTER(ctypes.c_int),
        ctypes.POINTER(ctypes.c_uint),
        ctypes.POINTER(ctypes.c_uint),
        ctypes.POINTER(ctypes.c_uint),
        ctypes.POINTER(ctypes.c_uint),
    ]
    root = ctypes.c_ulong()
    x, y = ctypes.c_int(), ctypes.c_int()
    width, height, border, depth = (ctypes.c_uint() for _ in range(4))
    assert xlib.XGetGeometry(
        display,
        identifier,
        ctypes.byref(root),
        ctypes.byref(x),
        ctypes.byref(y),
        ctypes.byref(width),
        ctypes.byref(height),
        ctypes.byref(border),
        ctypes.byref(depth),
    )
    xlib.XGetImage.argtypes = [
        ctypes.c_void_p,
        ctypes.c_ulong,
        ctypes.c_int,
        ctypes.c_int,
        ctypes.c_uint,
        ctypes.c_uint,
        ctypes.c_ulong,
        ctypes.c_int,
    ]
    xlib.XGetImage.restype = ctypes.c_void_p
    native = xlib.XGetImage(
        display, identifier, 0, 0, width.value, height.value, ctypes.c_ulong(-1), 2
    )
    assert native
    xlib.XGetPixel.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_int]
    xlib.XGetPixel.restype = ctypes.c_ulong
    pixels = [
        xlib.XGetPixel(native, column, row)
        for row in range(height.value)
        for column in range(width.value)
    ]
    xlib.XDestroyImage.argtypes = [ctypes.c_void_p]
    xlib.XDestroyImage(native)
    xlib.XCloseDisplay.argtypes = [ctypes.c_void_p]
    xlib.XCloseDisplay(display)
    return (width.value, height.value), pixels


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--fixture-root", type=Path, required=True)
    parser.add_argument("--output", type=Path, default=REPO / ".internal/test-results/branding/native")
    parser.add_argument("--binary", type=Path)
    parser.add_argument("--theme", choices=["light", "dark"], default="light")
    args = parser.parse_args()
    root = args.fixture_root.resolve()
    assert root.is_relative_to(Path("/tmp")) and "chatwright-identity" in root.name
    fixture = json.loads((root / "fixture.json").read_text())
    assert fixture["synthetic"] is True
    database = Path(fixture["database"])
    assert database.is_relative_to(root)
    before = stored_state(database)
    # WebKitGTK's origin-specific localStorage file; write only to the explicitly
    # exported synthetic fixture, while no app owns it. This avoids changing any
    # host theme settings or relying on Wayland's global input synthesis.
    origin = "tauri_localhost_0" if args.binary else "http_localhost_1420"
    storage = database.parent / "localstorage" / f"{origin}.localstorage"
    storage.parent.mkdir(parents=True, exist_ok=True)
    appearance = json.dumps(
        {"theme": args.theme, "textSize": "default", "contentWidth": "comfortable"},
        separators=(",", ":"),
    )
    with sqlite3.connect(storage) as connection:
        connection.execute(
            "CREATE TABLE IF NOT EXISTS ItemTable "
            "(key TEXT UNIQUE ON CONFLICT REPLACE, value BLOB NOT NULL ON CONFLICT FAIL)"
        )
        connection.execute(
            "INSERT OR REPLACE INTO ItemTable VALUES (?, ?)",
            ("personal-chat-appearance-v1", appearance.encode("utf-16-le")),
        )
    args.output.mkdir(parents=True, exist_ok=True)
    env = os.environ.copy()
    env.update(
        XDG_DATA_HOME=str(root / "data"),
        XDG_CONFIG_HOME=str(root / "config"),
        XDG_CACHE_HOME=str(root / "cache"),
        XDG_STATE_HOME=str(root / "state"),
        CARGO_NET_OFFLINE="true",
        HTTP_PROXY="http://127.0.0.1:9",
        HTTPS_PROXY="http://127.0.0.1:9",
        ALL_PROXY="http://127.0.0.1:9",
        NO_PROXY="localhost,127.0.0.1,::1",
    )
    command = (
        [str(args.binary.resolve())] if args.binary else ["pnpm", "tauri", "dev", "--no-watch"]
    )
    log = (args.output / "launch.log").open("w")
    process = subprocess.Popen(
        command, cwd=REPO, env=env, stdout=log, stderr=subprocess.STDOUT, start_new_session=True
    )
    results = {"command": command, "fixture": str(root), "syntheticDataOnly": True}
    app = None
    try:
        desktop = Atspi.get_desktop(0)
        deadline = time.monotonic() + 60
        while app is None and time.monotonic() < deadline:
            assert process.poll() is None, f"Desktop launch exited: {args.output / 'launch.log'}"
            for index in range(desktop.get_child_count()):
                candidate = desktop.get_child_at_index(index)
                try:
                    if os.getpgid(candidate.get_process_id()) == process.pid:
                        app = candidate
                        break
                except (ProcessLookupError, PermissionError):
                    continue
            time.sleep(0.25)
        assert app is not None, "Native application did not register with AT-SPI within 60 seconds"
        print("Native application registered with AT-SPI", flush=True)
        find(app, "ChatWright", timeout=60)
        find(app, "Legacy conversation", timeout=60)
        time.sleep(0.3)
        # Locate the native X11 window by our exact title and validate its PID.
        tree = subprocess.check_output(["xwininfo", "-root", "-tree"], text=True)
        candidates = re.findall(r'(0x[0-9a-f]+) "ChatWright"', tree)
        window_id = None
        for candidate in candidates:
            props = subprocess.check_output(
                ["xprop", "-id", candidate, "_NET_WM_PID", "_NET_WM_NAME", "WM_CLASS"], text=True
            )
            pid = re.search(r"_NET_WM_PID.*= (\d+)", props)
            if pid and int(pid.group(1)) == app.get_process_id():
                window_id = candidate
                results["windowProperties"] = props
                (args.output / "window-properties.txt").write_text(props)
                break
        assert window_id, "No native ChatWright window in our process group"
        display = Gdk.Display.get_default()
        window = GdkX11.X11Window.foreign_new_for_display(display, int(window_id, 16))

        def screenshot(name, theme=None):
            # AT-SPI observes the DOM before WebKit's next paint reaches X11.
            time.sleep(1.0)
            _x, _y, width, height = window.get_geometry()
            pixels = Gdk.pixbuf_get_from_window(window, 0, 0, width, height)
            assert pixels
            pixels.savev(str(args.output / f"{name}.png"), "png", [], [])
            if theme:
                image = Image.open(args.output / f"{name}.png").convert("RGB")
                colour = (34, 43, 54) if theme == "light" else (17, 25, 34)
                assert sum(pixel == colour for pixel in image.get_flattened_data()) > 1000, (
                    name,
                    "native navigation palette did not match selected theme",
                )

        hints = subprocess.check_output(["xprop", "-id", window_id, "WM_HINTS"], text=True)
        (args.output / "window-icon-property.txt").write_text(hints)
        pixmap = re.search(r"bitmap id # to use for icon: (0x[0-9a-f]+)", hints)
        mask = re.search(r"bitmap id # of mask for icon: (0x[0-9a-f]+)", hints)
        assert pixmap and mask, "GTK window did not advertise its icon pixmaps"
        size, values = pixmap_image(int(pixmap.group(1), 16))
        mask_size, alpha = pixmap_image(int(mask.group(1), 16))
        assert size == mask_size
        rgba = bytes(
            channel
            for pixel, opaque in zip(values, alpha, strict=True)
            for channel in (
                (pixel >> 16) & 255,
                (pixel >> 8) & 255,
                pixel & 255,
                255 if opaque else 0,
            )
        )
        image = Image.frombytes("RGBA", size, rgba)
        image.save(args.output / "native-window-icon.png")
        config = json.loads((REPO / "src-tauri/tauri.conf.json").read_text())
        default_icon = next(path for path in config["bundle"]["icon"] if path.endswith(".png"))
        master = Image.open(REPO / "src-tauri" / default_icon).convert("RGBA")
        results["nativeIconAsset"] = default_icon
        assert image.size == master.size
        # WM_HINTS uses a one-bit transparency mask. Compare every fully opaque
        # source pixel exactly; preserve the original alpha in production assets.
        assert all(
            actual == expected
            for actual, expected in zip(
                image.get_flattened_data(), master.get_flattened_data(), strict=True
            )
            if expected[3] == 255
        )
        results["nativeIconMatchesProductionMaster"] = True
        results["nativeIconTransport"] = "GTK WM_HINTS pixmap and one-bit mask"
        results["nativeIconSize"] = list(size)

        screenshot("startup", args.theme)
        text = visible_text(app)
        assert "Legacy researcher" in text and "Legacy research" in text
        # Startup opens the most recent persisted conversation automatically.
        wait_text(app, "Existing reply retained after the visible rename.")
        activate(app, "Preview legacy-notes.txt")
        find(app, "legacy-notes.txt")
        assert "Persisted attachment from before the ChatWright rename." in visible_text(app)
        screenshot("attachment-preview")
        activate(app, "Close")
        results["legacyConversationAssistantFolderAttachmentVisible"] = True

        activate(app, "Settings")
        screenshot("settings")
        activate(app, "Instructions")
        wait_text(app, "Existing research instructions")
        results["savedInstructionsVisible"] = True
        activate(app, "Appearance")
        trigger = find(app, "Theme")
        wait_text(trigger, args.theme.title())
        results["savedAppearanceVisible"] = True
        activate(app, "Close")
        screenshot(f"chat-{args.theme}", args.theme)
        results["theme"] = args.theme
        results["nativeThemePixelsVerified"] = True
        results["appearancePreferenceKey"] = "personal-chat-appearance-v1"
        results["appearanceVerification"] = (
            "pre-existing synthetic WebKit localStorage preference"
        )
        assert stored_state(database) == before, (
            "Native inspection changed persisted fixture state"
        )
        assert len(list((root / "data").rglob("personal-chat.sqlite3"))) == 1
        assert not list((root / "data").rglob("chatwright.sqlite3"))
        results["persistedRowsUnchanged"] = True
        results["noFreshDatabase"] = True
        results["status"] = "passed"
        (args.output / "results.json").write_text(json.dumps(results, indent=2) + "\n")
        print(json.dumps(results, indent=2), flush=True)
    except Exception:
        if app is not None:
            (args.output / "accessible-text.txt").write_text(visible_text(app))
        raise
    finally:
        if process.poll() is None:
            os.killpg(process.pid, signal.SIGTERM)
        try:
            process.wait(timeout=15)
        except subprocess.TimeoutExpired:
            os.killpg(process.pid, signal.SIGKILL)
            process.wait()
        log.close()


if __name__ == "__main__":
    main()
