"""A synthetic browser call in a disposable profile, clipboard and Windows desktop."""
import json
import os
from pathlib import Path
import sys
import tempfile
import time

from hidden_app import HiddenApp, check, run, user32


def exercise(a):
    a.env.update(COMMIT_BIRD_TEST_AUDIO="synthetic", COMMIT_BIRD_TEST_CALLS="1")
    activity = Path(a.auto, "call.txt")
    activity.write_text("browser", encoding="ascii")

    def panel(s, part):
        return (s.get("recorder") or {}).get(part) or {}

    def state(s):
        return panel(s, "state")

    def wait(label, pred, timeout=10):
        s = a.wait(pred, timeout)
        check(label, bool(pred(s)))
        if not pred(s):
            raise AssertionError((s.get("recorder"), s.get("notice"), a.fate()))
        return s

    def control(name, part="desk"):
        def available(s):
            p = panel(s, part)
            return p.get("shown") and name in p.get("controls", {})
        s = a.wait(available, 12)
        if not available(s):
            raise AssertionError((name, s.get("recorder"), s.get("notice"), a.fate()))
        return panel(s, part)

    def press(name, part="desk"):
        # A newly shown recorder can still be laying out its first frame.
        # Recheck the hover target before sending a single down/up pair.
        deadline = time.monotonic() + 12
        while time.monotonic() < deadline:
            p = control(name, part)
            bounds = p["controls"][name]
            x, y, width, height = bounds
            point = int(x + width / 2) | int(y + height / 2) << 16
            user32.PostMessageW(p["hwnd"], 0x200, 0, point)
            time.sleep(.13)
            now = panel(a.state(), part)
            if (now.get("shown") and now.get("hwnd") == p["hwnd"]
                    and now.get("controls", {}).get(name) == bounds):
                break
        else:
            raise AssertionError(f"{name} did not settle in the recorder")
        for message, button in [(0x201, 1), (0x202, 0)]:
            user32.PostMessageW(p["hwnd"], message, button, point)
            time.sleep(.13)
        time.sleep(.13)

    def enter(name, text):
        press(name)
        hwnd = control(name)["hwnd"]
        for c in text:
            user32.PostMessageW(hwnd, 0x0102, ord(c), 1)
            time.sleep(.025)
        time.sleep(.65)

    def dismiss_window():
        hwnd = control("recTranscript")["hwnd"]
        user32.PostMessageW(hwnd, 0x10, 0, 0)
        wait("native close releases the recorder", lambda s: not panel(s, "desk"))

    a.start()
    control("recStart", "card")
    check("browser call offers listening without capture", not a.state()["session"])
    press("recDismiss", "card")
    wait("one dismissal hides both offers", lambda s: not panel(s, "card") and "callStart" not in s["probes"])
    activity.write_text("teams", encoding="ascii")
    press("recStart", "card")
    wait("one listener and one live recorder", lambda s: s["listening"] and state(s).get("tab") == "transcript"
         and panel(s, "desk").get("shown") and not panel(s, "card"))
    a.cmd("hear Launch on Friday.")
    wait("speech arrives in the recorder", lambda s: state(s).get("matches") == 1)
    press("recFile")
    enter("recTitle", "Release review")
    enter("recFolder", "Roadmap")
    press("recFileDone")
    press("recThoughts")
    enter("recPrivate", "only-local-714")
    a.cmd(r"hear Launch on Friday.\n\nSam owns the rollout.")
    wait("typing does not replace incoming words", lambda s: "Sam" in s["transcript"] and not state(s)["dirty"])
    path, = (Path(a.data) / "interrupted-captures").glob("*.json")
    local = json.loads(path.read_text("utf8"))["review"]
    check("one checkpoint includes title, filing and thoughts", local.get("draft_title") == "Release review"
          and local.get("folder") == "Roadmap" and local.get("private_notes") == "only-local-714")
    dismiss_window()
    check("closing the window leaves capture running", a.state()["listening"])
    assert a.click("openRecorder")
    control("recThoughts")
    check("reopening does not start another capture", len(list(path.parent.glob("*.json"))) == 1)
    press("recSummary")
    check("no premature recap", not state(a.state())["ready"])
    press("recTranscript")
    before = a.ask("/__requests")
    press("recFind")
    enter("recQuery", "sam")
    check("local transcript filter matches one line", state(a.state())["matches"] == 1)
    press("recClear")
    check("search does not use the assistant", a.ask("/__requests") == before)
    press("recLang")
    press("English")
    wait("explicit translation returns", lambda s: state(s).get("translated"))
    press("recLang")
    press("recOff")
    wait("switching off clears translation", lambda s: not state(s)["translated"])
    press("recCatch")
    wait("what did I miss returns an answer", lambda s: state(s).get("answered"))
    enter("recQuestion", "Who owns rollout?")
    press("recAsk")
    wait("typed question is answered", lambda s: state(s).get("answered"))
    enter("recQuestion", "/")
    press("recActions")
    wait("slash actions returns an answer", lambda s: state(s).get("answered"))
    press("recCompact")
    control("recExpand", "card")
    check("compact leaves the same audio active", a.state()["listening"] and not panel(a.state(), "desk")["shown"])
    press("recExpand", "card")
    control("recEnd")
    a.cmd("pause")
    wait("outside pause keeps the same note", lambda s: not s["busy"] and not s["listening"] and s["session"] and state(s)["tab"] == "transcript")
    a.cmd("capture")
    wait("outside resume returns to the listener", lambda s: s["listening"])
    press("recCompact")
    press("recEdgeStop", "card")
    wait("edge stop opens the saved summary", lambda s: state(s).get("ready") and state(s)["tab"] == "summary"
         and panel(s,"desk").get("shown") and not s["session"], 18)
    saved, = Path(a.data, "meetings").glob("*.json")
    m = json.loads(saved.read_text("utf8"))
    check("one manual title and one local folder survive automatic recap", m["title"] == "Release review"
          and m["review"]["folder"] == "Roadmap" and "draft_title" not in m["review"])
    check("only the local record contains private thoughts", m["review"]["private_notes"] == "only-local-714"
          and "only-local-714" not in json.dumps(a.ask("/__requests")) + m["notes"] + m["transcript"])
    a.page("transcript")
    press("recShare")
    press("recMarkdown")
    wait("Markdown excludes private notes", lambda s: "Launch on Friday" in (s.get("transcriptClipboard") or "")
         and "only-local-714" not in s["transcriptClipboard"])
    press("recShare")
    press("recRef")
    wait("local link points at the same meeting", lambda s: s.get("transcriptClipboard") == "commitbird:meeting/" + m["id"])
    press("recMore")
    press("recManage")
    wait("manage opens the saved recap", lambda s: s["page"] == "History" and "meetingMore" in s["probes"])
    dismiss_window()
    a.cmd("review-click meetingMore")
    wait("saved menu offers the recorder", lambda s: "openSavedRecorder" in s["probes"])
    a.cmd("review-click openSavedRecorder")
    wait("reopen saved summary without a capture", lambda s: state(s).get("ready") and not s["session"])
    press("recHistory")
    wait("all notes opens local history", lambda s: s["page"] == "History" and "meetingMore" not in s["probes"])
    a.cmd("stealth")
    wait("stealth closes the private window", lambda s: s["stealth"] and not panel(s,"desk"))
    a.cmd("stealth")
    wait("restoring the app keeps the private window closed", lambda s: not s["stealth"] and not panel(s,"desk"))
    a.page("meeting")
    a.cmd("capture")
    wait("manual recording remains in the workspace", lambda s: s["listening"] and not panel(s, "desk"))
    assert a.click("openRecorder")
    a.cmd("hear Next conversation.")
    control("recEnd")
    press("recFile")
    enter("recFolder", "x" * 61)
    wait("oversized folder reports an unsaved edit", lambda s: state(s).get("error"))
    press("recEnd")
    wait("a failed local edit cannot keep audio running", lambda s:
         not s["busy"] and not s["listening"] and s["session"] and state(s)["error"])
    press("recDiscard")
    press("recDiscard")
    wait("discard restores the last saved values", lambda s: not state(s)["dirty"] and not state(s)["error"])
    press("recEnd")
    wait("recorder stop opens the new summary", lambda s: state(s).get("ready") and not s["session"])
    check("new capture does not inherit the previous title or private text",
          len(list(saved.parent.glob("*.json"))) == 2 and
          all("only-local-714" not in f.read_text("utf8") and "Release review" not in f.read_text("utf8")
              for f in saved.parent.glob("*.json") if f != saved))
    a.kill()
    a.env["STT_PROVIDER_API_KEY"] = ""
    a.start()
    press("recStart", "card")
    wait("an unconfigured card routes to transcription setup without recording", lambda s:
         s["page"] == "Settings" and "speechProvider" in s["probes"] and not s["session"] and not panel(s,"card"))


def main():
    app, mock = map(os.path.abspath, sys.argv[1:3])
    with tempfile.TemporaryDirectory(prefix="commit-bird-recorder-") as tmp:
        a = HiddenApp("meeting-recorder", app, mock, os.path.join(tmp, "desktop"), "Ctrl+Alt+F18")
        try:
            exercise(a)
        finally:
            a.close()


if __name__ == "__main__":
    run(main)
