"""Exercise the real Windows close path, tray popup and session with isolated test audio."""
import ctypes
from ctypes import wintypes
import json
import os
from pathlib import Path
import sys
import tempfile
import time

from hidden_app import HiddenApp, check, run, user32


def exercise(a):
    def click(name):
        if not a.click(name):
            raise AssertionError(name)

    def panel(control):
        s = a.wait(lambda s: control in (s.get("companion") or {}).get("controls", {}), 5)
        p = s.get("companion")
        if not p or control not in p["controls"]:
            raise AssertionError((control, s.get("trayAvailable"), p, a.fate()))
        return p

    def press(control):
        p = panel(control)
        x, y, width, height = p["controls"][control]
        at = int(x + width / 2) | int(y + height / 2) << 16
        for message, button in [(0x200, 0), (0x201, 1), (0x202, 0)]:
            user32.PostMessageW(p["hwnd"], message, button, at)
            time.sleep(.15)

    def caption_hit(name):
        x, y, w, h = a.probes()[name]
        hwnd = a.workspace()
        user32.ClientToScreen.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.POINT)]
        user32.SendMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
        pos = wintypes.POINT(int(x + w / 2), int(y + h / 2))
        # GPUI hit-tests using the last pointer event in the window.
        a.post(0x200, 0, (pos.x & 0xffff) | (pos.y & 0xffff) << 16, .2)
        user32.ClientToScreen(hwnd, ctypes.byref(pos))
        at = (pos.x & 0xffff) | ((pos.y & 0xffff) << 16)
        hit = user32.SendMessageW(hwnd, 0x84, 0, at)
        return hit, at

    def close_caption():
        # WM_NCLBUTTONDOWN / UP on the actual hit-tested caption control.
        hit, at = caption_hit("window-close")
        if hit != 20:
            raise AssertionError(("Expected HTCLOSE", hit))
        a.post(0xA1, hit, at, .1)
        a.post(0xA2, hit, at, .25)

    a.env["COMMIT_BIRD_TEST_AUDIO"] = "synthetic"
    s = a.start()
    if not s.get("syntheticInputs"):
        raise AssertionError("Use a debug build with isolated test inputs")
    check("idle startup never captures or dispatches", not s["listening"] and not s["session"])
    check("the native tray icon is available", s["trayAvailable"])
    a.wait(lambda s: "window-close" in s["probes"])
    for name, result in [("titleBar", 2), ("window-min", 8), ("window-max", 9)]:
        hit, _ = caption_hit(name)
        check(name + " has the correct native hit target", hit == result, hit)
    close_caption()
    check("the title bar X ends the idle process", a.ended(), a.fate())
    a.kill()
    s = a.start()
    a.page("meeting")
    a.cmd("companion")
    p = panel("devices")
    check("idle tray offers Start, devices and Open meeting", {"toggle", "devices", "open"} <= p["controls"].keys(), p)
    check("no meeting agent in the idle tray", "agent" not in p["controls"], p)
    press("devices")
    s = a.wait(lambda s: "chooseBoth" in s["probes"])
    check("tray opens Device check without recording", "chooseBoth" in s["probes"] and not s["listening"])
    check("Device check only offers local listening", "prepAgent" not in s["probes"])
    click("chooseBoth")
    click("autoTray")
    a.reveal("capture")
    click("capture")
    p = panel("end")
    s = a.state()
    check("one live meeting with both sources", s["session"] and s["listening"] and s["meetingAudio"] == "both")
    check("background keeps the workspace out of the way", not s["workspaceShown"])
    check("no agent button while capturing", "agent" not in p["controls"])
    a.cmd("time segment")
    press("toggle")
    s = a.wait(lambda s: not s["listening"] and not s["busy"])
    check("tray pause keeps the same session", s["session"] and not s["listening"])
    press("toggle")
    s = a.wait(lambda s: s["listening"])
    check("tray resume keeps the same inputs", s["listening"] and s["meetingAudio"] == "both")
    press("open")
    a.wait(lambda s: s["workspaceShown"] and not s["companion"])
    s = a.wait(lambda s: "moveToTray" in s["probes"])
    check("no meeting agent in the live header", "moveToTray" in s["probes"] and "sendAgent" not in s["probes"])
    click("moveToTray")
    check("the toolbar moves the current meeting to the tray", panel("end") and not a.state()["workspaceShown"])
    dock = a.state()["recorder"]["dock"]
    check("the microphone and stop remain reachable in the tray",
          dock["shown"] and {"mic", "recEdgeStop"} <= set(dock["controls"]))
    press("open")
    a.wait(lambda s: s["workspaceShown"] and not s["companion"])
    a.post(0x10, 0, 0, .3)
    s = a.wait(lambda s: "confirmQuit" in s["probes"])
    check("close during capture offers a choice", "confirmQuit" in s["probes"] and s["listening"])
    a.key(27)
    check("cancel leaves listening uninterrupted", a.state()["listening"])
    close_caption()
    click("closeToTray")
    press("end")
    s = a.wait(lambda s: not s["session"] and not s["busy"])
    check("tray End finishes capture", not s["session"] and not s["listening"])
    if s.get("companion"):
        press("open")
    a.cmd("page meeting")
    a.wait(lambda s: s["workspaceShown"] and "capture" in s["probes"])
    a.cmd("companion")
    press("toggle")
    a.wait(lambda s: s["listening"])
    check("Start in the tray uses the live listener", panel("end") and a.state()["listening"])
    press("open")
    a.wait(lambda s: s["workspaceShown"] and not s["companion"])
    a.cmd("time segment")
    time.sleep(.5)
    close_caption()
    click("confirmQuit")
    check("End and quit closes the process after the final flush", a.ended(15), a.fate())
    meetings = [json.loads(f.read_text(encoding="utf-8")) for f in Path(a.path("meetings")).glob("*.json")]
    check("both sessions are saved exactly once", len(meetings) == 2 and all(m["transcript"] for m in meetings), len(meetings))


def main():
    app, mock = map(os.path.abspath, sys.argv[1:3])
    with tempfile.TemporaryDirectory(prefix="commit-bird-listener-") as tmp:
        a = HiddenApp("listener", app, mock, os.path.join(tmp, "desktop"), "Ctrl+Alt+Shift+F20")
        try:
            exercise(a)
        except Exception:
            print(Path(a.log).read_text(errors="replace")[-1600:])
            raise
        finally:
            a.close()


if __name__ == "__main__":
    run(main)
