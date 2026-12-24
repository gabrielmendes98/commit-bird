"""One-click interviews use synthetic inputs, a local AI mock and an isolated desktop."""
import json
import os
import sys
import tempfile

from hidden_app import HiddenApp, check, run


def exercise(a):
    def expect(name, condition):
        s = a.wait(condition)
        check(name, condition(s), a.notice(s))
        return s

    a.env["COMMIT_BIRD_TEST_AUDIO"] = "synthetic"
    settings = dict(json.loads(a.read("settings.json")), AUDIO_SOURCE="both", AUTO_ANSWER="off")
    a.write("settings.json", settings)
    a.write("meeting-modes.json", {"selected": "coding-interview", "custom": []})
    s = a.start()
    if not s.get("syntheticInputs") or not s["stealthAvailable"]:
        raise AssertionError("The isolated audio and restore shortcut must be available")
    a.page("meeting")
    expect("both meeting starts are available", lambda s: "startInterview" in s["probes"] and "capture" in s["probes"])
    check("the normal meeting preferences are in use", s["selectedMode"] == "coding-interview"
          and s["meetingAudio"] == "both" and not s["autoAnswerEnabled"])
    # Last time the user dismissed the widget. An interview must still show a recording indicator.
    if not s["overlayShown"]:
        a.cmd("toggle-overlay")
        a.wait(lambda s: s["overlayShown"])
    a.cmd("toggle-overlay")
    expect("the overlay starts dismissed", lambda s: not s["overlayShown"])
    if not a.click("startInterview"):
        raise AssertionError("Start Interview did not accept a click")
    s = expect("one click starts recording in Stealth", lambda s: s["session"] and s["listening"]
               and s["stealth"] and not s["workspaceShown"] and s["overlayShown"])
    check("Interview uses system audio and auto-answer", s["selectedMode"] == "interview"
          and s["meetingAudio"] == "system" and s["autoAnswerEnabled"])
    check("the overlay explains the configured restore shortcut", "F19" in s["overlayText"])
    saved = json.loads(a.read("settings.json"))
    check("no interview settings are written to disk", json.loads(a.read("meeting-modes.json"))["selected"] == "coding-interview"
          and saved["AUTO_ANSWER"] == "off" and saved["AUDIO_SOURCE"] == "both")
    a.cmd("stealth")
    expect("restore keeps recording and updates the composer", lambda s: s["workspaceShown"] and s["listening"]
           and not s["stealth"] and s["composerMode"] == "interview")
    a.cmd("start-interview")
    a.cmd("pause")
    expect("a repeated start cannot end a session", lambda s: not s["busy"] and not s["listening"]
           and s["session"] and s["selectedMode"] == "interview")
    a.cmd("start-interview")
    a.cmd("mode behavioral-interview")
    expect("a paused interview keeps its temporary mode selector", lambda s: s["composerMode"] == "behavioral-interview"
           and s["session"] and not s["listening"] and not s["stealth"])
    a.cmd("capture")
    expect("resume keeps the interview audio settings", lambda s: s["listening"] and s["autoAnswerEnabled"]
           and s["meetingAudio"] == "system" and not s["stealth"])
    a.cmd("stealth")
    a.wait(lambda s: s["stealth"])
    a.cmd("end")
    expect("ending restores the previous preferences without exposing the workspace", lambda s:
           not s["session"] and not s["busy"] and s["stealth"] and not s["workspaceShown"]
           and s["selectedMode"] == "coding-interview" and not s["autoAnswerEnabled"] and s["meetingAudio"] == "both")
    a.cmd("stealth")
    expect("restoring shows the original mode", lambda s: s["workspaceShown"] and s["composerMode"] == "coding-interview")
    a.cmd("capture")
    expect("ordinary listening is unaffected", lambda s: s["listening"] and not s["stealth"]
           and s["meetingAudio"] == "both" and not s["autoAnswerEnabled"])
    a.cmd("end")
    a.wait(lambda s: not s["session"])
    a.kill()
    a.write("settings.json", dict(settings, STEALTH_HOTKEY=""))
    a.start()
    a.page("meeting")
    a.cmd("chat How do I prepare for a design interview?")
    expect("an existing conversation has an interview shortcut", lambda s: s["conversation"]
           and not s["busy"] and "startInterview" in s["probes"])
    if not a.click("startInterview"):
        raise AssertionError("The interview shortcut did not accept a click")
    expect("no recording if there is no way out of Stealth", lambda s: not s["stealthAvailable"]
           and not s["listening"] and not s["stealth"] and "Stealth shortcut" in a.notice(s))
    a.kill()
    a.write("settings.json", settings)
    a.env["AGENT_API_KEY"] = ""
    a.start()
    a.cmd("start-interview")
    expect("missing AI setup leaves the workspace visible and audio off", lambda s: s["stealthAvailable"]
           and not s["agentReady"] and s["workspaceShown"] and not s["listening"] and not s["stealth"]
           and "AI provider" in a.notice(s) and s["selectedMode"] == "coding-interview")


def main():
    app, mock = map(os.path.abspath, sys.argv[1:3])
    with tempfile.TemporaryDirectory(prefix="interview-") as tmp:
        a = HiddenApp("interview", app, mock, os.path.join(tmp, "test"), "Ctrl+Alt+Shift+F19")
        try:
            exercise(a)
        finally:
            a.close()


if __name__ == "__main__":
    run(main)
