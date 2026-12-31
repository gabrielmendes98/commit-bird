"""Exercise call prompts on an isolated Windows desktop. Only synthetic inputs and mock APIs."""
import json
import os
from pathlib import Path
import sys
import tempfile
import time

from hidden_app import HiddenApp, check, run
from recorder_checks import browser_preview


def exercise(a):
    a.env.update(COMMIT_BIRD_TEST_AUDIO="synthetic", COMMIT_BIRD_TEST_CALLS="1")

    def activity(client):
        Path(a.auto, "call.txt").write_text(client, encoding="ascii")

    def click(name):
        assert a.click(name), name

    def visible(name, timeout=12):
        return name in a.wait(lambda s: name in s["probes"], timeout)["probes"]

    def preference(enabled):
        a.page("settings")
        click("settings:meeting")
        click("meetingDetection")
        click("saveSettings")
        a.wait(lambda s: "saveSettings" not in s["probes"])
        check("meeting detection preference saved", json.loads(a.read("workbench-settings.json")).get("meetingDetection") is enabled)
        a.page("meeting")

    activity("teams")
    a.start()
    check("an existing call is offered without waiting for a new audio event", visible("callStart"))
    s = a.state()
    check("the prompt leaves capture and the overlay off", not s["listening"] and not s["session"]
          and not s["overlayShown"] and not s["transcript"] and not os.listdir(a.path("meetings")))
    source = s["settings"]["AUDIO_SOURCE"]
    _, banner_top, _, banner_height = s["probes"]["callPrompt"]
    _, page_top, _, page_height = s["probes"]["page"]
    check("the prompt sits above the meeting", banner_height > 0 and banner_top + banner_height <= page_top)
    a.cmd("companion")
    panel = a.wait(lambda s: "dismissCall" in (s.get("companion") or {}).get("controls", {})).get("companion") or {}
    check("the tray offers a start and dismissal without recording",
          {"dismissCall", "toggle"} <= set(panel.get("controls", {})) and not a.state()["listening"])
    a.cmd("page meeting")
    a.wait(lambda s: not s.get("companion"), 3)
    click("callDismiss")
    time.sleep(4.6)
    check("a dismissal survives another scan", "callPrompt" not in a.probes() and not a.state()["session"])
    _, top, _, height = a.probes()["page"]
    check("dismissing restores the page height without moving the bottom controls",
          abs(height - page_height - banner_height) <= 2 and abs(top + height - page_top - page_height) <= 2)
    browser_preview(Path(a.auto, "call.txt"), a.state)
    check("joining from preview offers a start without recording", visible("callStart")
          and not a.state()["session"] and not a.state()["listening"])
    activity("error")
    check("an unavailable scan removes the suggestion without starting",
          "callPrompt" not in a.wait(lambda s: "callPrompt" not in s["probes"])["probes"] and not a.state()["session"])
    activity("zoom")
    check("a call beginning while open is detected", visible("callStart"))
    click("callStart")
    s = a.wait(lambda s: s["listening"] and "callPrompt" not in s["probes"])
    check("only the explicit start records using the chosen source", s["listening"] and s["session"]
          and "callPrompt" not in s["probes"] and s["settings"]["AUDIO_SOURCE"] == source)
    a.cmd("pause")
    s = a.wait(lambda s: s["session"] and not s["listening"] and not s["busy"])
    check("paused sessions cannot be restarted by detection", s["session"] and not s["listening"]
          and "callPrompt" not in s["probes"])
    a.cmd("end")
    a.wait(lambda s: not s["session"] and not s["busy"], 16)
    time.sleep(4.6)
    check("ending a recording does not prompt again during the same call",
          not a.state()["session"] and "callPrompt" not in a.probes())
    activity("teams")
    check("a later meeting appears", visible("callPrompt"))
    preference(False)
    a.kill()
    a.start()
    check("opt-out survives restart", not visible("callPrompt", 6) and not a.state()["session"])
    preference(True)
    check("enabling detects a call already in progress", visible("callStart"))
    a.kill()

    a.env["STT_PROVIDER_API_KEY"] = ""
    a.start()
    check("no transcription config offers setup instead of recording", visible("callSetup")
          and "callStart" not in a.probes() and not a.state()["session"])
    click("callSetup")
    check("setup opens transcription settings without listening",
          visible("speechProvider") and not a.state()["listening"] and a.state()["page"] == "Settings")


def main():
    app, mock = map(os.path.abspath, sys.argv[1:3])
    with tempfile.TemporaryDirectory(prefix="commit-bird-calls-") as tmp:
        a = HiddenApp("detection", app, mock, os.path.join(tmp, "desktop"), "Ctrl+Alt+F18")
        try:
            exercise(a)
        finally:
            a.close()


if __name__ == "__main__":
    run(main)
