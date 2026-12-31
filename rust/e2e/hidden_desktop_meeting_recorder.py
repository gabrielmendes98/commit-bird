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
            if part == "dock":
                controls = p.get("controls", {})
                if p.get("expanded"):
                    if p["rect"][2] < 300 or controls.get("collapse", [0])[0] < 240:
                        return False
                elif controls.get("mic", [999])[0] > 12:
                    return False
            return p.get("shown") and name in p.get("controls", {})
        s = a.wait(available, 12)
        if not available(s):
            raise AssertionError((name, s.get("recorder"), s.get("notice"), a.fate()))
        return panel(s, part)

    def press(name, part="desk", right=False):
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
        for message, button in ([(0x204, 2), (0x205, 0)] if right else [(0x201, 1), (0x202, 0)]):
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

    def check_menu():
        menu = control("collapse", "dock")
        # Native resize must also resize the GPUI viewport. A stale viewport
        # leaves the close button and the recording action outside the strip.
        controls = menu["controls"]
        check("menu uses its full width and all buttons fit",
              controls["collapse"][0] > 245 and all(
                  x >= 0 and y >= 0 and x + width <= 305 and y + height <= 217
                  for x, y, width, height in controls.values()), controls)
        return menu

    def dismiss_window():
        hwnd = control("recTranscript")["hwnd"]
        user32.PostMessageW(hwnd, 0x10, 0, 0)
        wait("native close releases the recorder", lambda s: not panel(s, "desk"))

    a.start()
    initial = control("mic", "dock")
    check("one small microphone is ready at launch", initial["shown"] and not initial["expanded"]
          and initial["rect"][2] < 130 and not a.state()["listening"]
          and 0 < initial["controls"]["mic"][0] < 12, initial)
    control("recStart", "card")
    check("browser call offers listening without capture", not a.state()["session"])
    press("recDismiss", "card")
    wait("one dismissal hides both offers", lambda s: not panel(s, "card") and "callStart" not in s["probes"])
    press("mic", "dock")
    control("start", "dock")
    menu = check_menu()
    check("the invitation can be dismissed without losing the dock", menu["hwnd"] == initial["hwnd"]
          and menu["expanded"] and menu["rect"][2] > initial["rect"][2] and not a.state()["session"], (initial, menu))
    press("collapse", "dock")
    control("mic", "dock")
    check("opening and closing controls never starts capture", not a.state()["session"])
    press("mic", "dock")
    hwnd = control("start", "dock")["hwnd"]
    user32.PostMessageW(hwnd, 0x100, 0x1B, 1)
    user32.PostMessageW(hwnd, 0x101, 0x1B, 1)
    wait("Escape returns to idle", lambda s: "mic" in panel(s, "dock")["controls"] and not s["session"])
    press("mic", "dock")
    hwnd = control("start", "dock")["hwnd"]
    # Simulate activation and loss of focus without touching the user's desktop.
    user32.PostMessageW(hwnd, 0x06, 1, 0)
    time.sleep(.2)
    user32.PostMessageW(hwnd, 0x06, 0, 0)
    wait("losing focus collapses controls without capture", lambda s:
         "mic" in panel(s, "dock")["controls"] and not s["session"])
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
    control("recExpand", "dock")
    check("compact leaves the same audio active", a.state()["listening"] and not panel(a.state(), "desk")["shown"])
    press("recExpand", "dock")
    control("recEnd")
    a.cmd("pause")
    wait("outside pause keeps the same note", lambda s: not s["busy"] and not s["listening"] and s["session"] and state(s)["tab"] == "transcript")
    a.cmd("capture")
    wait("outside resume returns to the listener", lambda s: s["listening"])
    press("recCompact")
    press("recEdgeStop", "dock")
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
    wait("stealth closes the private window and dock", lambda s: s["stealth"] and not panel(s,"desk") and not panel(s,"dock"))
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
    press("recEdgeStop", "dock")
    wait("a failed local edit cannot keep audio running after dock Stop", lambda s:
         not s["busy"] and not s["listening"] and s["session"] and state(s)["error"])
    press("recEnd")
    check("the recorder preserves the same unsaved edit", state(a.state())["dirty"] and a.state()["session"])
    press("recDiscard")
    press("recDiscard")
    wait("discard restores the last saved values", lambda s: not state(s)["dirty"] and not state(s)["error"])
    press("recEnd")
    wait("recorder stop opens the new summary", lambda s: state(s).get("ready") and not s["session"])
    check("new capture does not inherit the previous title or private text",
          len(list(saved.parent.glob("*.json"))) == 2 and
          all("only-local-714" not in f.read_text("utf8") and "Release review" not in f.read_text("utf8")
              for f in saved.parent.glob("*.json") if f != saved))
    dismiss_window()
    press("mic", "dock", right=True)
    press("microphone", "dock")
    wait("mic selects microphone only without starting", lambda s: s["meetingAudio"] == "microphone" and not s["session"])
    press("system", "dock")
    wait("system selects desktop audio only without starting", lambda s: s["meetingAudio"] == "system" and not s["session"])
    press("both", "dock")
    check("right click offers both inputs before starting", not a.state()["session"] and a.state()["meetingAudio"] == "both")
    press("start", "dock")
    wait("dock starts a live recorder without a call invitation", lambda s: s["listening"]
         and panel(s, "desk").get("shown") and not panel(s, "dock")["expanded"] and not panel(s, "card"))
    a.cmd("hear One dock session.")
    wait("one live checkpoint receives speech", lambda s: "One dock session" in s["transcript"])
    wait("both selected input meters are present", lambda s:
         {"micWave", "systemWave"} <= set(panel(s, "dock")["controls"]))
    checkpoint, = path.parent.glob("*.json")
    dismiss_window()
    press("mic", "dock")
    check_menu()
    press("pause", "dock")
    wait("the dock pauses the same recording", lambda s: not s["busy"] and not s["listening"] and s["session"])
    check("a pause removes live meters", not {"micWave", "systemWave"}.intersection(control("mic", "dock")["controls"]))
    press("mic", "dock")
    press("resume", "dock")
    wait("resume keeps earlier words", lambda s: s["listening"] and "One dock session" in s["transcript"])
    press("mic", "dock")
    press("open", "dock")
    control("recTranscript")
    check("opening the recorder reuses the checkpoint", list(path.parent.glob("*.json")) == [checkpoint])
    press("mic", "dock")
    press("stop", "dock")
    wait("menu stop returns to a single idle microphone and saved summary", lambda s: not s["session"]
         and state(s).get("ready") and "mic" in panel(s,"dock")["controls"]
         and "recEdgeStop" not in panel(s,"dock")["controls"], 18)
    check("the dock saved exactly one extra meeting", len(list(saved.parent.glob("*.json"))) == 3)
    press("mic", "dock")
    press("history", "dock")
    wait("saved meetings open without a new recording", lambda s: s["page"] == "History" and not s["session"])
    dock = control("mic", "dock")
    x, y, width, height = dock["controls"]["grip"]
    for message, button, dy in [(0x200, 0, 0), (0x201, 1, 0), (0x200, 1, -90), (0x202, 0, 0)]:
        point = int(x + width / 2) | (int(y + height / 2 + dy) & 0xffff) << 16
        user32.PostMessageW(dock["hwnd"], message, button, point)
        time.sleep(.14)
    wait("dragging the grip moves the dock and saves its location", lambda s:
         panel(s, "dock")["rect"][1] < dock["rect"][1] - 60 and Path(a.data, "voice-dock.json").exists())
    moved_y = control("mic", "dock")["rect"][1]
    a.kill()
    a.env["STT_PROVIDER_API_KEY"] = ""
    a.start()
    check("the dock remembers its location after restart", abs(control("mic", "dock")["rect"][1] - moved_y) < 5)
    press("recStart", "card")
    wait("an unconfigured card routes to transcription setup without recording", lambda s:
         s["page"] == "Settings" and "speechProvider" in s["probes"] and not s["session"] and not panel(s,"card"))
    a.page("meeting")
    press("mic", "dock")
    press("setup", "dock")
    wait("dock setup does not open a device", lambda s: s["page"] == "Settings"
         and "speechProvider" in s["probes"] and not s["session"] and not s["listening"])
    a.cmd("quit")
    check("the idle dock does not keep the process alive", a.ended(12))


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
