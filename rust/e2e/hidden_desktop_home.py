"""Runs the app on a hidden Windows desktop and presses the Home pages: the session panel, the main
button of Meeting, the times of the transcript, a long saved meeting, files that take time to read, a mode
of one's own, and at the end the same app without a key for the agent.

Same rules as hidden_desktop.py: nothing appears on the screen, the real mouse and keyboard are never
touched, everything goes through posted window messages or the automation file, and the only network
address is the mock server on its own free port. One check listens to the system audio for a few
seconds (no microphone) and sends it to the mock only.
Limits: a hidden desktop has no screen capture, so this does not prove how the pages look; the file
dialog is not driven, and a file cannot be dropped with posted messages: both lead to the same
`Store::add_files` that the command `add-context` uses.
usage: python hidden_desktop_home.py <app.exe> <mock.exe> <workdir>
"""
import ctypes, ctypes.wintypes as wt, json, os, shutil, socket, subprocess, sys, threading, time, zlib

app, mock, work = (os.path.abspath(p) for p in sys.argv[1:4])
user32, kernel32 = ctypes.WinDLL("user32", use_last_error=True), ctypes.WinDLL("kernel32", use_last_error=True)
user32.CreateDesktopW.restype = wt.HANDLE
user32.CreateDesktopW.argtypes = [wt.LPCWSTR, wt.LPCWSTR, ctypes.c_void_p, wt.DWORD, wt.DWORD, ctypes.c_void_p]
user32.SetThreadDesktop.argtypes = [wt.HANDLE]
user32.CloseDesktop.argtypes = [wt.HANDLE]
user32.PostMessageW.argtypes = [wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM]
user32.GetWindowLongW.argtypes = [wt.HWND, ctypes.c_int]
user32.IsWindowVisible.argtypes = [wt.HWND]
user32.SetWindowPos.argtypes = [wt.HWND, wt.HWND, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, wt.UINT]
user32.GetWindowThreadProcessId.argtypes = [wt.HWND, ctypes.POINTER(wt.DWORD)]
ENUM = ctypes.WINFUNCTYPE(wt.BOOL, wt.HWND, wt.LPARAM)
user32.EnumDesktopWindows.argtypes = [wt.HANDLE, ENUM, wt.LPARAM]


class STARTUPINFOW(ctypes.Structure):
    _fields_ = [("cb", wt.DWORD), ("lpReserved", wt.LPWSTR), ("lpDesktop", wt.LPWSTR), ("lpTitle", wt.LPWSTR),
                ("dwX", wt.DWORD), ("dwY", wt.DWORD), ("dwXSize", wt.DWORD), ("dwYSize", wt.DWORD),
                ("dwXCountChars", wt.DWORD), ("dwYCountChars", wt.DWORD), ("dwFillAttribute", wt.DWORD),
                ("dwFlags", wt.DWORD), ("wShowWindow", wt.WORD), ("cbReserved2", wt.WORD),
                ("lpReserved2", ctypes.c_void_p), ("hStdInput", wt.HANDLE), ("hStdOutput", wt.HANDLE), ("hStdError", wt.HANDLE)]


class PROCESS_INFORMATION(ctypes.Structure):
    _fields_ = [("hProcess", wt.HANDLE), ("hThread", wt.HANDLE), ("dwProcessId", wt.DWORD), ("dwThreadId", wt.DWORD)]


DESKTOP = f"commit-bird-hidden-home-{os.getpid()}"
# The longest stop of the window that is allowed, in milliseconds.
STOP = 50
results = []


def check(name, ok, detail=""):
    results.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + (f"  [{detail}]" if not ok else ""), flush=True)


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


SPEECH = ("So the release stays paused until the payment retries pass in staging, and we look at it again on Thursday at ten. "
          "Priya has the fix in review, Marco writes the short timeline for support today. "
          "The customers who were charged twice have their money back, all but two, and I call those two this afternoon. "
          "I also want one page that says what support can answer and what it has to hand over. ")


def speech(length):
    """An hour of a meeting: paragraphs of about 600 characters, each with a number of its own."""
    parts, size = [], 0
    while size < length:
        parts.append(f"Part {len(parts) + 1}. " + (SPEECH * 2)[:590].rsplit(" ", 1)[0] + ".")
        size += len(parts[-1]) + 2
    return "\n\n".join(parts)


def pdf(path, pages, drawing):
    """A PDF that takes its time: a few words on every page, between many numbers to read."""
    objects = ["<< /Type /Catalog /Pages 2 0 R >>", None, "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>"]
    kids = []
    noise = b"\n".join(b"%d %d m %d %d l S" % (n % 600, n % 800, n % 599, n % 799) for n in range(drawing))
    for page in range(pages):
        stream = zlib.compress(noise + b"\nBT /F1 12 Tf 72 720 Td (Budget page %d is 500 dollars) Tj ET" % (page + 1), 1)
        objects.append(b"<< /Length %d /Filter /FlateDecode >>\nstream\n" % len(stream) + stream + b"\nendstream")
        kids.append(len(objects) + 1)
        objects.append(f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> /Contents {len(objects)} 0 R >>")
    objects[1] = f"<< /Type /Pages /Count {pages} /Kids [{' '.join(f'{k} 0 R' for k in kids)}] >>"
    out, places = bytearray(b"%PDF-1.4\n"), []
    for n, body in enumerate(objects):
        places.append(len(out))
        out += b"%d 0 obj\n" % (n + 1) + (body if isinstance(body, bytes) else body.encode()) + b"\nendobj\n"
    table = len(out)
    out += b"xref\n0 %d\n0000000000 65535 f \n" % (len(objects) + 1) + b"".join(b"%010d 00000 n \n" % at for at in places)
    out += b"trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n" % (len(objects) + 1, table)
    open(path, "wb").write(out)


def main():
    shutil.rmtree(work, ignore_errors=True)
    auto, data, files = (os.path.join(work, name) for name in ("auto", "data", "files"))
    for folder in (auto, files, os.path.join(data, "meetings")):
        os.makedirs(folder)
    names = ["HOTKEY", "SCREENSHOT_HOTKEY", "FULL_SCREENSHOT_HOTKEY", "STEALTH_HOTKEY", "SCREEN_ASSIST_HOTKEY", "IMPROVE_SOLUTION_HOTKEY", "CLEAR_CHAT_HOTKEY", "SETTINGS_HOTKEY"]
    names += ["OVERLAY_%s_HOTKEY" % n for n in ("TOGGLE", "LEFT", "RIGHT", "UP", "DOWN", "SCROLL_UP", "SCROLL_DOWN", "OPACITY_DOWN", "OPACITY_UP", "RESET")]
    settings = {n: "" for n in names}
    settings["shortcutVersion"] = "2"
    # Another key than the other scripts: a shortcut belongs to one program at a time.
    settings["STEALTH_HOTKEY"] = "Ctrl+Alt+F21"
    json.dump(settings, open(os.path.join(data, "settings.json"), "w"))
    json.dump({"focusHotkey": ""}, open(os.path.join(data, "workbench-settings.json"), "w"))

    def meeting(n, title, transcript, notes):
        ident = f"{n:08d}-1111-4111-8111-111111111111"
        started = 1764230400000 + n * 86_400_000
        json.dump({"id": ident, "title": title, "startedAt": started, "endedAt": started + 3_600_000, "transcript": transcript, "notes": notes},
                  open(os.path.join(data, "meetings", ident + ".json"), "w", encoding="utf8"))
    long = speech(60_000)
    # Two that take some seconds to read, a small one, and two that cannot be read.
    pdf(os.path.join(files, "big budget.pdf"), 24, 40_000)
    pdf(os.path.join(files, "not wanted.pdf"), 24, 40_000)
    open(os.path.join(files, "small.txt"), "w").write("The launch is on Friday.")
    open(os.path.join(files, "broken.docx"), "wb").write(b"this is no archive")
    open(os.path.join(files, "picture.png"), "wb").write(b"\x89PNG")
    meeting(1, "Quarterly planning", "We keep three goals.", "## Goals\n\n- **Fewer** retries\n- One support page")
    meeting(2, "Interview: backend engineer", "Okay, how did you get to this design?", "")
    meeting(3, "An hour of talk", long, "")

    desktop = user32.CreateDesktopW(DESKTOP, None, None, 0, 0x10000000, None)
    if not desktop or not user32.SetThreadDesktop(desktop):
        sys.exit(f"cannot create the hidden desktop: {ctypes.get_last_error()}")
    port = free_port()
    mock_proc = subprocess.Popen([mock], env=dict(os.environ, HOST="127.0.0.1", PORT=str(port), MOCK_DELAY_MS="5"), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    env = dict(os.environ, COMMIT_BIRD_AUTOMATION=auto, COMMIT_BIRD_DATA_DIR=data, AGENT_PROVIDER="openai", AGENT_API_KEY="mock",
               STT_PROVIDER="openai", STT_PROVIDER_API_KEY="mock", COMMIT_BIRD_OPENAI_BASE_URL=f"http://127.0.0.1:{port}/v1", COMMIT_BIRD_GROQ_BASE_URL=f"http://127.0.0.1:{port}/openai/v1")
    si, pi = STARTUPINFOW(), PROCESS_INFORMATION()
    si.cb, si.lpDesktop = ctypes.sizeof(si), DESKTOP

    def start(env):
        block = ctypes.create_unicode_buffer("\0".join(f"{k}={v}" for k, v in sorted(env.items(), key=lambda kv: kv[0].upper())) + "\0\0")
        if not kernel32.CreateProcessW(app, None, None, None, False, 0x400 | 0x08000000, block, work, ctypes.byref(si), ctypes.byref(pi)):
            mock_proc.kill()
            sys.exit(f"cannot start the app: {ctypes.get_last_error()}")
    start(env)

    def cmd(line):
        with open(os.path.join(auto, "commands.txt"), "a", encoding="utf8") as f:
            f.write(line + chr(10))

    def state():
        for _ in range(30):
            try:
                return json.load(open(os.path.join(auto, "state.json"), encoding="utf8"))
            except Exception:
                time.sleep(0.05)
        return {}

    def wait(pred, timeout=8):
        end = time.time() + timeout
        while time.time() < end:
            s = state()
            try:
                if pred(s):
                    return s
            except Exception:
                pass
            time.sleep(0.05)
        return state()

    def workspace():
        found = []

        @ENUM
        def cb(h, _):
            p = wt.DWORD()
            user32.GetWindowThreadProcessId(h, ctypes.byref(p))
            if p.value == pi.dwProcessId and user32.IsWindowVisible(h) and not user32.GetWindowLongW(h, -20) & 0x8:
                found.append(h)
            return True
        user32.EnumDesktopWindows(desktop, cb, 0)
        return found[0] if found else None

    def lp(x, y):
        return (int(y) & 0xFFFF) << 16 | (int(x) & 0xFFFF)

    def post(msg, wparam, lparam, pause):
        user32.PostMessageW(workspace(), msg, wparam, lparam)
        time.sleep(pause)

    def click(x, y):
        post(0x0200, 0, lp(x, y), 0.15)
        post(0x0201, 1, lp(x, y), 0.1)
        post(0x0202, 0, lp(x, y), 0.4)

    def middle(name):
        x, y, w, h = wait(lambda s: name in s["probes"])["probes"][name]
        return x + w / 2, y + h / 2

    def press(name):
        click(*middle(name))

    def redraw():
        """Draws all of the window, so every place is the one of the layout that is there now."""
        resize(1281, 800)
        resize(1280, 800)

    def type_text(text):
        for c in text:
            post(0x0102, ord(c), 1, 0.02)
        time.sleep(0.4)

    def key(vk):
        post(0x0100, vk, 1, 0.05)
        post(0x0101, vk, 0xC0000001, 0.3)

    def ring_on(s, name):
        """Whether the ring of the keyboard focus is drawn round this element."""
        places = s["probes"]
        return "focusRing" in places and name in places and all(abs(a - b) <= 4 for a, b in zip(places["focusRing"], places[name]))

    def tab_to(name, most=60):
        """Whether Tab reaches it. Places inside the conversation are only known from a frame that drew
        it, and it is kept while nothing in it changes: another size of the window draws all of it."""
        for _ in range(most):
            key(0x09)
            s = state()
            if "focusRing" not in s["probes"]:
                # Both, because the size it already has draws nothing.
                resize(1281, 800)
                resize(1280, 800)
                s = state()
            if ring_on(s, name):
                return True
        return False

    def files_of(s):
        return [f["name"] for f in s["contextFiles"]]

    def resize(w, h):
        user32.SetWindowPos(workspace(), None, 0, 0, w, h, 0x2 | 0x4 | 0x10)
        time.sleep(0.5)

    def stops(act):
        """How long the window did not answer while this was done, longest first, in milliseconds."""
        cmd("time clear")
        cmd("time stops on")
        time.sleep(0.4)
        act()
        cmd("time stops off")
        s = wait(lambda s: s["times"]["ms"].get("stops"), 4)
        return sorted((round(ms) for ms in s["times"]["ms"].get("stops", [0])), reverse=True)

    try:
        s = wait(lambda s: s.get("overlayRect"), 20)
        check("the app runs on the hidden desktop", bool(s.get("overlayRect")) and workspace(), s)
        resize(1280, 800)

        # ---- the Meeting page before a session
        cmd("page meeting")
        s = wait(lambda s: {"capture", "meetingAudio", "suggestions", "findMeeting"} <= set(s["probes"]), 6)
        check("Meeting has Start listening, an audio selector and meeting search",
              {"capture", "submitChat", "meetingAudio", "suggestions", "findMeeting", "nav-history", "nav-projects"} <= set(s["probes"]), sorted(s["probes"]))
        check("the source starts at the saved default", s["meetingAudio"] == "system", s["meetingAudio"])
        for source in ("microphone", "both", "system"):
            press("meetingAudio")
            press("audio:" + source)
            s = wait(lambda s: s["meetingAudio"] == source)
            check("selecting " + source + " leaves capture off and the saved default alone",
                  s["meetingAudio"] == source and not s["listening"] and s["settings"]["AUDIO_SOURCE"] == "system", s["meetingAudio"])
        press("suggestions")
        s = wait(lambda s: {"example0", "example1", "example2"} <= set(s["probes"]))
        check("the three suggested questions are available together", {"example0", "example1", "example2"} <= set(s["probes"]), sorted(s["probes"]))
        widths = {round(s["probes"][f"example{n}"][2]) for n in range(3)}
        check("... the questions have one width", len(widths) == 1, widths)
        check("nothing is written, so Ask AI is not the main button", s["askFirst"] is False, s["askFirst"])
        press("example1")
        s = wait(lambda s: s["question"], 4)
        check("an example fills the field and is not sent", s["question"] == "Summarize what was said" and s["conversation"] == [] and not s["busy"] and s["askFirst"], (s["question"], s["conversation"], s["busy"], s["askFirst"]))
        cmd("type-workspace ")
        s = wait(lambda s: not s["question"] and not s["askFirst"], 4)
        check("without words the main button is Listen again", s["question"] == "" and s["askFirst"] is False, (s["question"], s["askFirst"]))
        press("question")
        type_text("zqx")
        s = wait(lambda s: s["askFirst"], 4)
        check("written words make Ask AI the main button", s["question"] == "zqx" and s["askFirst"], (s["question"], s["askFirst"]))
        cmd("type-workspace ")
        cmd("page transcript")
        s = wait(lambda s: "openMeeting" in s["probes"], 5)
        check("the empty transcript leads back to Meeting", {"transcript", "openMeeting", "copyTranscript"} <= set(s["probes"]), sorted(s["probes"]))
        press("openMeeting")
        s = wait(lambda s: "findMeeting" in s["probes"], 5)
        check("opening Meeting does not start capture", s["page"] == "Meeting" and not s["listening"], s["page"])
        check("the sidebar has no recent meeting shortcuts", not any(p.startswith("recentMeeting") for p in s["probes"]))
        press("findMeeting")
        wait(lambda s: "meeting1" in s["probes"], 5)
        press("meeting1")
        s = wait(lambda s: "meetingDetail" in s["probes"], 6)
        check("a last meeting opens", s["page"] == "History" and "meetingDetail" in s["probes"], (s["page"], sorted(s["probes"])))
        check("the list of recent meetings is not beside the same meetings", not [name for name in s["probes"] if name.startswith("recentMeeting")], sorted(s["probes"]))

        # ---- a session is controlled in the panel, on every page
        cmd("page meeting")
        press("capture")
        s = wait(lambda s: s["listening"] and "sessionEnd" in s["probes"] and "capture" not in s["probes"], 10)
        check("while listening the bar at the top is gone and the panel controls the session",
              s["listening"] and {"sessionPause", "sessionEnd"} <= set(s["probes"]) and "capture" not in s["probes"], (s["listening"], s["overlayText"], sorted(s["probes"])))
        page, talk = s["probes"]["page"], s["probes"]["conversation"]
        check("the conversation starts under the header", talk[1] == page[1], (page, talk))
        cmd("page transcript")
        wait(lambda s: s["page"] == "Transcript", 4)
        press("sessionPause")
        s = wait(lambda s: not s["listening"] and not s["busy"], 12)
        check("Pause on another page pauses it", s["session"] and not s["listening"], (s["session"], s["listening"], s["overlayText"]))
        before = s["transcript"]
        cmd("hear The first thing is the budget.")
        s = wait(lambda s: "budget" in s["transcript"], 4)
        first = s["transcript"]
        time.sleep(1.1)
        cmd("hear The first thing is the budget. And the second one?\\n\\nThe release.")
        s = wait(lambda s: "release" in s["transcript"], 4)
        joined = "The first thing is the budget. And the second one?\n\nThe release."
        check("the transcript is what was heard, to the letter", first.endswith("The first thing is the budget.") and s["transcript"].endswith(joined) and "\n\n".join(t for t in (before, joined) if t) == s["transcript"], (before, s["transcript"]))
        s = wait(lambda s: "transcriptStart" in s["probes"], 4)
        start_block, words = s["probes"].get("transcriptStart"), s["probes"]["transcript"]
        check("the transcript begins with a block that says so, inside the page", start_block and words[1] <= start_block[1] < words[1] + words[3], (start_block, words))
        times = dict(s["heardAt"])
        check("... and the times of its parts are kept beside it", len(times) >= 2 and sorted(times) == list(times) and max(times.values()) - min(times.values()) >= 1000, s["heardAt"])
        press("sessionPause")
        s = wait(lambda s: s["listening"], 10)
        check("the same button resumes it", s["listening"], s["overlayText"])
        press("sessionEnd")
        s = wait(lambda s: not s["session"] and not s["busy"], 15)
        check("Ending the session brings back Start listening", not s["session"] and not s["listening"], (s["session"], s["overlayText"]))
        cmd("page meeting")
        s = wait(lambda s: "capture" in s["probes"], 5)
        check("... as before", "capture" in s["probes"] and "sessionEnd" not in s["probes"], sorted(s["probes"]))

        # ---- messages by keyboard
        cmd("newchat")
        for question in ("Is this the first?", "And this the second?"):
            cmd("chat " + question)
            wait(lambda s: len(s["conversation"]) and s["conversation"][-1]["q"] == question and not s["busy"], 20)
        wait(lambda s: "copyReply" in s["probes"], 5)
        press("question")
        check("Tab reaches the button under the newest answer", tab_to("copyReply"), sorted(state()["probes"]))
        check("Tab reaches the copy button of an older message", tab_to("copyMessage"), sorted(state()["probes"]))

        # ---- the same two turns and unsent draft through every meeting layout
        cmd("type-workspace Keep this draft")
        before = wait(lambda s: s["question"] == "Keep this draft")
        check("Conversation is the default", before["meetingLayout"] == "conversation", before["meetingLayout"])
        press("meetingLayout")
        key(0x1B)
        check("Escape dismisses the layout picker", "layoutSplit" not in state()["probes"])
        for choice, value in [("layoutSplit", "liveSplit"), ("layoutSpeaker", "speakerFocus"), ("layoutConversation", "conversation")]:
            press("meetingLayout")
            press(choice)
            s = wait(lambda s: s["meetingLayout"] == value and "copyReply" in s["probes"])
            check(value + " keeps the draft, both turns and audio choice",
                  s["meetingLayout"] == value and s["question"] == before["question"] and s["conversation"] == before["conversation"]
                  and s["meetingAudio"] == before["meetingAudio"] and not s["listening"] and not s["busy"], sorted(s["probes"]))
            check(value + " shows Shorten and Save", "shortenReply" in s["probes"] and "saveReply" in s["probes"], sorted(s["probes"]))
            if value == "liveSplit":
                redraw()
                press("saveReply")
                s = wait(lambda s: s["savedAnswerCount"] == 1 and "unsaveReply" in s["probes"])
                check("the split saves an answer", s["savedAnswerCount"] == 1, (s["savedAnswerCount"], s["notice"], s["probes"].get("saveReply"), s["probes"].get("unsaveReply")))
                press("unsaveReply")
                wait(lambda s: s["savedAnswerCount"] == 0)
                press("shortenReply")
                s = wait(lambda s: not s["busy"] and s["notice"] and "No shorter" in s["notice"]["text"], 8)
                check("a longer mock provider response leaves the draft and original intact", s["question"] == before["question"] and s["conversation"] == before["conversation"] and s["displayedReply"] == before["latestReply"] and "No shorter" in (s["notice"] or {}).get("text", ""), s["notice"])
                resize(940, 620)
                press("splitTranscript")
                s = wait(lambda s: "copyReply" not in s["probes"])
                check("compact split switches to transcript", "splitChat" in s["probes"] and "copyReply" not in s["probes"])
                press("splitChat")
                resize(1280, 800)
                s = wait(lambda s: "wideSplit" in s["probes"] and "splitChat" not in s["probes"])
                check("wide split returns with both panes", "wideSplit" in s["probes"] and s["chat"]["messages"] == 4, sorted(s["probes"]))
            if value == "speakerFocus":
                press("earlierConversation")
                s = wait(lambda s: "copyMessage" in s["probes"])
                check("earlier conversation expands", "copyMessage" in s["probes"])
                press("earlierConversation")
        cmd("type-workspace ")

        # ---- saved meetings: one field that searches, one that says what it asks
        cmd("page history")
        s = wait(lambda s: "meeting0" in s["probes"], 6)
        check("the field at the foot says how many meetings it asks", s["askName"] == f"Ask these {len(s['meetings'])} meetings", (s["askName"], len(s["meetings"])))
        press("historySearch")
        type_text("retries")
        s = wait(lambda s: len(s["meetings"]) == 2, 5)
        check("a search asks what it found", s["askName"] == "Ask these 2 meetings", (s["askName"], s["meetings"]))
        type_text("zqx")
        s = wait(lambda s: not s["meetings"] and "historyQuestion" not in s["probes"], 5)
        check("without a match there is nothing to ask", s["askName"] is None and "historyQuestion" not in s["probes"], (s["askName"], sorted(s["probes"])))
        for _ in range(len("retrieszqx")):
            key(0x08)
        wait(lambda s: "meeting0" in s["probes"], 5)
        press("meeting0")
        wait(lambda s: "meetingMore" in s["probes"], 5)
        check("an open meeting is asked by itself", state()["askName"] == "Ask about this meeting", state()["askName"])
        press("meetingMore")
        s = wait(lambda s: "deleteMeeting" in s["probes"], 4)
        check("the rarer things are in a menu", {"copyMeetingTranscript", "deleteMeeting"} <= set(s["probes"]), sorted(s["probes"]))
        key(0x1B)
        s = wait(lambda s: "deleteMeeting" not in s["probes"], 4)
        check("Escape closes it and deletes nothing", "deleteMeeting" not in s["probes"] and "meetingDetail" in s["probes"], sorted(s["probes"]))
        press("meetingBack")
        wait(lambda s: "meeting0" in s["probes"], 4)

        # ---- a long saved meeting
        cmd("page history")
        wait(lambda s: "meeting0" in s["probes"])

        def open_it():
            # By its name: when the PC plays a sound, the session above was saved too and is the first.
            press(f"meeting{[m['title'] for m in state()['meetings']].index('An hour of talk')}")
            wait(lambda s: "meetingDetail" in s["probes"], 8)
            time.sleep(0.5)

        def scroll_it():
            for n in range(40):
                cmd(f"scroll-main {n * 400}")
                time.sleep(0.11)
        idle = stops(lambda: time.sleep(1.5))
        opening, scrolling = stops(open_it), stops(scroll_it)
        print("stops in ms: idle", idle[:3], "opening", opening[:4], "scrolling", scrolling[:6], flush=True)
        check("an hour of transcript opens without a stop", opening[0] <= STOP, opening[:4])
        check("... and scrolls without one", scrolling[0] <= STOP, scrolling[:6])
        s = wait(lambda s: s["said"]["guessed"] == 0, 5)
        check("every paragraph was measured meanwhile", s["said"]["paragraphs"] >= len(long.split("\n\n")) and s["said"]["guessed"] == 0, s["said"])

        # ---- files are read in the background
        cmd("page context")
        wait(lambda s: "chooseFiles" in s["probes"], 5)
        names = ["big budget.pdf", "small.txt", "broken.docx"]

        def read_them():
            for name in names:
                cmd("add-context " + os.path.join(files, name))
            s = wait(lambda s: len(s["contextReading"]) == 3 and "stopReading2" in s["probes"], 5)
            check("every file has a row while it is read", s["contextReading"] == names and {"stopReading0", "stopReading1", "stopReading2", "addContext"} <= set(s["probes"]), (s["contextReading"], files_of(s), sorted(s["probes"])))
            cmd("chat Does it answer while a file is read?")
            s = wait(lambda s: s["conversation"] and "while a file" in s["conversation"][-1]["q"] and not s["busy"], 20)
            check("the assistant answers while a file is read", "big budget.pdf" in s["contextReading"] and not s["busy"], (s["contextReading"], s["conversation"][-1]))
            wait(lambda s: not s["contextReading"], 60)
        reading = stops(read_them)
        print("stops in ms: reading", reading[:4], flush=True)
        check("the window does not stop while files are read", reading[0] <= STOP, reading[:4])
        s = state()
        check("the files keep the order they were added in", files_of(s) == names, files_of(s))
        errors = [f["error"] for f in s["contextFiles"]]
        check("a file that cannot be read says why, the others do not", errors[:2] == [None, None] and errors[2], s["contextFiles"])
        cmd("add-context " + os.path.join(files, "not wanted.pdf"))
        cmd("add-context " + os.path.join(files, "picture.png"))
        # The row below the three files. A state from the last reading still has its own stopReading0.
        wait(lambda s: {"stopReading0", "removeFile2"} <= set(s["probes"]) and s["probes"]["stopReading0"][1] > s["probes"]["removeFile2"][1], 5)
        press("stopReading0")
        s = wait(lambda s: not s["contextReading"], 30)
        check("a file can be left out while it is read", "not wanted.pdf" not in files_of(s), files_of(s))
        # It was being read when it was left out: it must not come back when the thread is done.
        cmd("add-context " + os.path.join(files, "small.txt"))
        time.sleep(3)
        s = state()
        check("... and stays out", "not wanted.pdf" not in files_of(s) and files_of(s).count("small.txt") == 1, files_of(s))
        check("Tab reaches the bin of a file", tab_to("removeFile1"), sorted(s["probes"]))
        press("removeFile0")
        s = wait(lambda s: "big budget.pdf" not in files_of(s), 5)
        check("the bin takes a file out", "big budget.pdf" not in files_of(s) and "small.txt" in files_of(s), files_of(s))
        long_name = "The whole plan of the year with every open question " * 3 + ".txt"
        open(os.path.join(files, long_name), "w").write("The plan.")
        cmd("add-context " + os.path.join(files, long_name))
        s = wait(lambda s: long_name in files_of(s) and f"removeFile{files_of(s).index(long_name)}" in s["probes"], 10)
        bins = [s["probes"].get(f"removeFile{n}") for n in range(len(files_of(s)))]
        check("a long file name does not push its bin", long_name in files_of(s) and all(bins) and len({round(b[0]) for b in bins}) == 1, (files_of(s), bins))

        # ---- a mode of one's own is deleted from a menu, and not without a question
        cmd("page modes")
        s = wait(lambda s: "modeName" in s["probes"], 6)
        check("a mode that comes with the app has no menu", "modeMore" not in s["probes"] and "modeDelete" not in s["probes"], sorted(s["probes"]))
        modes = s["modes"]
        press("newMode")
        type_text("Zqx")
        press("modeSave")
        s = wait(lambda s: len(s["modes"]) == len(modes) + 1, 6)
        own = next((mode for mode in s["modes"] if mode not in modes), None)
        check("a new mode is saved", own is not None, s["modes"])
        press(f"mode:{own}")
        wait(lambda s: "modeMore" in s["probes"], 5)

        def ask_to_delete():
            press("modeMore")
            wait(lambda s: "modeDelete" in s["probes"], 4)
            press("modeDelete")
            return wait(lambda s: "confirmAction" in s["probes"], 4)
        s = ask_to_delete()
        check("Delete mode is in its menu and asks first", "confirmAction" in s["probes"] and own in s["modes"], sorted(s["probes"]))
        key(0x1B)
        s = wait(lambda s: "confirmAction" not in s["probes"], 4)
        check("Escape keeps the mode", "confirmAction" not in s["probes"] and own in s["modes"], s["modes"])
        ask_to_delete()
        press("confirmAction")
        s = wait(lambda s: own not in s["modes"], 5)
        check("... and the answer deletes it", s["modes"] == modes, s["modes"])

        # ---- without a key for the agent: the message box waits for it, and listening works
        kernel32.TerminateProcess(pi.hProcess, 0)
        kernel32.WaitForSingleObject(pi.hProcess, 5000)
        auto, data = os.path.join(work, "auto2"), os.path.join(work, "data2")
        for folder in (auto, data):
            os.makedirs(folder)
        json.dump(settings, open(os.path.join(data, "settings.json"), "w"))
        json.dump({"focusHotkey": ""}, open(os.path.join(data, "workbench-settings.json"), "w"))
        start(dict(env, COMMIT_BIRD_AUTOMATION=auto, COMMIT_BIRD_DATA_DIR=data, AGENT_API_KEY=""))
        wait(lambda s: s.get("overlayRect"), 20)
        resize(1280, 800)
        cmd("page meeting")
        s = wait(lambda s: {"bannerSettings", "capture", "question"} <= set(s["probes"]), 8)
        check("without a key for the agent the app says so", not s["hasAgentKey"] and s["hasSttKey"] and s["configurationError"], (s["hasAgentKey"], s["hasSttKey"], s["configurationError"]))
        check("... in the message box, where Open settings stands for Ask AI",
              {"bannerSettings", "question"} <= set(s["probes"]) and not {"submitChat", "chatScreen", "modeSelect"} & set(s["probes"])
              and s["probes"]["bannerSettings"][1] > s["probes"]["conversation"][1] + s["probes"]["conversation"][3], sorted(s["probes"]))
        check("... and no line of its own above the conversation", s["probes"]["conversation"][1] == s["probes"]["page"][1], (s["probes"]["page"], s["probes"]["conversation"]))
        press("question")
        type_text("zqx")
        s = wait(lambda s: s["question"] == "zqx", 4)
        check("a question can be written until then", s["question"] == "zqx", s["question"])
        press("capture")
        s = wait(lambda s: s["listening"] and "sessionEnd" in s["probes"], 10)
        check("Listen works without that key", s["listening"] and s["session"] and "capture" not in s["probes"], (s["listening"], s["overlayText"], sorted(s["probes"])))
        press("sessionEnd")
        s = wait(lambda s: not s["session"] and not s["busy"], 15)
        check("... and ends", not s["session"] and not s["listening"], (s["session"], s["overlayText"]))
        wait(lambda s: "bannerSettings" in s["probes"], 5)
        press("bannerSettings")
        s = wait(lambda s: s["page"] == "Settings", 5)
        check("the button leads to Settings", s["page"] == "Settings", s["page"])
    finally:
        kernel32.TerminateProcess(pi.hProcess, 0)
        mock_proc.kill()
        user32.CloseDesktop(desktop)
    print(f"{sum(results)}/{len(results)} checks passed", flush=True)


def run_checks():
    try:
        main()
    except BaseException:
        # A script that breaks off has not passed.
        results.append(False)
        raise


# SetThreadDesktop needs a thread that owns no windows.
t = threading.Thread(target=run_checks)
t.start()
t.join()
sys.exit(0 if results and all(results) else 1)
