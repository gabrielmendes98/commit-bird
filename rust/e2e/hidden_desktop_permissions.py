"""Windows permission regression. Only a debug build with synthetic audio
and an isolated profile accepts the denial marker. Removing the marker restores
normal Windows checks. The fixture never grants access or opens Settings.
"""
import json
import os
from pathlib import Path
import sys
import tempfile

from hidden_app import HiddenApp, check, run


def exercise(a):
    marker = Path(a.auto, "deny-microphone")
    source = Path(a.work, "Blocked.txt")
    source.write_text("Synthetic transcript that must not be imported.", encoding="utf8")
    a.env.update(COMMIT_BIRD_TEST_AUDIO="synthetic", COMMIT_BIRD_TEST_ACCESS="deny-only")

    def expect(label, pred):
        s = a.wait(pred, 10)
        if not pred(s):
            raise AssertionError(label)
        check(label, True)
        return s

    def click(name):
        if not a.click(name):
            raise AssertionError(name)

    def blocked(s):
        return s["deviceAccess"]["locked"] and {"permissionSetup", "openPrivacy", "retryAccess", "quitSetup"} <= s["probes"].keys()

    def ready(s):
        return (s["deviceAccess"]["started"] and not s["deviceAccess"]["locked"]
                and "permissionSetup" not in s["probes"])

    def commands(*lines):
        for line in lines:
            a.cmd(line)
        end = Path(a.auto, "commands.txt").stat().st_size
        # Wait for actual consumption before making a negative assertion.
        return lambda s: s["commandBytes"] >= end

    def attempt_routes():
        page = a.state()["page"]
        consumed = commands("page history", "find-meeting", "history-back", "history-forward",
                            "page settings", "page code", "start-interview", "capture",
                            "chat synthetic question", "toggle-overlay", "background", "companion",
                            "import-transcript " + str(source), "hold-meeting blocked sample")
        return expect("blocked routes stay on permission setup", lambda s:
                      consumed(s) and blocked(s) and s["page"] == page and s["workspaceShown"]
                      and not s["listening"] and not s["overlayVisible"] and not s["overlayShown"]
                      and not s["chatActive"] and not s.get("companion") and not s["meetings"]
                      and s["navigation"] == {"back": False, "forward": False})

    # A clean profile cannot start its sample until all OS grants are in place.
    settings = json.loads(a.read("settings.json"))
    original = dict(a.env)
    a.env.update(settings)
    a.env.update(AGENT_API_KEY="", STT_PROVIDER_API_KEY="", STT_PROVIDER="auto")
    os.remove(a.path("settings.json"))
    marker.touch(exist_ok=False)
    a.start()
    first = expect("a denied clean launch stays ahead of the sample", lambda s:
                   blocked(s) and not s["deviceAccess"]["started"] and "setupStart" not in s["probes"])
    if not first.get("syntheticInputs"):
        raise AssertionError("synthetic input is required")
    click("retryAccess")
    expect("retry rechecks a denial", lambda s: blocked(s) and s["deviceAccess"]["epoch"] > first["deviceAccess"]["epoch"])
    marker.unlink()
    click("retryAccess")
    expect("a clean profile can continue to the sample", lambda s: ready(s) and "setupStart" in s["probes"])
    a.kill()

    # Test old, deferred and finished profiles with saved preferences and mock keys.
    a.env = original
    a.write("settings.json", settings)
    for position in (None, "deferred", "finished"):
        if position:
            a.write("onboarding.json", {"position": position, "audio": "microphone"})
        before = a.read("onboarding.json")
        marker.touch(exist_ok=False)
        a.start()
        expect(f"{position or 'upgraded'} setup cannot bypass the launch check",
               lambda s: blocked(s) and not s["deviceAccess"]["started"] and s["hasAgentKey"] and s["hasSttKey"])
        s = attempt_routes()
        check("no session or provider call while locked", not s["session"] and not a.ask("/__requests"))
        check("the voice dock stays hidden before a grant", not s["recorder"]["dock"])
        check("denial preserves meeting setup", a.read("onboarding.json") == before)
        if position is None:
            click("quitSetup")
            if not a.ended():
                raise AssertionError("Quit from permission setup")
            check("quit works before a grant", True)
            marker.unlink()
            a.kill()
            continue
        marker.unlink()
        click("retryAccess")
        expected = "resumeSetup" if position == "deferred" else "conversation"
        expect(f"{position} progress survives granting access", lambda s:
               ready(s) and expected in s["probes"] and not s["session"] and not s["listening"])
        if position == "deferred":
            a.kill()

    # Recorded words are injected by the mock driver. No physical device runs.
    a.cmd("capture")
    expect("explicit capture starts synthetic audio", lambda s: s["syntheticInputs"] and s["listening"] and s["session"])
    words = "Confirmed before permission loss"
    a.cmd("hear " + words)
    expect("the live transcript is visible", lambda s: words in s["transcript"])
    marker.touch(exist_ok=False)
    consumed = commands("refresh-device-access")
    expect("revocation immediately stops capture and hides the overlay", lambda s:
           consumed(s) and blocked(s) and s["session"] and not s["listening"] and not s["overlayShown"]
           and words in s["transcript"])
    click("quitSetup")
    expect("quit still asks about the paused meeting", lambda s:
           "confirmQuit" in s["probes"] and "dialogCancel" in s["probes"] and "closeToTray" not in s["probes"])
    click("dialogCancel")
    expect("cancelling quit returns to permission setup", lambda s: blocked(s) and "confirmQuit" not in s["probes"])
    s = attempt_routes()
    check("blocked actions keep the confirmed transcript", s["session"] and words in s["transcript"])
    check("revocation closes the dock", not s["recorder"]["dock"])
    marker.unlink()
    click("retryAccess")
    expect("restoration leaves the recording paused", lambda s:
           ready(s) and s["session"] and not s["listening"] and not s["overlayVisible"]
           and words in s["transcript"])
    expect("restoring access restores paused controls without starting", lambda s:
           "recEdgeStop" in (s["recorder"]["dock"] or {}).get("controls", {}) and not s["listening"])
    a.cmd("capture")
    expect("only a new request resumes recording", lambda s: s["listening"] and words in s["transcript"])
    a.cmd("pause")
    expect("the resumed recording can pause normally", lambda s: s["session"] and not s["busy"] and not s["listening"])


def main():
    app, mock = map(os.path.abspath, sys.argv[1:3])
    with tempfile.TemporaryDirectory(prefix="commit-bird-permissions-") as tmp:
        a = HiddenApp("permissions", app, mock, os.path.join(tmp, "desktop"), "Ctrl+Alt+F18")
        try:
            exercise(a)
        finally:
            a.close()


if __name__ == "__main__":
    run(main)
