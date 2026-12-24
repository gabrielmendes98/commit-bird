"""Runs the app on a hidden Windows desktop with Codex as the meeting assistant: a stand-in for the
CLI answers questions, a screenshot, a question about a saved meeting, notes in sections and tickets.
Also: a sign-in that is missing, an answer that is stopped, quitting during an answer, a PC without
the CLI, and the way back to OpenAI with the key that was saved.

Same rules as hidden_desktop.py: nothing appears on the screen, the real mouse and keyboard are never
touched, everything goes through posted window messages or the automation file. The real Codex is never
started: with COMMIT_BIRD_DATA_DIR set only the program in COMMIT_BIRD_CODEX can be used. The only network
address is the mock server on its own free port, and while Codex is chosen it must get nothing.
It listens to the system audio for a moment (no microphone) and sends it to the mock only, so a sound of
the PC can be in the transcript. Limits: automatic answers are not tested here, they need speech and a pause.
usage: python hidden_desktop_codex.py <app.exe> <mock.exe> <workdir>   (commit-bird-fake-cli.exe beside mock.exe)
"""
import base64, ctypes, ctypes.wintypes as wt, glob, json, os, shutil, socket, subprocess, sys, threading, time, urllib.request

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
kernel32.OpenProcess.restype = wt.HANDLE
kernel32.WaitForSingleObject.argtypes = [wt.HANDLE, wt.DWORD]
kernel32.CloseHandle.argtypes = [wt.HANDLE]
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


DESKTOP = f"commit-bird-hidden-codex-{os.getpid()}"
FAKE = os.path.join(os.path.dirname(mock), "commit-bird-fake-cli.exe")
PNG = base64.b64decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==")
results = []


def check(name, ok, detail=""):
    results.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + (f"  [{detail}]" if not ok else ""), flush=True)


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def alive(pid):
    handle = kernel32.OpenProcess(0x00100000, False, pid)
    if not handle:
        return False
    running = kernel32.WaitForSingleObject(handle, 0) == 0x102
    kernel32.CloseHandle(handle)
    return running


TICKETS = json.dumps({"tickets": [
    {"title": "Repair the sign-in form", "description": "It hangs.", "acceptance": ["It opens"], "questions": [], "excerpt": "the sign-in hangs", "repositoryIds": []},
    {"title": "Página de suporte", "description": "One page.", "acceptance": [], "questions": ["Who writes it?"], "excerpt": "one page", "repositoryIds": []}]})
# The first that fits, by what Codex is given to read.
ANSWERS = [
    ("Shorten the supplied answer", [{"wait_ms": 1800}, {"answer": "**15h**."}]),
    ("draft tickets for a software team", [{"answer": TICKETS}]),
    ("Combine these meeting note sections", [{"answer": "## Summary\n\nBoth parts, ação included."}]),
    ("Write concise Markdown meeting notes", [{"answer": "- A part of the notes"}]),
    ("HANG", [{"wait_ms": 600000}, {"answer": "too late"}]),
    ("SIGNED OUT", [{"stderr": "Error: Not logged in. Run `codex login` or set CODEX_API_KEY.\n"}, {"exit": 1}]),
    ("SECRET WORDS", [{"stderr": "the prompt was: SECRET WORDS\n"}, {"exit": 1}]),
    ("Use only the saved meetings as evidence", [{"answer": "In *Quarterly planning* you kept three goals."}]),
    ("You are answering questions from a full-screen screenshot", [{"answer": "The picture shows **one** pixel."}]),
    ("", [{"answer": "  Sim: a reunião é às **15h**. 日本\n"}]),
]


def main():
    shutil.rmtree(work, ignore_errors=True)
    auto, data, temp, programs = (os.path.join(work, name) for name in ("auto", "data", "temp it's 100% & ç", "programs"))
    for folder in (auto, temp, programs, os.path.join(data, "meetings")):
        os.makedirs(folder)
    names = ["HOTKEY", "SCREENSHOT_HOTKEY", "FULL_SCREENSHOT_HOTKEY", "STEALTH_HOTKEY", "SCREEN_ASSIST_HOTKEY", "IMPROVE_SOLUTION_HOTKEY", "CLEAR_CHAT_HOTKEY", "SETTINGS_HOTKEY"]
    names += ["OVERLAY_%s_HOTKEY" % n for n in ("TOGGLE", "LEFT", "RIGHT", "UP", "DOWN", "SCROLL_UP", "SCROLL_DOWN", "OPACITY_DOWN", "OPACITY_UP", "RESET")]
    settings = {n: "" for n in names}
    settings["shortcutVersion"] = "2"
    # Another key than the other scripts: a shortcut belongs to one program at a time.
    settings["STEALTH_HOTKEY"] = "Ctrl+Alt+F20"
    json.dump(settings, open(os.path.join(data, "settings.json"), "w"))
    json.dump({"focusHotkey": ""}, open(os.path.join(data, "workbench-settings.json"), "w"))
    for n, title, transcript in ((1, "An hour of talk", "A long talk. " * 6000), (2, "Quarterly planning", "We keep three goals.")):
        ident, started = f"{n:08d}-1111-4111-8111-111111111111", 1764230400000 + n * 86_400_000
        json.dump({"id": ident, "title": title, "startedAt": started, "endedAt": started + 3_600_000, "transcript": transcript, "notes": ""},
                  open(os.path.join(data, "meetings", ident + ".json"), "w", encoding="utf8"))
    picture = os.path.join(work, "one pixel.png")
    open(picture, "wb").write(PNG)
    codex = os.path.join(programs, "codex.exe")
    shutil.copy(FAKE, codex)
    log = os.path.join(work, "cli.jsonl")
    json.dump({"cli": "codex", "runs": [{"when": {"headless": True, "stdin_contains": text}, "steps": steps} for text, steps in ANSWERS]},
              open(os.path.join(work, "scenario.json"), "w"))

    desktop = user32.CreateDesktopW(DESKTOP, None, None, 0, 0x10000000, None)
    if not desktop or not user32.SetThreadDesktop(desktop):
        sys.exit(f"cannot create the hidden desktop: {ctypes.get_last_error()}")
    port = free_port()
    mock_proc = subprocess.Popen([mock], env=dict(os.environ, HOST="127.0.0.1", PORT=str(port), MOCK_DELAY_MS="5"), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    env = dict(os.environ, COMMIT_BIRD_AUTOMATION=auto, COMMIT_BIRD_DATA_DIR=data, AGENT_PROVIDER="openai", AGENT_API_KEY="mock-agent-key", OPENAI_API_KEY="not-a-key",
               CODEX_API_KEY="not-a-key", STT_PROVIDER="openai", STT_PROVIDER_API_KEY="mock", COMMIT_BIRD_CODEX=codex, COMMIT_BIRD_CLAUDE=os.path.join(programs, "none.exe"),
               FAKE_CLI_SCENARIO=os.path.join(work, "scenario.json"), FAKE_CLI_LOG=log, TEMP=temp, TMP=temp,
               COMMIT_BIRD_OPENAI_BASE_URL=f"http://127.0.0.1:{port}/v1", COMMIT_BIRD_GROQ_BASE_URL=f"http://127.0.0.1:{port}/openai/v1")
    si, pi = STARTUPINFOW(), PROCESS_INFORMATION()
    si.cb, si.lpDesktop = ctypes.sizeof(si), DESKTOP

    def start(env):
        for name in ("state.json", "commands.txt"):
            if os.path.exists(os.path.join(auto, name)):
                os.remove(os.path.join(auto, name))
        block = ctypes.create_unicode_buffer("\0".join(f"{k}={v}" for k, v in sorted(env.items(), key=lambda kv: kv[0].upper())) + "\0\0")
        if not kernel32.CreateProcessW(app, None, None, None, False, 0x400 | 0x08000000, block, work, ctypes.byref(si), ctypes.byref(pi)):
            mock_proc.kill()
            sys.exit(f"cannot start the app: {ctypes.get_last_error()}")
        return wait(lambda s: s["settings"] and workspace(), 20)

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

    def wait(pred, timeout=10):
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

    def until(pred, timeout=10):
        end = time.time() + timeout
        while time.time() < end and not pred():
            time.sleep(0.05)
        return pred()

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

    def press(name):
        x, y, w, h = wait(lambda s: name in s["probes"])["probes"][name]
        at = (int(y + h / 2) & 0xFFFF) << 16 | (int(x + w / 2) & 0xFFFF)
        for msg, wparam in ((0x0200, 0), (0x0201, 1), (0x0202, 0)):
            user32.PostMessageW(workspace(), msg, wparam, at)
            time.sleep(0.1)

    def starts():
        """What the stand-in was started with, oldest first."""
        if not os.path.exists(log):
            return []
        lines = [json.loads(line) for line in open(log, encoding="utf8") if line.endswith("\n")]
        return [line for line in lines if line["event"] == "start"]

    def asked():
        """What the mock of the services got."""
        return json.loads(urllib.request.urlopen(f"http://127.0.0.1:{port}/__requests", timeout=5).read())

    def left():
        return glob.glob(os.path.join(glob.escape(temp), "commit-bird-meeting-*"))

    def save(**changes):
        values = dict(state()["settings"], **changes)
        cmd("save-settings " + ";".join(f"{k}={v}" for k, v in values.items()))

    def clis(s):
        return {c["cli"]: c["path"] for c in s["code"]["clis"]}

    def ask(line, pred=lambda s: True, timeout=15):
        """One question, until its end; also how often the stand-in was started for it."""
        before = len(starts())
        cmd(line)
        until(lambda: len(starts()) > before, 5)
        s = wait(lambda s: not s["busy"] and pred(s), timeout)
        return s, starts()[before:]

    try:
        s = start(env)
        # ---- OpenAI stays the default; Codex is a choice in Settings
        check("a PC without a choice uses OpenAI", s["settings"]["AGENT_PROVIDER"] == "openai" and s["agentReady"] and s["hasAgentKey"], s["settings"]["AGENT_PROVIDER"])
        cmd("page settings")
        s = wait(lambda s: "agentKey" in s["probes"])
        check("its key is on the page, the CLI is not", "agentKey" in s["probes"] and "checkPrograms" not in s["probes"], sorted(s["probes"]))
        save(AGENT_PROVIDER="codex", AGENT_MODEL="cli-default")
        s = wait(lambda s: s["settings"]["AGENT_PROVIDER"] == "codex" and "checkPrograms" in s["probes"] and clis(s))
        check("Codex can be saved without its own key", s["settings"]["AGENT_PROVIDER"] == "codex" and s["settings"]["AGENT_MODEL"] == "cli-default" and not s["notice"]["error"], s["notice"])
        check("the page shows the CLI instead of a key", "checkPrograms" in s["probes"] and "agentKey" not in s["probes"], sorted(s["probes"]))
        check("... and where it is", clis(s).get("codex") == codex, clis(s))
        check("the assistant is ready, and the saved key is still there", s["agentReady"] and s["hasAgentKey"] and not s["configurationError"], s["configurationError"])
        stored = json.load(open(os.path.join(data, "settings.json"), encoding="utf8"))
        check("the choice is in the settings file, no key is", stored["AGENT_PROVIDER"] == "codex" and "mock-agent-key" not in json.dumps(stored), stored.get("AGENT_PROVIDER"))
        check("choosing it starts nothing", not starts(), starts())
        cmd("page meeting")

        # ---- a question
        question = 'Quando é a reunião? "aspas" & %PATH%'
        s, runs = ask("chat " + question, lambda s: s["latestReply"])
        check("a question is answered by Codex", s["latestReply"] == "Sim: a reunião é às **15h**. 日本" and s["status"] == "Answer", (s["status"], s["overlayText"]))
        check("... with one start", len(runs) == 1, len(runs))
        run = runs[0]
        given = json.dumps(run["args"])
        check("the question goes over stdin and never into the command line", "Quando é a reunião?" in run["stdin"] and "Quando" not in given and run["args"][-1] == "-", run["args"])
        off = ["apps", "plugins", "hooks", "multi_agent", "image_generation", "shell_tool", "unified_exec", "code_mode_host", "view_image"]
        check("every tool is off, and it can only read", all(f"features.{name}=false" in run["args"] for name in off) and run["args"][:3] == ["exec", "--sandbox", "read-only"] and "web_search=disabled" in run["args"], run["args"])
        check("no model is named when Codex chooses", "--model" not in run["args"], run["args"])
        secret = [name for name in run["env"] if name.upper().startswith(("OPENAI_", "AGENT_", "STT_", "COMMIT_BIRD_", "GROQ_")) or name.upper() == "CODEX_API_KEY"]
        check("no key and no setting of ours reaches it", not secret, secret)
        check("it has a folder of its own and no window", "commit-bird-meeting-" in run["cwd"] and not run["console_window"], run["cwd"])
        # ---- reply edits use only the answer and never replace the actual turn
        original, turns = s["latestReply"], s["conversation"]
        cmd("type-workspace Keep this unsent")
        wait(lambda s: s["question"] == "Keep this unsent")
        press("saveReply")
        s = wait(lambda s: "unsaveReply" in s["probes"])
        check("Save keeps the original without an agent call", s["savedAnswerCount"] == 1 and len(starts()) == 1)
        press("shortenReply")
        wait(lambda s: s["shortening"] and "stopShortening" in s["probes"])
        press("stopShortening")
        s = wait(lambda s: not s["busy"] and "shortenReply" in s["probes"])
        check("stopping a rewrite leaves the draft and answer alone", s["displayedReply"] == original and
              s["question"] == "Keep this unsent" and s["conversation"] == turns and not s["shortening"])
        before = len(starts())
        press("shortenReply")
        s = wait(lambda s: "restoreReply" in s["probes"] and not s["busy"])
        check("Shorten changes the display only", s["displayedReply"] == "**15h**." and
              s["latestReply"] == original and s["conversation"] == turns and s["question"] == "Keep this unsent")
        rewrite = starts()[-1]
        check("a rewrite sends only the answer", len(starts()) == before + 1 and original in rewrite["stdin"]
              and "Quando" not in rewrite["stdin"] and "Keep this unsent" not in rewrite["stdin"] and not rewrite["images"])
        press("saveReply")
        s = wait(lambda s: s["savedAnswerCount"] == 2 and "unsaveReply" in s["probes"])
        check("the shortened version is saved independently", s["savedAnswerCount"] == 2)
        press("restoreReply")
        s = wait(lambda s: s["displayedReply"] == original and "unsaveReply" in s["probes"])
        check("Restore shows the original without calling Codex again", s["displayedReply"] == original and len(starts()) == before + 1)
        press("unsaveReply")
        s = wait(lambda s: s["savedAnswerCount"] == 1 and "saveReply" in s["probes"])
        saved = json.load(open(os.path.join(data, "saved-answers.json"), encoding="utf8"))
        check("unsaving the original keeps only the short text on disk", len(saved) == 1
              and saved[0]["text"] == "**15h**." and set(saved[0]) == {"id", "text", "savedAt"})
        press("shortenReply")
        s = wait(lambda s: "restoreReply" in s["probes"] and "unsaveReply" in s["probes"])
        check("the short version is cached for this answer", s["displayedReply"] == "**15h**." and len(starts()) == before + 1)
        cmd("type-workspace ")
        s, runs = ask("chat And where?", lambda s: len(s["conversation"]) == 2)
        check("the next question knows the one before", "Quando é a reunião?" in runs[0]["stdin"] and "And where?" in runs[0]["stdin"], len(s["conversation"]))

        check("a new turn clears the previous edit and uses the full answer", original in runs[0]["stdin"]
              and s["displayedReply"] == s["latestReply"] and s["savedAnswerCount"] == 1)
        # ---- a screenshot
        s, runs = ask(f"screenshot-file {picture}", lambda s: "pixel" in s["overlayText"])
        check("a screenshot is answered", s["overlayText"] == "The picture shows **one** pixel.", (s["status"], s["overlayText"]))
        check("... and the picture is the one that was taken", runs and runs[0]["images"] == [len(PNG)], runs and runs[0]["images"])

        # ---- saved meetings: a question, notes in sections, tickets
        cmd("page history")
        wait(lambda s: len(s["meetings"]) == 2)
        s, runs = ask("ask-first-meeting Which goals?", lambda s: "three goals" in (s["historyAnswer"] or ""))
        check("a question about a saved meeting has its text", runs and "We keep three goals." in runs[0]["stdin"], runs and runs[0]["stdin"][-300:])
        check("... and its answer is on that page", s["historyAnswer"] == "In *Quarterly planning* you kept three goals.", s["historyAnswer"])
        before = len(starts())
        cmd("open-first-meeting")
        cmd("notes-first-meeting")
        s = wait(lambda s: s["meetings"][0]["hasNotes"], 20)
        check("notes are written and saved", s["meetings"][0]["hasNotes"] and len(starts()) == before + 1, (s["meetings"], len(starts()) - before))
        before = len(starts())
        cmd("create-tickets")
        s = wait(lambda s: len(s["tickets"]) == 2, 20)
        check("tickets come from its JSON", [t["title"] for t in s["tickets"]] == ["Repair the sign-in form", "Página de suporte"] and len(starts()) == before + 1, (s["tickets"], s["notice"]))

        # ---- what goes wrong is said, and nothing of the conversation is in it
        done = len(s["conversation"])
        s, _ = ask("chat SIGNED OUT", lambda s: s["status"] == "Error")
        check("a missing sign-in says what to do", s["overlayText"] == "Codex is not signed in. Open Codex, sign in, then try again.", s["overlayText"])
        s, _ = ask("chat SECRET WORDS", lambda s: s["status"] == "Error" and "connection" in s["overlayText"])
        check("another error repeats nothing that was said", s["status"] == "Error" and "SECRET" not in s["overlayText"], s["overlayText"])
        check("... and the conversation is as before", len(s["conversation"]) == done, (done, len(s["conversation"])))

        # ---- changing layouts while waiting must leave one cancellable request
        cmd("page meeting")
        wait(lambda s: "meetingLayout" in s["probes"])
        before = len(starts())
        cmd("chat HANG on this one")
        until(lambda: len(starts()) > before)
        pid = starts()[-1]["pid"]
        check("an answer is on its way", state()["busy"] and alive(pid) and len(left()) == 1, (state()["busy"], left()))
        for option, layout in [("layoutSplit", "liveSplit"), ("layoutSpeaker", "speakerFocus")]:
            press("meetingLayout")
            press(option)
            s = wait(lambda s: s["meetingLayout"] == layout and "stopChat" in s["probes"])
            check(layout + " preserves the one pending Codex request", s["meetingLayout"] == layout
                  and s["busy"] and alive(pid) and len(starts()) == before + 1 and "stopChat" in s["probes"])
        press("stopChat")
        s = wait(lambda s: not s["busy"], 5)
        check("Stop ends it at once", not s["busy"] and s["overlayText"] == "Response stopped.", (s["busy"], s["overlayText"]))
        check("... with the program and its files", until(lambda: not alive(pid) and not left(), 5), (alive(pid), left()))
        s, _ = ask("chat And now?", lambda s: s["status"] == "Answer")
        check("the next question works", "15h" in s["overlayText"], s["overlayText"])
        check("OpenAI was never asked while Codex was chosen", not asked(), [r.get("path") for r in asked()])

        # ---- quitting during an answer
        before = len(starts())
        cmd("chat HANG until the end")
        until(lambda: len(starts()) > before)
        pid, me = starts()[-1]["pid"], pi.dwProcessId
        cmd("quit")
        check("quitting ends the answer too", until(lambda: not alive(me) and not alive(pid), 15), (alive(me), alive(pid)))
        check("... and leaves no file of the question", not left(), left())

        s = start(env)
        check("Speaker focus survives restart", s["meetingLayout"] == "speakerFocus", s["meetingLayout"])

        cmd("page history")
        press("openSavedAnswers")
        press("readAnswer0")
        s = wait(lambda s: "copySaved0" in s["probes"])
        check("saved answers survive restart and can be read", s["savedAnswerCount"] == 1 and "answersBack" in s["probes"])
        press("removeSaved0")
        press("confirmAction")
        s = wait(lambda s: s["savedAnswerCount"] == 0)
        check("removing an answer leaves the recorded meetings alone", s["savedAnswerCount"] == 0 and len(s["meetings"]) == 2)
        press("answersBack")
        cmd("page meeting")

        # ---- a session: what was said goes with a question, and the notes come by themselves
        cmd("capture")
        s = wait(lambda s: s["listening"], 15)
        check("listening starts with Codex as the agent", s["listening"], (s["status"], s["overlayText"]))
        cmd("pause")
        wait(lambda s: s["session"] and not s["listening"] and not s["busy"], 12)
        cmd("hear Ana: the release moves to Thursday.")
        wait(lambda s: "Thursday" in s["transcript"])
        s, runs = ask("chat When?", lambda s: s["latestReply"])
        check("a question in a session has what was said", runs and "the release moves to Thursday" in runs[0]["stdin"] and "Thursday" not in json.dumps(runs[0]["args"]), runs and runs[0]["stdin"][-300:])
        before = len(starts())
        cmd("end")
        until(lambda: len(starts()) > before)
        saved = lambda: [m for m in (json.load(open(f, encoding="utf8")) for f in glob.glob(os.path.join(data, "meetings", "*.json"))) if "Ana: the release" in m["transcript"]]
        check("the meeting is saved with notes by Codex", until(lambda: saved() and saved()[0]["notes"], 15) and saved()[0]["notes"] == "- A part of the notes", saved())
        check("... and its transcript is whole", saved() and saved()[0]["transcript"].endswith("Ana: the release moves to Thursday."), saved())
        for path in glob.glob(os.path.join(data, "meetings", "*.json")):
            if "Ana: the release" in open(path, encoding="utf8").read():
                os.remove(path)
        me = pi.dwProcessId
        cmd("quit")
        until(lambda: not alive(me), 8)

        # ---- a PC without Codex
        os.rename(codex, codex + ".away")
        s = start(env)
        check("the choice is there after a restart", s["settings"]["AGENT_PROVIDER"] == "codex" and s["agentReady"], s["settings"]["AGENT_PROVIDER"])
        cmd("chat Anybody?")
        s = wait(lambda s: s["status"] == "Error" and not s["busy"])
        check("a missing CLI says what to do", s["overlayText"] == "Codex was not found on this PC. Install it, then check again in Settings.", s["overlayText"])
        check("listening is not blocked by it", not s["configurationError"] and s["hasSttKey"], s["configurationError"])
        cmd("page settings")
        s = wait(lambda s: "checkPrograms" in s["probes"] and clis(s))
        check("Settings says that it is not there", "codex" in clis(s) and clis(s)["codex"] is None, clis(s))
        os.rename(codex + ".away", codex)
        press("checkPrograms")
        s = wait(lambda s: clis(s).get("codex"))
        check("Check again finds it after it was installed", clis(s).get("codex") == codex, clis(s))
        cmd("page meeting")
        s, _ = ask("chat And now?", lambda s: s["status"] == "Answer")
        check("... and it answers without a restart", "15h" in s["overlayText"], s["overlayText"])

        # ---- a long meeting, in sections
        before = len(starts())
        for ident in glob.glob(os.path.join(data, "meetings", "00000002-*.json")):
            os.remove(ident)
        cmd("page history")
        cmd("search An hour")
        wait(lambda s: s["meetings"] and s["meetings"][0]["title"] == "An hour of talk")
        cmd("notes-first-meeting")
        s = wait(lambda s: s["meetings"][0]["hasNotes"], 30)
        runs = starts()[before:]
        check("a long meeting is read in sections and combined", s["meetings"][0]["hasNotes"] and len(runs) == 3 and "Combine these meeting note sections" in runs[-1]["stdin"], len(runs))
        saved = json.load(open(glob.glob(os.path.join(data, "meetings", "00000001-*.json"))[0], encoding="utf8"))
        check("... and the result is what is saved", saved["notes"] == "## Summary\n\nBoth parts, ação included.", saved["notes"])

        # ---- back to OpenAI
        before = len(starts())
        save(AGENT_PROVIDER="openai", AGENT_MODEL="gpt-4.1-mini")
        wait(lambda s: s["settings"]["AGENT_PROVIDER"] == "openai")
        cmd("chat Hello again")
        s = wait(lambda s: s["status"] == "Answer" and not s["busy"] and "15h" not in s["overlayText"])
        check("back to OpenAI with the key that was saved", s["hasAgentKey"] and s["status"] == "Answer" and len(asked()) >= 1 and len(starts()) == before, (s["status"], s["overlayText"][:80]))
        check("nothing of any question is left on the disk", not left(), left())
        cmd("quit")
        until(lambda: not alive(pi.dwProcessId), 8)
    finally:
        if alive(pi.dwProcessId):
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
