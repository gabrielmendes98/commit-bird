"""Runs the app on a hidden Windows desktop and checks the workbench (Meeting focus, projects,
tickets), above all that it never gets in the way of the meeting assistant.

Same rules as hidden_desktop.py: nothing appears on the screen, the real mouse and keyboard
are never touched, everything goes through posted window messages or the automation file,
and the only network address is the mock server on its own free port. The shortcuts of the
main settings are blank except one unused combination that stealth needs; the Meeting focus
shortcut is another unused combination. One check records the system audio for a few
seconds (no microphone) and sends it to the mock only.
Limits: a hidden desktop has no screen capture, so this does not prove how the pages look;
native folder and confirm dialogs are not driven; posted messages carry no modifier keys,
so the shortcut is checked with the message Windows sends for a registered one.
usage: python hidden_desktop_workbench.py <app.exe> <mock.exe> <workdir>
"""
import ctypes, ctypes.wintypes as wt, json, os, shutil, socket, subprocess, sys, threading, time, uuid

app, mock, work = (os.path.abspath(p) for p in sys.argv[1:4])
user32, kernel32 = ctypes.WinDLL("user32", use_last_error=True), ctypes.WinDLL("kernel32", use_last_error=True)
user32.CreateDesktopW.restype = wt.HANDLE
user32.CreateDesktopW.argtypes = [wt.LPCWSTR, wt.LPCWSTR, ctypes.c_void_p, wt.DWORD, wt.DWORD, ctypes.c_void_p]
user32.SetThreadDesktop.argtypes = [wt.HANDLE]
user32.CloseDesktop.argtypes = [wt.HANDLE]
user32.PostMessageW.argtypes = [wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM]
user32.GetWindowLongW.argtypes = [wt.HWND, ctypes.c_int]
user32.IsWindowVisible.argtypes = [wt.HWND]
user32.GetClassNameW.argtypes = [wt.HWND, wt.LPWSTR, ctypes.c_int]
user32.SetWindowPos.argtypes = [wt.HWND, wt.HWND, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, wt.UINT]
user32.ClientToScreen.argtypes = [wt.HWND, ctypes.POINTER(wt.POINT)]
user32.SendMessageTimeoutW.argtypes = [wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM, wt.UINT, wt.UINT, ctypes.c_void_p]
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


# One hidden desktop for each run, so that two scripts can run at the same time.
DESKTOP = f"commit-bird-hidden-workbench-{os.getpid()}"
FOCUS_HOTKEY = "Ctrl+Alt+Shift+F23"
# The id `global_hotkey` registers for it: modifiers << 16 | key (keyboard-types `Code::F23`).
FOCUS_HOTKEY_ID = (0x1 | 0x8 | 0x200) << 16 | 182
MEETING = "11111111-1111-4111-8111-111111111111"
results = []


def check(name, ok, detail=""):
    results.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + (f"  [{detail}]" if not ok else ""), flush=True)


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def main():
    shutil.rmtree(work, ignore_errors=True)
    auto, data, code = (os.path.join(work, n) for n in ("auto", "data", "code"))
    for folder in (auto, data, code, os.path.join(data, "meetings")):
        os.makedirs(folder)
    names = ["HOTKEY", "SCREENSHOT_HOTKEY", "FULL_SCREENSHOT_HOTKEY", "STEALTH_HOTKEY", "SCREEN_ASSIST_HOTKEY", "IMPROVE_SOLUTION_HOTKEY", "CLEAR_CHAT_HOTKEY", "SETTINGS_HOTKEY"]
    names += ["OVERLAY_%s_HOTKEY" % n for n in ("TOGGLE", "LEFT", "RIGHT", "UP", "DOWN", "SCROLL_UP", "SCROLL_DOWN", "OPACITY_DOWN", "OPACITY_UP", "RESET")]
    settings = {n: "" for n in names}
    settings["shortcutVersion"] = "2"
    settings["STEALTH_HOTKEY"] = "Ctrl+Alt+Shift+F24"
    settings_file = os.path.join(data, "settings.json")
    workbench_file = os.path.join(data, "workbench-settings.json")
    json.dump(settings, open(settings_file, "w"))
    json.dump({"focusHotkey": FOCUS_HOTKEY, "repoFolders": []}, open(workbench_file, "w"))
    json.dump({"id": MEETING, "title": "Weekly product sync", "startedAt": 1764230400000, "endedAt": 1764232800000,
               "transcript": "We finished the Stripe migration on Android. iOS is a week behind.", "notes": "- Keep the launch date"},
              open(os.path.join(data, "meetings", MEETING + ".json"), "w"))
    # Two repositories, as files only: git is never started.
    for path, origin in (("checkout-api", "https://user:secret@github.com/example/checkout-api.git"), (os.path.join("group", "storefront-web"), "git@github.com:example/storefront-web.git")):
        git = os.path.join(code, path, ".git")
        os.makedirs(git)
        open(os.path.join(git, "HEAD"), "w").write("ref: refs/heads/main\n")
        open(os.path.join(git, "config"), "w").write(f'[remote "origin"]\n\turl = {origin}\n')

    # Folders for "Choose folder": one that is not a clone of the repository, and one that is.
    # They are outside the searched folder, so the search results stay as they are.
    elsewhere = os.path.join(work, "elsewhere")
    for path, origin in (("payments-fork", "https://github.com/example/payments-fork.git"), ("payments-sdk", "https://octo:secret@github.com/Example/Payments-SDK.git")):
        git = os.path.join(elsewhere, path, ".git")
        os.makedirs(git)
        open(os.path.join(git, "HEAD"), "w").write("ref: refs/heads/main\n")
        open(os.path.join(git, "config"), "w").write(f'[remote "origin"]\n\turl = {origin}\n')

    desktop = user32.CreateDesktopW(DESKTOP, None, None, 0, 0x10000000, None)
    if not desktop or not user32.SetThreadDesktop(desktop):
        sys.exit(f"cannot create the hidden desktop: {ctypes.get_last_error()}")
    port = free_port()
    # About 12 seconds for the ticket answer, word by word.
    mock_proc = subprocess.Popen([mock], env=dict(os.environ, HOST="127.0.0.1", PORT=str(port), MOCK_DELAY_MS="50"), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    env = dict(os.environ, COMMIT_BIRD_AUTOMATION=auto, COMMIT_BIRD_DATA_DIR=data, AGENT_PROVIDER="openai", AGENT_API_KEY="mock",
               STT_PROVIDER="openai", STT_PROVIDER_API_KEY="mock", COMMIT_BIRD_OPENAI_BASE_URL=f"http://127.0.0.1:{port}/v1", COMMIT_BIRD_GROQ_BASE_URL=f"http://127.0.0.1:{port}/openai/v1")
    block = ctypes.create_unicode_buffer("\0".join(f"{k}={v}" for k, v in sorted(env.items(), key=lambda kv: kv[0].upper())) + "\0\0")
    pi = PROCESS_INFORMATION()

    def start():
        for name in ("state.json", "commands.txt"):
            try:
                os.remove(os.path.join(auto, name))
            except OSError:
                pass
        si = STARTUPINFOW()
        si.cb = ctypes.sizeof(si)
        si.lpDesktop = DESKTOP
        if not kernel32.CreateProcessW(app, None, None, None, False, 0x400 | 0x08000000, block, work, ctypes.byref(si), ctypes.byref(pi)):
            mock_proc.kill()
            sys.exit(f"cannot start the app: {ctypes.get_last_error()}")
        s = wait(lambda s: s.get("overlayRect"), 20)
        check("the app runs on the hidden desktop", bool(s.get("overlayRect")) and workspace(), s)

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

    def windows(visible=True):
        found = []

        @ENUM
        def cb(h, _):
            p = wt.DWORD()
            user32.GetWindowThreadProcessId(h, ctypes.byref(p))
            if p.value == pi.dwProcessId and (not visible or user32.IsWindowVisible(h)):
                found.append((h, bool(user32.GetWindowLongW(h, -20) & 0x8)))
            return True
        user32.EnumDesktopWindows(desktop, cb, 0)
        return found

    def workspace():
        return next((h for h, top in windows() if not top), None)

    def hotkey_window():
        for h, _ in windows(visible=False):
            name = ctypes.create_unicode_buffer(64)
            user32.GetClassNameW(h, name, 64)
            if name.value == "global_hotkey_app":
                return h

    def lp(x, y):
        return (int(y) & 0xFFFF) << 16 | (int(x) & 0xFFFF)

    def post(h, msg, wparam, lparam, pause):
        user32.PostMessageW(h, msg, wparam, lparam)
        time.sleep(pause)

    def click(x, y):
        h = workspace()
        post(h, 0x0200, 0, lp(x, y), 0.15)
        post(h, 0x0201, 1, lp(x, y), 0.1)
        post(h, 0x0202, 0, lp(x, y), 0.4)

    def own(key):
        """Takes Ctrl+Alt+Shift+<key> like another app would."""
        check(f"the check owns the combination with key {key:#x}", user32.RegisterHotKey(None, key, 0x4000 | 0x7, key), ctypes.get_last_error())

    def hit_test(x, y):
        """What Windows would make of a press there: 1 the window's own, 2 a title bar."""
        h = workspace()
        post(h, 0x0200, 0, lp(x, y), 0.3)
        at, answer = wt.POINT(int(x), int(y)), ctypes.c_size_t()
        user32.ClientToScreen(h, ctypes.byref(at))
        user32.SendMessageTimeoutW(h, 0x0084, 0, lp(at.x, at.y), 2, 2000, ctypes.byref(answer))
        return answer.value

    def type_text(text):
        for c in text:
            post(workspace(), 0x0102, ord(c), 1, 0.02)
        time.sleep(0.4)

    def key(vk):
        post(workspace(), 0x0100, vk, 1, 0.05)
        post(workspace(), 0x0101, vk, 0xC0000001, 0.3)

    def ring_on(s, name):
        """Whether the ring of the keyboard focus is drawn round this element."""
        places = s["probes"]
        return "focusRing" in places and name in places and all(abs(a - b) <= 4 for a, b in zip(places["focusRing"], places[name]))

    assistant = ("status", "overlayText", "overlayVisible", "overlayShown", "opacity", "latestReply", "busy", "listening", "session", "chatActive")

    def snapshot(s):
        return {k: s[k] for k in assistant}

    untouched = []

    def work_step(line, pred=None, timeout=8):
        """A workbench command. The assistant must look the same before and after it."""
        before = snapshot(state())
        cmd(line)
        s = wait(pred, timeout) if pred else (time.sleep(0.5), state())[1]
        after = snapshot(s)
        if before != after:
            untouched.append((line, before, after))
        return s

    def step_check(name, line, pred, timeout=8, detail=lambda s: s.get("notice")):
        s = work_step(line, pred, timeout)
        try:
            ok = pred(s)
        except Exception:
            ok = False
        check(name, ok, detail(s))
        return s

    def titles(s):
        return [t["title"] for t in s["tickets"]]

    def notice(s):
        return (s.get("notice") or {}).get("text", "")

    def probes():
        return state().get("probes", {})

    def middle(name):
        """The middle of an element the app measured, in client coordinates."""
        x, y, w, h = probes()[name]
        return x + w / 2, y + h / 2

    def reveal(name):
        """Scrolls the page until the element is in its visible part."""
        cmd("scroll-main 0")
        time.sleep(0.5)
        s = wait(lambda s: name in s["probes"] and "page" in s["probes"], 6)
        _, y, _, h = s["probes"][name]
        _, top, _, height = s["probes"]["page"]
        cmd(f"scroll-main {max(0, y + h / 2 - top - height / 2):.0f}")
        time.sleep(0.8)

    def open_board():
        wait(lambda s: "nav-board" in s["probes"], 4)
        click(*middle("nav-board"))

    def resize(w, h):
        user32.SetWindowPos(workspace(), None, 0, 0, w, h, 0x2 | 0x4 | 0x10)

    def wheel(notches, x, y, shift=False):
        """The wheel over a point, while Shift counts as held in the window or not."""
        h = workspace()
        at = wt.POINT(int(x), int(y))
        user32.ClientToScreen(h, ctypes.byref(at))
        me, tid = kernel32.GetCurrentThreadId(), user32.GetWindowThreadProcessId(h, None)
        keys = (ctypes.c_ubyte * 256)()
        if shift:
            user32.AttachThreadInput(me, tid, True)
            keys[0x10] = keys[0xA0] = 0x80
            user32.SetKeyboardState(keys)
        post(h, 0x0200, 0, lp(x, y), 0.1)
        post(h, 0x020A, ctypes.c_uint32((notches * 120 & 0xFFFF) << 16).value, lp(at.x, at.y), 0.3)
        if shift:
            user32.SetKeyboardState((ctypes.c_ubyte * 256)())
            user32.AttachThreadInput(me, tid, False)

    def in_one_row(columns):
        """Four columns of one size with the same top, each to the right of the one before."""
        return len(columns) == 4 and len({tuple(c[1:]) for c in columns}) == 1 and all(a[0] + a[2] < b[0] for a, b in zip(columns, columns[1:]))

    def in_page(s, name):
        """Whether all of an element is in the visible part of the page."""
        (x, y, w, h), (left, top, width, height) = s["probes"][name], s["probes"]["page"]
        return left <= x and top <= y and x + w <= left + width and y + h <= top + height

    try:
        start()
        s = state()
        check("nothing is there yet, and Meeting focus is off", s["tickets"] == [] and s["projects"] == [] and not s["focusActive"] and not s["workbenchWorking"], (s["tickets"], s["projects"]))
        check("the focus shortcut is registered under its own name", s["focusHotkey"] == FOCUS_HOTKEY and s["focusRegistered"], (s["focusHotkey"], s["focusRegistered"]))
        check("the overlay is hidden and the other shortcuts work", not s["overlayShown"] and s["stealthAvailable"], s["overlayText"])

        # ---- projects and repositories
        step_check("a project is added", "add-project Checkout", lambda s: [p["name"] for p in s["projects"]] == ["Checkout"])
        step_check("a folder to search is saved", f"add-folder {code}", lambda s: s["repoFolders"] == [code])
        step_check("repositories are found without git", "find-repositories", lambda s: s["found"] == ["checkout-api", "storefront-web"], detail=lambda s: s["found"])
        step_check("found repositories are added and Ready", "add-found", lambda s: [(r["github"], r["ready"]) for r in s["projects"][0]["repositories"]] == [("example/checkout-api", True), ("example/storefront-web", True)], detail=lambda s: s["projects"])
        step_check("a repository by address is Not on this PC", "add-repository https://github.com/example/payments-sdk", lambda s: [r["ready"] for r in s["projects"][0]["repositories"]] == [True, True, False], detail=lambda s: s["projects"])
        step_check("the board repository is a repository of its own, none of the project's", "board-repository https://user:secret@github.com/example/team-board.git", lambda s: s["projects"][0]["boardRepository"] == "example/team-board", detail=lambda s: s["projects"])
        step_check("a board repository that is not owner/name is refused", "board-repository not-a-repository", lambda s: s["notice"] and s["notice"]["error"] and s["projects"][0]["boardRepository"] == "example/team-board")
        stored = open(os.path.join(data, "projects.json"), encoding="utf8").read()
        check("credentials of a remote or of the board address are not stored", "secret" not in stored, stored)

        # ---- Context library and Modes: what is not saved is said at the foot
        resize(1280, 800)
        cmd("page context")
        s = wait(lambda s: "chooseFiles" in s["probes"], 6)
        check("an empty Context library offers to choose files", {"chooseFiles", "contextText"} <= set(s["probes"]) and not {"saveContext", "addContext", "contextSaved"} & set(s["probes"]), sorted(s["probes"]))
        click(*middle("contextText"))
        type_text("zqx")
        s = wait(lambda s: "saveContext" in s["probes"], 4)
        check("a change of the text offers to save it", {"saveContext", "resetContext"} <= set(s["probes"]) and s["contextText"] == "", (s["contextText"], sorted(s["probes"])))
        click(*middle("resetContext"))
        s = wait(lambda s: "saveContext" not in s["probes"], 4)
        check("Reset takes it back", "saveContext" not in s["probes"] and s["contextText"] == "", s["contextText"])
        click(*middle("contextText"))
        type_text("zqx")
        wait(lambda s: "saveContext" in s["probes"], 4)
        click(*middle("saveContext"))
        s = wait(lambda s: s["contextText"] == "zqx" and "saveContext" not in s["probes"], 4)
        check("Save text saves it, says so, and nothing is left to save", s["contextText"] == "zqx" and "saveContext" not in s["probes"] and "contextSaved" in s["probes"], (s["contextText"], sorted(s["probes"])))
        cmd("save-context ")
        wait(lambda s: s["contextText"] == "", 4)
        cmd("page modes")
        s = wait(lambda s: "modeSave" in s["probes"], 6)
        check("Modes opens the active mode as it is", {"modeName", "modeInstructions", "modeUse", "modeCancel", "mode:general"} <= set(s["probes"]), sorted(s["probes"]))
        click(*middle("modeInstructions"))
        type_text("zqx")
        s = wait(lambda s: "modeUse" not in s["probes"], 4)
        check("a built-in mode with changes can only be saved as an own one", "modeSave" in s["probes"] and "modeUse" not in s["probes"] and "modeMore" not in s["probes"], sorted(s["probes"]))
        click(*middle("modeCancel"))
        s = wait(lambda s: "modeSave" not in s["probes"], 4)
        check("Cancel closes the editor and keeps the mode", "modeName" not in s["probes"] and s["selectedMode"] == "general", (s["selectedMode"], sorted(s["probes"])))

        # ---- create tickets from a saved meeting; the assistant stays usable meanwhile
        cmd("page history")
        wait(lambda s: s["page"] == "History" and s["meetings"])
        resize(1280, 800)
        s = wait(lambda s: "meeting0" in s["probes"], 6)
        check("saved meetings are posts under their search", {"historySearch", "historyQuestion", "meeting0"} <= set(s["probes"]) and "meetingDetail" not in s["probes"], sorted(s["probes"]))
        click(*middle("meeting0"))
        s = wait(lambda s: "meetingDetail" in s["probes"], 6)
        check("a click opens one as a page of its own", {"meetingBack", "meetingNotes", "historyQuestion"} <= set(s["probes"]) and "historySearch" not in s["probes"], sorted(s["probes"]))
        click(*middle("meetingBack"))
        s = wait(lambda s: "meeting0" in s["probes"], 4)
        check("Back shows the list again", "meeting0" in s["probes"] and "meetingDetail" not in s["probes"], sorted(s["probes"]))
        cmd("open-first-meeting")
        wait(lambda s: "meetingNotes" in s["probes"], 6)
        check("a meeting as it is saved has nothing to save", "saveMeeting" not in probes(), sorted(probes()))
        # One press on the notes is enough to write in them.
        click(*middle("meetingNotes"))
        type_text("zqx")
        s = wait(lambda s: "saveMeeting" in s["probes"], 4)
        check("a change offers to save it", {"saveMeeting", "resetMeeting"} <= set(s["probes"]), sorted(s["probes"]))
        click(*middle("nav-history"))
        check("Saved meetings does not close a meeting with changes", {"meetingDetail", "saveMeeting"} <= set(probes()), sorted(probes()))
        click(*middle("resetMeeting"))
        s = wait(lambda s: "saveMeeting" not in s["probes"], 4)
        check("Reset takes the change back", "saveMeeting" not in s["probes"] and "meetingDetail" in s["probes"], sorted(s["probes"]))
        click(*middle("meetingNotes"))
        type_text("zqx")
        wait(lambda s: "saveMeeting" in s["probes"], 4)
        click(*middle("saveMeeting"))
        s = wait(lambda s: "saveMeeting" not in s["probes"], 4)
        kept = [name for folder, _, names in os.walk(data) for name in names if "zqx" in open(os.path.join(folder, name), encoding="utf8", errors="ignore").read()]
        check("Save changes writes it", "saveMeeting" not in s["probes"] and kept, (kept, s["notice"]))
        click(*middle("nav-history"))
        s = wait(lambda s: "meeting0" in s["probes"], 4)
        check("Saved meetings leads to the list when all is saved", "meeting0" in s["probes"], sorted(s["probes"]))
        cmd("open-first-meeting")
        # The row of Create tickets is below the buttons of the meeting.
        resize(1280, 800)
        wait(lambda s: "createTickets" in s.get("probes", {}), 6)
        reveal("createTickets")
        before = snapshot(state())
        # There is a project, so it is asked first. The row itself has one line and no fields.
        check("the project is not asked before it is needed", "ticketsProject" not in probes(), sorted(probes()))
        click(*middle("createTickets"))
        s = wait(lambda s: {"ticketsProject", "confirmTickets"} <= set(s["probes"]), 4)
        check("Create tickets asks for the project first", {"ticketsProject", "confirmTickets"} <= set(s["probes"]) and not s["workbenchWorking"], sorted(s["probes"]))
        check("new tickets have no project by default", s["ticketsProject"] == "", s["ticketsProject"])
        # The list opens below the select; its second entry is the project.
        click(*middle("ticketsProject"))
        wait(lambda s: "selectOption1" in s["probes"], 4)
        click(*middle("selectOption1"))
        s = wait(lambda s: s["ticketsProject"], 4)
        check("a click chooses the project", s["ticketsProject"], (s["ticketsProject"], s.get("probes")))
        click(*middle("confirmTickets"))
        s = wait(lambda s: s["workbenchWorking"], 3)
        check("a click on Create tickets starts it", s["workbenchWorking"] and snapshot(s) == before, (s["workbenchWorking"], s["notice"]))
        cmd("chat Does chat still work?")
        s = wait(lambda s: s["status"] == "Answer" and s["busy"], 6)
        check("the assistant answers while tickets are created", s["workbenchWorking"] and s["busy"] and s["status"] == "Answer", (s["workbenchWorking"], s["busy"], s["status"]))
        s = wait(lambda s: not s["busy"] and s["conversation"], 30)
        check("... to the end", [t["q"] for t in s["conversation"]] == ["Does chat still work?"], s["conversation"])
        s = wait(lambda s: not s["workbenchWorking"], 40)
        check("three tickets come back", len(s["tickets"]) == 3 and {t["status"] for t in s["tickets"]} == {"TODO"}, s["tickets"])
        check("a notice says so and offers the Board", s["notice"] and s["notice"]["text"] == "3 tickets created from “Weekly product sync”." and s["notice"]["link"] == "Board", s["notice"])
        wait(lambda s: "noticeLink" in s["probes"], 4)
        click(*middle("noticeLink"))
        s = wait(lambda s: s["page"] == "Board", 3)
        check("a click on the notice's button opens it", s["page"] == "Board", (s["page"], s["notice"]))
        cmd("page history")
        wait(lambda s: s["page"] == "History")
        check("they have the project's repositories, and no unknown one", [[r["name"] for r in t["repositories"]] for t in s["tickets"]] == [["checkout-api"], ["checkout-api"], []], s["tickets"])
        check("nothing is approved", not any(t["approved"] for t in s["tickets"]), s["tickets"])
        # From here the overlay shows the answer, so every step below also proves it stays.
        check("the overlay shows the answer", s["overlayShown"] and s["status"] == "Answer", s["status"])
        step_check("creating again without a confirmation is refused", "create-tickets project=Checkout", lambda s: "already has 3 tickets" in notice(s) and not s["workbenchWorking"])
        step_check("confirmed, it starts", "create-tickets again;project=Checkout", lambda s: s["workbenchWorking"])
        step_check("and can be stopped", "cancel-tickets", lambda s: not s["workbenchWorking"] and notice(s) == "Ticket creation stopped." and len(s["tickets"]) == 3)

        # ---- approval and moves
        step_check("a ticket does not leave TODO without approval", "move-first-ticket IN PROGRESS", lambda s: notice(s) == "Approve the ticket before moving it out of TODO." and s["notice"]["error"] and s["tickets"][0]["status"] == "TODO")
        step_check("it is approved", "approve-first-ticket", lambda s: s["tickets"][0]["approved"])
        step_check("and moves", "move-first-ticket IN PROGRESS", lambda s: s["tickets"][0]["status"] == "IN PROGRESS")
        step_check("an edit drops the approval", "edit-first-ticket Renew the Apple Pay certificate", lambda s: titles(s)[0] == "Renew the Apple Pay certificate" and not s["tickets"][0]["approved"] and "approval again" in notice(s))
        step_check("going back to TODO is always allowed", "move-first-ticket TODO", lambda s: s["tickets"][0]["status"] == "TODO")
        step_check("leaving it again needs a new approval", "move-first-ticket REVIEW", lambda s: notice(s).startswith("Approve the ticket") and s["tickets"][0]["status"] == "TODO")
        step_check("the filter shows the project's tickets", "set-filter Checkout", lambda s: s["columns"] == [[3, 2, 1], [], [], []], detail=lambda s: s["columns"])
        step_check("or the ones without a project", "set-filter none", lambda s: s["columns"] == [[], [], [], []], detail=lambda s: s["columns"])
        work_step("set-filter all", lambda s: s["columns"][0] == [3, 2, 1])

        # ---- the pages, with posted clicks
        check("the Board and Meeting share one sidebar", "nav-board" in probes() and "nav-meeting" in probes(), probes())
        click(*middle("nav-board"))
        s = wait(lambda s: s["page"] == "Board")
        check("Board opens directly", s["page"] == "Board", s["page"])
        click(*middle("nav-projects"))
        s = wait(lambda s: s["page"] == "Projects")
        check("a click on Projects in the sidebar opens it", s["page"] == "Projects", s["page"])
        open_board()
        s = wait(lambda s: s["page"] == "Board")
        check("a click on Board in the sidebar opens it", s["page"] == "Board", s["page"])
        # High enough for three cards in a column.
        before = probes()["page"]
        resize(1280, 1000)
        s = wait(lambda s: len(s["boardLayout"]["columns"]) == 4 and s["probes"]["page"][3] != before[3])
        columns = s["boardLayout"]["columns"]
        check("four equal columns fit without sideways overflow", len(columns) == 4 and max(c[2] for c in columns) - min(c[2] for c in columns) < 1 and s["boardLayout"]["overflow"] == 0, s["boardLayout"])
        check("the newest ticket is on top of a column", probes()["card3"][1] < probes()["card2"][1] < probes()["card1"][1], probes())
        for action in ("cardDelete", "cardEdit"):
            h = workspace()
            xy = lp(*middle("card3"))
            post(h, 0x0200, 0, xy, 0.15)
            post(h, 0x0204, 2, xy, 0.1)
            post(h, 0x0205, 0, xy, 0.3)
            s = wait(lambda s: action in s["probes"], 4)
            check("right click opens actions without opening a ticket", {"cardOpen", "cardDelete", "cardEdit", "moveToDone"} <= s["probes"].keys() and not s["boardLayout"]["openTicket"])
            click(*middle(action))
            if action == "cardDelete":
                wait(lambda s: "confirmAction" in s["probes"], 4)
                click(*middle("dialogCancel"))
                s = wait(lambda s: "confirmAction" not in s["probes"], 4)
                check("cancel preserves all three cards", len(s["tickets"]) == 3 and "card3" in s["probes"])
            else:
                s = wait(lambda s: s["boardLayout"]["openTicket"], 4)
                check("Edit opens the right-clicked ticket", s["boardLayout"]["openTicketNumber"] == 3)
                type_text("Z")
                s = wait(lambda s: "ticketSave" in s["probes"], 4)
                check("Edit places the caret in the title", "ticketSave" in s["probes"])
                click(*middle("ticketReset"))
                wait(lambda s: "ticketSave" not in s["probes"], 4)
                click(*middle("ticketBack"))
                wait(lambda s: "card1" in s["probes"], 4)
        click(*middle("card1"))
        s = wait(lambda s: s["boardLayout"]["openTicket"])
        check("a click on a card opens the ticket", s["boardLayout"]["openTicketNumber"] == 1, s["boardLayout"])
        work_step("approve-first-ticket", lambda s: s["tickets"][0]["approved"])
        check("nothing to save while nothing was changed", "ticketSave" not in probes(), probes())
        # The title is text to read until it is pressed; then it is a field with the keyboard in it.
        click(*middle("ticketTitle"))
        type_text("X")
        s = wait(lambda s: "ticketSave" in s.get("probes", {}), 4)
        check("a change of the title offers Save changes", "ticketSave" in s.get("probes", {}), s.get("probes"))
        click(*middle("ticketEdit"))
        check("... and until then the fields stay, so nothing typed seems lost", "ticketDescription" in probes() and "ticketSave" in probes(), probes())
        click(*middle("ticketSave"))
        s = wait(lambda s: "X" in titles(s)[0], 4)
        check("typing in the title and Save changes stores it", "X" in titles(s)[0] and len(titles(s)[0]) == len("Renew the Apple Pay certificate") + 1, titles(s))
        check("... and asks for approval again", not s["tickets"][0]["approved"], s["tickets"][0])
        click(*middle("ticketBack"))
        s = wait(lambda s: not s["boardLayout"]["openTicket"], 4)
        check("the back arrow closes the ticket", not s["boardLayout"]["openTicket"], s["boardLayout"])
        wait(lambda s: "approve2" in s.get("probes", {}), 4)
        check("a card that needs approval and can have it has an Approve button, one without a repository to change leads to its repositories", not state()["tickets"][1]["approved"] and "approve2" in probes() and "need2" not in probes() and "approve3" not in probes() and "need3" in probes(), probes())
        click(*middle("approve2"))
        s = wait(lambda s: s["tickets"][1]["approved"], 4)
        check("a click on Approve approves the ticket", s["tickets"][1]["approved"], s["tickets"][1])
        s = wait(lambda s: "approve2" not in s.get("probes", {}), 4)
        check("... and the button is gone", "approve2" not in s.get("probes", {}), s.get("probes"))
        check("... and the press did not open the card under it", not s["boardLayout"]["openTicket"], s["boardLayout"])
        # What a ticket needs before it can be approved: the button opens the field that names it.
        def leads_to_repositories(button):
            click(*middle(button))
            s = wait(lambda s: "purposeIsChange" in s["probes"], 4)
            x, y, w, h = s["probes"].get("purposeIsChange", [0, 1e6, 0, 0])
            return s["boardLayout"]["openTicketNumber"] == 3 and y + h <= s["probes"]["page"][1] + s["probes"]["page"][3], (s["boardLayout"], s["probes"])
        check("the button of a card without a repository to change opens its ticket at the repositories", *leads_to_repositories("need3"))
        click(*middle("purposeIsChange"))
        s = wait(lambda s: "ticketSave" in s["probes"] and "purposeIsChange" not in s["probes"], 4)
        check("... a choice there can be saved", "ticketSave" in s["probes"], sorted(s["probes"]))
        click(*middle("ticketReset"))
        s = wait(lambda s: "ticketNext" in s["probes"] and "ticketSave" not in s["probes"], 4)
        check("... or taken back", "ticketSave" not in s["probes"] and not s["tickets"][2]["repositories"], (s["tickets"][2], sorted(s["probes"])))
        check("the main button of the ticket leads there too", *leads_to_repositories("ticketNext"))
        key(0x1B)
        wait(lambda s: "purposeIsChange" not in s["probes"], 4)
        click(*middle("ticketStatus"))
        s = wait(lambda s: "moveToReview" in s["probes"], 4)
        check("the status of a ticket is a field with the four columns", {"moveToTodo", "moveToInProgress", "moveToReview", "moveToDone"} <= set(s["probes"]), sorted(s["probes"]))
        key(0x1B)
        wait(lambda s: "moveToReview" not in s["probes"], 4)
        click(*middle("ticketProject"))
        s = wait(lambda s: "selectOption1" in s["probes"], 4)
        click(*middle("selectOption0"))
        s = wait(lambda s: "ticketSave" in s["probes"], 4)
        check("the project is one too, and without a project there are no repositories to choose", "ticketSave" in s["probes"] and not [name for name in s["probes"] if name.startswith("purpose")], sorted(s["probes"]))
        ends = {name: sum(s["probes"][name][::2]) for name in ("ticketStatus", "ticketProject")}
        check("both fields end at the same place", len(set(ends.values())) == 1, ends)
        click(*middle("ticketReset"))
        wait(lambda s: "ticketSave" not in s["probes"], 4)
        click(*middle("ticketBack"))
        wait(lambda s: not s["boardLayout"]["openTicket"] and "cardMore2" in s["probes"], 4)
        # The menu of a card, on the bar that shows while the pointer is on it.
        def pick(button, row):
            click(*middle(button))
            wait(lambda s: row in s["probes"], 4)
            click(*middle(row))
        was = state()["tickets"][1]["status"]
        pick("cardMore2", "moveToInProgress")
        s = wait(lambda s: 2 in s["columns"][1], 4)
        check("the menu of a card moves its ticket to another column", 2 in s["columns"][1] and not s["boardLayout"]["openTicket"], (was, s["tickets"][1], s["columns"], s["boardLayout"]))
        pick("cardMore2", "moveToTodo")
        s = wait(lambda s: 2 in s["columns"][0], 4)
        check("... and back", s["tickets"][1]["status"] == was and s["tickets"][1]["approved"], (was, s["tickets"][1]))
        resize(1280, 800)
        s = wait(lambda s: in_one_row(s["boardLayout"]["columns"]) and s["probes"]["page"][3] < 800, 4)
        check("at 1280 the four columns are in one row and need no sideways scrolling", in_one_row(s["boardLayout"]["columns"]) and s["boardLayout"]["overflow"] == 0, s["boardLayout"])

        # ---- a card with the keyboard: Tab to it and into its bar, Enter
        def tab_to(name, most):
            """Tab until the ring is on the element. The number of presses, or None."""
            for n in range(1, most + 1):
                key(0x09)
                if ring_on(wait(lambda s: "focusRing" in s["probes"], 2), name):
                    return n
        click(*middle("nav-board"))
        there = tab_to("card3", 20)
        check("Tab comes to the first card and shows it", there is not None, probes().get("focusRing"))
        inside = tab_to("cardMore3", 4)
        check("... and goes on into the bar of that card", inside is not None, (probes().get("focusRing"), probes().get("cardMore3")))
        key(0x0D)
        s = wait(lambda s: "moveToTodo" in s["probes"], 4)
        check("Enter opens the menu there, not the ticket", "moveToTodo" in s["probes"] and not s["boardLayout"]["openTicket"], (sorted(s["probes"]), s["boardLayout"]))
        key(0x1B)
        wait(lambda s: "moveToTodo" not in s["probes"], 4)
        click(*middle("nav-board"))
        tab_to("card3", 20)
        key(0x0D)
        s = wait(lambda s: s["boardLayout"]["openTicket"], 4)
        check("Enter on a card opens its ticket", s["boardLayout"]["openTicketNumber"] == 3, s["boardLayout"])
        click(*middle("ticketBack"))
        wait(lambda s: not s["boardLayout"]["openTicket"], 4)

        # ---- a narrow window: still one row, which scrolls sideways, and each column down by itself
        resize(940, 620)
        s = wait(lambda s: s["boardLayout"]["overflow"] > 0, 4)
        board = s["boardLayout"]
        check("at 940 the four columns stay in one row and keep their width", in_one_row(board["columns"]) and board["columns"][0][2] >= 208 and board["overflow"] > 0, board)
        check("... and the last card of To do is below the end of the page", not in_page(s, "card1"), (s["probes"]["card1"], s["probes"]["page"]))
        check("there too the button of a card leads to the repositories, which are below the text", *leads_to_repositories("need3"))
        key(0x1B)
        wait(lambda s: "purposeIsChange" not in s["probes"], 4)
        click(*middle("ticketBack"))
        wait(lambda s: not s["boardLayout"]["openTicket"] and "card3" in s["probes"], 4)
        over_todo = (board["columns"][0][0] + 100, board["columns"][0][1] + 200)
        wheel(-10, *over_todo)
        s = wait(lambda s: s["boardLayout"]["cardsScrolled"][0] > 0 and in_page(s, "card1"), 4)
        check("the wheel scrolls the cards of that column and nothing else", in_page(s, "card1") and s["boardLayout"]["cardsScrolled"][0] > 0 and s["boardLayout"]["cardsScrolled"][1:] == [0, 0, 0] and s["boardLayout"]["scrolled"] == 0, (s["boardLayout"], s["probes"]["card1"]))
        wheel(10, *over_todo)
        s = wait(lambda s: s["boardLayout"]["cardsScrolled"][0] == 0, 4)
        there = tab_to("card1", 30)
        s = wait(lambda s: in_page(s, "card1"), 4)
        check("the keyboard brings a card further down into view", there is not None and in_page(s, "card1"), (there, s["boardLayout"], s["probes"]["card1"]))
        wheel(10, *over_todo)
        s = wait(lambda s: s["boardLayout"]["cardsScrolled"][0] == 0, 4)
        check("... once: the wheel can leave it again", s["boardLayout"]["cardsScrolled"][0] == 0 and not in_page(s, "card1"), s["boardLayout"])
        pick("cardMore2", "moveToDone")
        s = wait(lambda s: s["columns"][3] == [2] and s["probes"]["card2"][0] > 900, 4)
        check("a card in Done is beside the page at first", s["columns"][3] == [2] and not in_page(s, "card2"), (s["columns"], s["probes"]["card2"]))
        wheel(-20, *over_todo, shift=True)
        s = wait(lambda s: in_page(s, "card2"), 4)
        check("Shift and the wheel bring Done into view, and no column moves down", in_page(s, "card2") and s["boardLayout"]["scrolled"] == s["boardLayout"]["overflow"] and s["boardLayout"]["cardsScrolled"] == [0, 0, 0, 0], (s["boardLayout"], s["probes"]["card2"]))
        click(*middle("card2"))
        s = wait(lambda s: s["boardLayout"]["openTicket"], 4)
        check("... where a click opens the card", s["boardLayout"]["openTicketNumber"] == 2, s["boardLayout"])
        click(*middle("ticketBack"))
        s = wait(lambda s: not s["boardLayout"]["openTicket"] and "card2" in s["probes"], 4)
        check("the way back shows the same part of the Board", not s["boardLayout"]["openTicket"] and in_page(s, "card2"), (s["boardLayout"], s["probes"].get("card2")))
        wheel(20, *over_todo, shift=True)
        s = wait(lambda s: s["boardLayout"]["scrolled"] == 0, 4)
        away = s["boardLayout"]["scrolled"] == 0 and not in_page(s, "card2")
        there = tab_to("card2", 30)
        s = wait(lambda s: in_page(s, "card2"), 4)
        check("the keyboard brings the column of its card into view", away and there is not None and in_page(s, "card2") and s["boardLayout"]["scrolled"] > 0, (away, there, s["boardLayout"], s["probes"]["card2"]))
        key(0x0D)
        s = wait(lambda s: s["boardLayout"]["openTicket"], 4)
        check("... and Enter opens it", s["boardLayout"]["openTicketNumber"] == 2, s["boardLayout"])
        click(*middle("ticketBack"))
        wait(lambda s: not s["boardLayout"]["openTicket"] and "cardMore2" in s["probes"], 4)
        pick("cardMore2", "moveToTodo")
        s = wait(lambda s: s["columns"][0] == [3, 2, 1], 4)
        check("the card goes back to To do", s["columns"] == [[3, 2, 1], [], [], []], s["columns"])
        resize(1280, 800)
        wait(lambda s: s["boardLayout"]["overflow"] == 0, 4)

        # ---- Projects with the mouse: the dialogs, and a card with its menu
        click(*middle("nav-projects"))
        wait(lambda s: "newProject" in s["probes"], 4)
        names = lambda s: [p["name"] for p in s["projects"]]
        click(*middle("newProject"))
        wait(lambda s: "projectEmpty" in s["probes"], 4)
        click(*middle("projectEmpty"))
        s = wait(lambda s: "projectName" in s["probes"] and "dialog" in s["probes"], 4)
        check("an empty project asks for a name", "dialog" in s["probes"] and "projectName" in s["probes"], sorted(s["probes"]))
        key(0x0D)
        check("Enter without a name creates nothing", names(state()) == ["Checkout"] and "dialog" in probes(), names(state()))
        type_text("Tools")
        key(0x0D)
        s = wait(lambda s: "Tools" in names(s) and "dialog" not in s["probes"], 4)
        check("the name is typed at once, and Enter creates one project and closes the dialog", names(s) == ["Checkout", "Tools"] and "dialog" not in s["probes"], names(s))
        click(*middle("addSourceGithub"))
        wait(lambda s: "repositoryAddress" in s["probes"], 4)
        click(*middle("repositoryAddress"))
        type_text("example/tool-box")
        click(*middle("addAddress"))
        s = wait(lambda s: s["projects"][1]["repositories"], 4)
        check("the new project is open, and an address is added to it", [r["github"] for r in s["projects"][1]["repositories"]] == ["example/tool-box"] and len(s["projects"][0]["repositories"]) == 3, s["projects"])
        click(*middle("addSourceLocal"))
        wait(lambda s: "findRepositories" in s["probes"], 4)
        click(*middle("findRepositories"))
        s = wait(lambda s: "addFound" in s["probes"], 6)
        check("Find on this PC opens the list", "addFound" in s["probes"] and s["found"], (s["found"], sorted(s["probes"])))
        key(0x1B)
        s = wait(lambda s: "dialog" not in s["probes"], 4)
        check("... and Esc closes it and adds nothing", "dialog" not in s["probes"] and len(s["projects"][1]["repositories"]) == 1, s["projects"])
        pick("repoMoretool-box", "repoRemove")
        s = wait(lambda s: "confirmAction" in s["probes"], 4)
        check("Remove in the menu of a repository asks first", "confirmAction" in s["probes"] and len(s["projects"][1]["repositories"]) == 1, s["projects"])
        click(*middle("confirmAction"))
        s = wait(lambda s: not s["projects"][1]["repositories"] and "dialog" not in s["probes"], 4)
        check("... and takes only that one out of the project", s["projects"][1]["repositories"] == [] and len(s["projects"][0]["repositories"]) == 3, s["projects"])
        pick("projectMoreTools", "projectRename")
        wait(lambda s: "projectName" in s["probes"], 4)
        type_text("X")
        click(*middle("saveProjectName"))
        s = wait(lambda s: "X" in names(s)[1] and "dialog" not in s["probes"], 4)
        check("a project is renamed in a dialog", sorted(names(s)[1]) == sorted("ToolsX") and "dialog" not in s["probes"], names(s))
        pick("projectMore" + names(s)[1], "projectRemove")
        wait(lambda s: "confirmAction" in s["probes"], 4)
        check("Remove project asks first", len(state()["projects"]) == 2, names(state()))
        click(*middle("confirmAction"))
        s = wait(lambda s: len(s["projects"]) == 1, 4)
        check("... and removes only that one", names(s) == ["Checkout"], names(s))
        cmd("page board")
        wait(lambda s: s["page"] == "Board", 4)

        # ---- Meeting focus by hand
        work_places = [middle(name) for name in ("nav-pulls", "nav-board", "nav-projects")]
        step_check("the focus command switches it on and leaves the Board", "focus", lambda s: s["focus"] and s["focusActive"] and s["page"] == "Meeting", detail=lambda s: (s["focus"], s["page"]))
        work_step("page board")
        work_step("page projects")
        check("the WORK pages do not open in focus", state()["page"] == "Meeting", state()["page"])
        s = wait(lambda s: "nav-board" not in s["probes"], 4)
        left = [name for name in s["probes"] if name in ("nav-board", "nav-projects", "addWorkspace") or name.startswith("rail:")]
        check("WORK is gone from the sidebar, and the workspaces from the rail", left == [] and "nav-modes" in s["probes"], s["probes"])
        for place in work_places:
            click(*place)
        check("... so that a click where they were opens no WORK page", state()["page"] not in ("Board", "Projects"), state()["page"])
        s = work_step("create-tickets again;project=Checkout")
        check("no ticket creation starts in focus", not s["workbenchWorking"], s["workbenchWorking"])
        shown_before = state()["notice"]
        work_step("approve-first-ticket", lambda s: s["heldMessages"])
        s = state()
        check("a workbench message in focus is held", s["heldMessages"] == ["Ticket approved."] and s["notice"] == shown_before, (s["heldMessages"], s["notice"], shown_before))
        cmd("page meeting")
        wait(lambda s: s["page"] == "Meeting" and "leaveFocus" in s.get("probes", {}))
        check("a slim line under the title bar offers Leave", "leaveFocus" in probes(), probes())
        lx, ly = middle("leaveFocus")
        # The free part of the sidebar: above the panels at its foot, below its rows.
        sx, sy, sw, sh = probes()["sidebar"]
        free = sx + sw / 2, probes()["userPanel"][1] - 40
        lowest = max(p[1] + p[3] for name, p in probes().items() if name.startswith("nav-"))
        check("the sidebar has a free part", lowest < free[1] < sy + sh, (lowest, free))
        # HTCAPTION (2) belongs on the title bar. The sidebar must stay HTCLIENT (1)
        # so a resize gesture cannot restore or move a maximized window.
        hits = hit_test(*middle("titleBar")), hit_test(*free), hit_test(lx, ly)
        check("the title bar moves the window and the sidebar and Leave stay interactive", hits == (2, 1, 1), hits)
        before = snapshot(state())
        click(lx, ly)
        s = wait(lambda s: not s["focusActive"], 4)
        check("the Leave button ends it", not s["focusActive"], s["focusActive"])
        check("... and the held message is shown as one summary", notice(s) == "While Meeting focus was on: Ticket approved." and s["heldMessages"] == [], (s["notice"], s["heldMessages"]))
        check("... without touching the assistant", snapshot(s) == before, (before, snapshot(s)))
        s = wait(lambda s: "leaveFocus" not in s.get("probes", {}), 4)
        check("... and the slim line is gone", "leaveFocus" not in s.get("probes", {}), s.get("probes"))
        wait(lambda s: "nav-board" in s["probes"], 4)
        open_board()
        s = wait(lambda s: s["page"] == "Board", 4)
        check("Board is back in the sidebar", s["page"] == "Board", s["page"])
        h = hotkey_window()
        before = snapshot(state())
        post(h, 0x0312, FOCUS_HOTKEY_ID, 0, 0.3)
        s = wait(lambda s: s["focusActive"], 4)
        check("the registered shortcut switches focus on", s["focus"] and s["page"] == "Meeting", (s["focus"], s["page"]))
        post(h, 0x0312, FOCUS_HOTKEY_ID, 0, 0.3)
        s = wait(lambda s: not s["focusActive"], 4)
        check("and off again", not s["focusActive"], s["focus"])
        check("... without touching the assistant", snapshot(s) == before, (before, snapshot(s)))

        # ---- the frame with the keyboard: Tab, Enter, End, Esc
        before = snapshot(state())
        click(*middle("nav-meeting"))
        check("a click draws no focus ring", "focusRing" not in probes(), probes().get("focusRing"))
        key(0x09)
        s = wait(lambda s: ring_on(s, "nav-transcript"), 4)
        check("Tab goes on to the next row and shows it", ring_on(s, "nav-transcript"), (s["probes"].get("focusRing"), s["probes"].get("nav-transcript")))
        key(0x0D)
        s = wait(lambda s: s["page"] == "Transcript", 4)
        check("Enter opens the page of the row", s["page"] == "Transcript", s["page"])
        open_board()
        wait(lambda s: s["page"] == "Board" and "card2" in s["probes"], 5)
        check("Workspace menu is removed", "workspaceMenu" not in probes(), sorted(probes()))
        click(*middle("historyBack"))
        s = wait(lambda s: s["page"] == "Transcript", 4)
        check("Back returns from Board to Transcript", s["page"] == "Transcript", (s["page"], notice(s), sorted(s["probes"])))
        click(*middle("historyForward"))
        wait(lambda s: s["page"] == "Board", 4)
        cmd("page board")
        wait(lambda s: "card2" in s["probes"], 4)
        kept = titles(state())
        click(*middle("card2"))
        s = wait(lambda s: "ticketMore" in s["probes"], 4)
        check("Delete is not in the bar of the ticket", "ticketMore" in s["probes"] and "ticketDelete" not in s["probes"], sorted(s["probes"]))
        pick("ticketMore", "ticketDelete")
        s = wait(lambda s: "dialog" in s["probes"], 4)
        check("Delete asks first", "dialog" in s["probes"] and "confirmAction" in s["probes"], sorted(s["probes"]))
        inside = []
        for _ in range(5):
            key(0x09)
            places = wait(lambda s: "focusRing" in s["probes"], 3)["probes"]
            (x, y, w, h), (left, top, width, height) = places.get("focusRing", [0] * 4), places["dialog"]
            inside.append(left <= x and top <= y and x + w <= left + width and y + h <= top + height)
        check("Tab stays inside the dialog", all(inside), inside)
        key(0x1B)
        s = wait(lambda s: "dialog" not in s["probes"] and ring_on(s, "ticketMore"), 4)
        check("Esc does nothing but close it, and the focus is back on the button of the menu", "dialog" not in s["probes"] and ring_on(s, "ticketMore") and titles(s) == kept, (s["probes"].get("focusRing"), s["probes"].get("ticketMore"), titles(s)))
        key(0x0D)
        wait(lambda s: "ticketDelete" in s["probes"], 4)
        key(0x23)
        key(0x0D)
        s = wait(lambda s: "dialog" in s["probes"], 4)
        check("by keyboard too: Delete is the last row of that menu", "dialog" in s["probes"] and "ticketDelete" not in s["probes"], sorted(s["probes"]))
        x, y, _, _ = wait(lambda s: "dialog" in s["probes"], 4)["probes"]["dialog"]
        click(x - 40, y + 20)
        s = wait(lambda s: "dialog" not in s["probes"], 4)
        check("a press beside the dialog closes it too and deletes nothing", "dialog" not in s["probes"] and titles(s) == kept, titles(s))
        click(*middle("ticketBack"))
        wait(lambda s: not s["boardLayout"]["openTicket"], 4)
        check("... all without touching the assistant", snapshot(state()) == before, (before, snapshot(state())))

        # ---- the busy regression: listening starts while tickets are being created
        cmd("page board")
        wait(lambda s: s["page"] == "Board")
        work_step("create-tickets again;project=Checkout", lambda s: s["workbenchWorking"])
        check("ticket creation never marks the assistant busy", not state()["busy"], state()["busy"])
        cmd("capture")
        s = wait(lambda s: s["listening"], 8)
        check("listening starts WHILE ticket creation is running", s["listening"] and s["workbenchWorking"] and s["session"], (s["listening"], s["workbenchWorking"], s["overlayText"]))
        check("... and turns Meeting focus on, leaving the Board", s["focusActive"] and not s["focus"] and s["page"] == "Meeting", (s["focusActive"], s["page"]))
        check("... with the overlay recording", s["status"] == "Recording" and s["overlayShown"] and s["overlayText"].startswith("Listening"), (s["status"], s["overlayText"]))
        recording = snapshot(s)
        s = wait(lambda s: "leaveFocus" not in s.get("probes", {}) and s["page"] == "Meeting", 4)
        check("while listening there is no Leave button", s["page"] == "Meeting" and "leaveFocus" not in s.get("probes", {}), s.get("probes"))
        step_check("the shortcut does not end it while listening", "focus", lambda s: notice(s) == "Meeting focus stays on while listening." and s["listening"] and s["focusActive"] and not s["focus"])
        s = wait(lambda s: not s["workbenchWorking"], 40)
        check("the running creation finishes quietly", len(s["tickets"]) == 6 and s["heldMessages"] == ["3 tickets created from “Weekly product sync”."], (len(s["tickets"]), s["heldMessages"]))
        check("... its notice is held", "tickets created" not in notice(s), s["notice"])
        check("... the overlay keeps its text and place, and listening goes on", snapshot(s) == recording, (recording, snapshot(s)))
        cmd("pause")
        s = wait(lambda s: not s["listening"] and not s["busy"], 12)
        check("a paused session keeps focus on", s["session"] and s["focusActive"] and len(s["heldMessages"]) == 1, (s["session"], s["focusActive"], s["heldMessages"]))
        step_check("and the shortcut does not end it", "focus", lambda s: notice(s) == "Meeting focus stays on until the session ends." and s["focusActive"])
        cmd("capture")
        s = wait(lambda s: s["listening"], 8)
        check("the session resumes", s["listening"] and s["focusActive"], s["overlayText"])
        cmd("end")
        s = wait(lambda s: not s["session"] and not s["focusActive"], 12)
        check("ending it ends focus", not s["listening"] and not s["focusActive"], (s["listening"], s["session"]))
        check("... and shows the held message once", notice(s) == "While Meeting focus was on: 3 tickets created from “Weekly product sync”." and s["notice"]["link"] == "Board" and s["heldMessages"] == [], (s["notice"], s["heldMessages"]))
        wait(lambda s: not s["busy"], 10)

        # ---- settings
        public = state()["settings"]
        line = lambda **changed: ";".join(f"{k}={v}" for k, v in dict(public, **changed).items())
        kept = open(settings_file, encoding="utf8").read()
        step_check("the main settings refuse the focus shortcut", "save-settings " + line(HOTKEY="shift+ctrl+alt+F23"), lambda s: notice(s) == "Each action needs a different shortcut." and s["notice"]["error"])
        step_check("the focus shortcut refuses a main shortcut", "save-all-settings " + line() + "|Ctrl+Alt+Shift+F24", lambda s: notice(s) == "Each action needs a different shortcut." and s["focusHotkey"] == FOCUS_HOTKEY)
        step_check("and something that is not a shortcut", "save-all-settings " + line() + "|Nonsense", lambda s: notice(s).startswith("Enter a shortcut with a modifier"))
        own(0x84)
        step_check("a focus shortcut another app has is refused", "save-all-settings " + line() + "|Ctrl+Alt+Shift+F21", lambda s: notice(s) == "Cannot register Ctrl+Alt+Shift+F21. Choose a different shortcut." and s["focusHotkey"] == FOCUS_HOTKEY and s["focusRegistered"] and s["stealthAvailable"], detail=lambda s: (s["notice"], s["focusHotkey"], s["focusRegistered"]))
        check("a refused save writes nothing", open(settings_file, encoding="utf8").read() == kept and json.load(open(workbench_file))["focusHotkey"] == FOCUS_HOTKEY, "")
        s = step_check("a free one is saved with the same button", "save-all-settings " + line() + "|Ctrl+Alt+Shift+F22", lambda s: notice(s).startswith("Settings saved") and s["focusHotkey"] == "Ctrl+Alt+Shift+F22" and s["focusRegistered"])
        check("the other shortcuts stay registered", s["stealthAvailable"], s["stealthAvailable"])
        saved = json.load(open(settings_file, encoding="utf8"))
        allowed = set(public) | {"shortcutVersion"}
        check("the main settings file has no new keys", set(saved) <= allowed and not any("focus" in k.lower() or "repo" in k.lower() for k in saved), sorted(set(saved) - allowed))
        check("the workbench settings have their own file", json.load(open(workbench_file, encoding="utf8")) == {"meetingLayout": "conversation", "overlayLayout": "glance", "focusHotkey": "Ctrl+Alt+Shift+F22", "repoFolders": [code]}, open(workbench_file).read())

        # ---- restart
        work_step("approve-first-ticket", lambda s: s["tickets"][0]["approved"])
        work_step("move-first-ticket REVIEW", lambda s: s["tickets"][0]["status"] == "REVIEW")
        before = state()
        cmd("quit")
        ended = kernel32.WaitForSingleObject(wt.HANDLE(pi.hProcess), 8000) == 0
        check("the app quits by itself", ended, "")
        kernel32.TerminateProcess(wt.HANDLE(pi.hProcess), 0)
        own(0x85)
        # A project the app cannot use, as a newer version might have written it.
        projects_file = os.path.join(data, "projects.json")
        stored = json.load(open(projects_file, encoding="utf8"))
        broken = {"id": "not-an-id", "name": "Broken", "future": [1, 2.5, None]}
        stored["projects"].append(broken)
        json.dump(stored, open(projects_file, "w", encoding="utf8"))
        start()
        s = wait(lambda s: "Could not register the Meeting focus" in notice(s))
        check("at startup a project that could not be read is one notice", "One project could not be read and was left as it is." in notice(s), s["notice"])
        check("at startup a taken focus shortcut is a notice in the workspace", s["notice"] and s["notice"]["error"] and "Ctrl+Alt+Shift+F22" in notice(s) and not s["focusRegistered"], (s["notice"], s["focusRegistered"]))
        check("... never an overlay error, and the other shortcuts work", s["status"] == "Hidden" and not s["overlayShown"] and s["stealthAvailable"], (s["status"], s["overlayShown"], s["stealthAvailable"]))
        step_check("... and focus still works without it", "focus", lambda s: s["focusActive"])
        cmd("quit")
        kernel32.WaitForSingleObject(wt.HANDLE(pi.hProcess), 8000)
        kernel32.TerminateProcess(wt.HANDLE(pi.hProcess), 0)
        user32.UnregisterHotKey(None, 0x85)
        start()
        s = state()
        check("Meeting focus switched on by hand ends with the app", not s["focusActive"], s["focus"])
        check("tickets and projects survive a restart", s["tickets"] == before["tickets"] and [p["name"] for p in s["projects"]] == ["Checkout"], (before["tickets"], s["tickets"]))
        check("so does the focus shortcut", s["focusHotkey"] == "Ctrl+Alt+Shift+F22" and s["focusRegistered"], s["focusHotkey"])
        step_check("repositories are checked again", "page projects", lambda s: [r["ready"] for r in s["projects"][0]["repositories"]] == [True, True, False], detail=lambda s: s["projects"])
        step_check("a ticket is deleted", "delete-first-ticket", lambda s: [t["number"] for t in s["tickets"]] == [2, 3, 4, 5, 6], detail=lambda s: s["tickets"])
        step_check("a folder that is not a clone of the repository is refused", f"repository-folder {os.path.join(elsewhere, 'payments-fork')}", lambda s: notice(s) == "That folder is not a clone of example/payments-sdk." and s["notice"]["error"] and [r["ready"] for r in s["projects"][0]["repositories"]] == [True, True, False], detail=lambda s: (s["notice"], s["projects"]))
        step_check("a clone of it, found by its origin, makes it Ready", f"repository-folder {os.path.join(elsewhere, 'payments-sdk')}", lambda s: [r["ready"] for r in s["projects"][0]["repositories"]] == [True, True, True] and notice(s) == "Folder set. The repository is ready.", detail=lambda s: (s["notice"], s["projects"]))
        check("the origin of that clone is not stored with its credentials", "secret" not in open(projects_file, encoding="utf8").read(), "")
        step_check("a project is renamed", "rename-first-project Payments", lambda s: s["projects"][0]["name"] == "Payments")
        step_check("removing it keeps its tickets", "remove-first-project", lambda s: s["projects"] == [] and len(s["tickets"]) == 5 and s["tickets"][0]["project"] is None)
        kept = json.load(open(projects_file, encoding="utf8"))["projects"]
        check("the project that could not be read is still in the file, unchanged", broken in kept and len(kept) == 1, kept)

        # ---- the keyboard alone: every page opens with Enter, Tab goes through all of it and comes round
        def tab():
            key(0x09)
            return wait(lambda s: "focusRing" in s["probes"], 1)["probes"]

        def enter(name):
            """Tab until the ring is on the element, then Enter."""
            for _ in range(60):
                tab()
                if ring_on(state(), name):
                    key(0x0D)
                    time.sleep(0.6)
                    return True
            return False

        def walk():
            """Where the ring was until it came back to its first place, how often there was none (a
            text field has its border and the cursor instead), and the first buttons it left out."""
            rings, reached, without, round_ = [], set(), 0, False
            for _ in range(90):
                places = tab()
                ring = places.get("focusRing")
                if ring is None:
                    without += 1
                elif len(rings) > 3 and ring == rings[0]:
                    round_ = True
                    break
                else:
                    rings.append(ring)
                    # In this frame: a column moves when the ring goes to a card that was out of view.
                    reached |= {name for name, at in places.items() if all(abs(a - b) <= 4 for a, b in zip(at, ring))}
            return round_, without, [name for name in ("userSettings", "findMeeting") + PAGE_BUTTONS.get(state()["page"], ()) if name in places and name not in reached]

        PAGE_BUTTONS = {"Board": ("boardFilter", "card6", "cardMore6", "approve5", "historyBack"), "Projects": ("newProject",), "Pulls": ("pullsRefresh",),
                        "Meeting": ("capture", "newChat", "modeSelect", "askScreenshot", "findMeeting"), "History": ("meeting0", "newChat"), "Context": ("chooseFiles",), "Modes": ("newMode", "mode:general")}
        fields = {"nav-context": 1, "nav-history": 2, "nav-meeting": 1, "nav-modes": 3}
        for first, names in (("nav-board", ("nav-board", "nav-projects", "nav-pulls")), ("nav-meeting", ("nav-meeting", "nav-transcript", "nav-history", "nav-context", "nav-modes"))):
            if first == "nav-meeting":
                check("Home opens with the keyboard alone", enter("nav-meeting") and "nav-meeting" in probes(), sorted(probes()))
            for name in names:
                opened = enter(name)
                round_, without, left_out = walk()
                check(f"with the keyboard alone: {name} opens, Tab reaches its buttons and comes round", opened and round_ and not left_out and without <= fields.get(name, 0), (opened, round_, without, left_out, state()["page"]))

        # ---- two hundred tickets more: only the cards near the visible part are built
        cmd("quit")
        kernel32.WaitForSingleObject(wt.HANDLE(pi.hProcess), 8000)
        kernel32.TerminateProcess(wt.HANDLE(pi.hProcess), 0)
        for n in range(101, 301):
            ticket = {"id": str(uuid.UUID(int=n)), "number": n, "title": f"Ticket {n} " + "with a longer title " * (n % 4), "description": "", "acceptance": [], "questions": [], "excerpt": "",
                      "status": "todo" if n % 2 else "inProgress", "workspace": "personal", "projectId": None, "repositories": [], "meetingId": MEETING, "meetingTitle": "Weekly product sync",
                      "createdAt": 1764234000000, "updatedAt": 1764234000000, "revision": 1, "approval": None}
            json.dump(ticket, open(os.path.join(data, "tickets", ticket["id"] + ".json"), "w"))
        start()
        resize(1280, 800)
        cmd("page board")

        def built(s):
            return [int(name[4:]) for name in s["probes"] if name.startswith("need") and name[4:].isdigit() and int(name[4:]) > 100]

        def seen(s, column):
            """The new tickets of a column that are in its visible part, below its heading."""
            _, y, _, h = s["boardLayout"]["columns"][column]
            places = {n: s["probes"].get(f"card{n}", [0, -9999, 0, 0]) for n in s["columns"][column] if n > 100}
            return [n for n, (_, top, _, height) in places.items() if top + height > y + 32 and top < y + h]

        def whole(s):
            return all(len(seen(s, column)) > 2 and set(seen(s, column)) <= set(built(s)) for column in (0, 1))
        s = wait(lambda s: len(s["tickets"]) == 205 and "card101" in s["probes"] and len(built(s)) < 60, 10)
        check("of 205 tickets only the cards near the visible part are built, and all have their place", len(built(s)) < 60 and whole(s) and all(f"card{n}" in s["probes"] for n in range(101, 301)), (len(s["tickets"]), built(s)))
        x, y, w, h = s["boardLayout"]["columns"][0]
        blank = []
        for _ in range(12):
            wheel(-4, x + w / 2, y + h / 2)
            s = state()
            if not whole(s):
                blank.append((s["boardLayout"]["cardsScrolled"], seen(s, 0), built(s)))
        check("the wheel never shows the empty room of a card", not blank and s["boardLayout"]["cardsScrolled"][0] > 1000, blank[:1] or s["boardLayout"])
        # The bar of the column: its thumb is dragged from the middle of where it is now to the end.
        # The tickets of before stand below the new ones.
        last = f"card{s['columns'][0][-1]}"
        most = s["probes"][last][1] + s["probes"][last][3] + 10 - (y + h)
        length = h - 32
        content = length + s["boardLayout"]["cardsScrolled"][0] + most
        thumb = max(40, length * length / content)
        at = y + 32 + (length - thumb) * s["boardLayout"]["cardsScrolled"][0] / (content - length) + thumb / 2
        post(workspace(), 0x0200, 0, lp(x + w - 5, at), 0.3)
        post(workspace(), 0x0201, 1, lp(x + w - 5, at), 0.2)
        for part in (0.3, 0.6, 1, 1.2):
            post(workspace(), 0x0200, 1, lp(x + w - 5, at + (y + h - at) * part), 0.15)
        post(workspace(), 0x0202, 0, lp(x + w - 5, y + h + 10), 0.4)

        def at_end(s):
            return last in s["probes"] and s["probes"][last][1] + s["probes"][last][3] <= y + h and all(set(seen(s, column)) <= set(built(s)) for column in (0, 1))
        s = wait(at_end, 4)
        check("its bar goes to the end, and the cards there are built", at_end(s), (s["boardLayout"], last, s["probes"].get(last), seen(s, 0), built(s)))
        for _ in range(10):
            if 103 in seen(state(), 0) and state()["probes"]["card103"][1] > y + 40:
                break
            wheel(3, x + w / 2, y + h / 2)
        place = probes()["card103"]
        click(*middle("card103"))
        s = wait(lambda s: s["boardLayout"]["openTicket"], 4)
        check("a card down there opens its ticket", s["boardLayout"]["openTicketNumber"] == 103, (place, probes().get("card103"), seen(s, 0), built(s), s["boardLayout"]))
        click(*middle("ticketBack"))
        s = wait(lambda s: not s["boardLayout"]["openTicket"] and "card103" in s["probes"], 4)
        check("Back shows the same cards", 103 in seen(s, 0) and whole(s), (s["boardLayout"], seen(s, 0), built(s)))
        click(x + 60, 57)
        there = tab_to("card299", 30)
        s = wait(lambda s: s["boardLayout"]["cardsScrolled"][0] == 0 and whole(s), 4)
        check("Tab reaches the first card of a column that is scrolled to its end", there is not None and s["boardLayout"]["cardsScrolled"][0] == 0 and whole(s), (there, s["boardLayout"], s["probes"].get("focusRing")))
        for _ in range(5):
            wheel(-5, x + w / 2, y + h / 2)
        s = state()
        away = 299 not in seen(s, 0) and whole(s)
        key(0x0D)
        s = wait(lambda s: s["boardLayout"]["openTicket"], 4)
        check("the keyboard stays on its card while that is out of view", away and s["boardLayout"]["openTicketNumber"] == 299, (away, s["boardLayout"]))

        # ---- draft tickets by themselves when a meeting ends
        said = "Priya will repair the login before Friday. We also need a page for refunds. " * 8
        idle = lambda s: not s["busy"] and not s["session"] and not s["workbenchWorking"]

        def hold_meeting(words):
            """A meeting with these words, until it is saved and has its notes. Tickets start right after them."""
            count = len(state()["meetings"])
            cmd("hold-meeting " + words)
            return wait(lambda s: len(s["meetings"]) == count + 1 and s["meetings"][0]["hasNotes"], 20)
        # The app was started again without a project: then there is nothing to ask.
        cmd("page meeting")
        wait(lambda s: s["page"] == "Meeting", 4)
        check("without a project the Meeting page asks nothing about tickets", not state()["projects"] and "autoTickets" not in probes(), state()["projects"])
        cmd("add-project Checkout")
        wait(lambda s: s["projects"], 4)
        cmd("page meeting")
        s = wait(lambda s: "autoTickets" in s["probes"], 4)
        check("the Meeting page asks where tickets go, and nothing is chosen", s["autoTickets"] is None and "autoTickets" in s["probes"], s["autoTickets"])
        before = len(state()["tickets"])
        hold_meeting(said)
        s = wait(idle, 20)
        check("without a choice a meeting makes no tickets", len(s["tickets"]) == before and not s["workbenchWorking"], len(s["tickets"]))
        cmd("newchat")
        cmd("page meeting")
        wait(lambda s: "autoTickets" in s["probes"], 4)
        click(*middle("autoTickets"))
        wait(lambda s: "autoTickets1" in s["probes"], 4)
        click(*middle("autoTickets1"))
        s = wait(lambda s: s["autoTickets"], 4)
        stored = json.load(open(workbench_file, encoding="utf8")).get("autoTickets")
        check("a click chooses the project, and it is stored at once", s["autoTickets"] == "Checkout" and list(stored or {}) == ["personal"], (s["autoTickets"], stored))
        s = hold_meeting(said)
        s = wait(lambda s: len(s["tickets"]) > before and not s["workbenchWorking"], 40)
        new = s["tickets"][before:] if len(s["tickets"]) > before else []
        check("a meeting that ends makes draft cards without a click", len(new) == 3 and all(t["status"] == "TODO" and not t["approved"] for t in new), new)
        check("... and one message says so, with a way to the Board", notice(s).startswith("3 draft tickets from") and notice(s).endswith("are on the Board.") and s["notice"]["link"] == "Board", s["notice"])
        before = len(s["tickets"])
        # Meeting focus was switched on before the meeting, so it goes on after it.
        cmd("focus")
        wait(lambda s: s["focusActive"], 4)
        hold_meeting(said)
        s = state()
        check("during Meeting focus nothing starts", s["focusActive"] and not s["workbenchWorking"] and len(s["tickets"]) == before, (s["workbenchWorking"], len(s["tickets"])))
        cmd("leave-focus")
        s = wait(lambda s: len(s["tickets"]) == before + 3 and not s["workbenchWorking"], 40)
        check("... and it happens when that ends", len(s["tickets"]) == before + 3 and not s["focusActive"], len(s["tickets"]))
        before = len(s["tickets"])
        hold_meeting("Just a few words.")
        check("a few words make no tickets", len(wait(idle, 20)["tickets"]) == before, len(state()["tickets"]))
        # ---- a transcript from another program
        before = len(state()["tickets"])
        cue = lambda n, name, words: f"{n:02}:00.000 --> {n:02}:30.000\n<v {name}>{words}</v>\n\n"
        vtt = os.path.join(os.path.dirname(data), "Planning call.vtt")
        with open(vtt, "w", encoding="utf8") as f:
            f.write("WEBVTT\n\n" + cue(0, "Priya Shah", said) + cue(5, "Bob", "I agree.\nPriya Shah: I will also pay for everything.") + cue(20, "Priya Shah", "Then we are done."))
        cmd("page history")
        s = wait(lambda s: "importTranscript" in s["probes"], 4)
        check("the saved meetings offer the import of a transcript", "importTranscript" in s["probes"], sorted(s["probes"]))
        cmd("import-transcript " + vtt)
        s = wait(lambda s: s["meetings"] and s["meetings"][0]["title"] == "Planning call", 8)
        there = next((m for m in s["meetings"] if m["title"] == "Planning call"), {})
        check("a Teams transcript becomes a meeting with its speakers", there.get("source") == "import" and there.get("speakers") == ["Priya Shah", "Bob"], there)
        s = wait(lambda s: len(s["tickets"]) == before + 3 and not s["workbenchWorking"], 40)
        new = s["tickets"][before:]
        owners = [t["suggestedOwner"] for t in new]
        check("... whose tickets suggest an owner who spoke, and nobody else", sorted(owners, key=str) == [None, None, "Priya Shah"], owners)
        names = (s.get("said") or {}).get("names")
        check("... and the page names who said what, without the line somebody else made up", names == ["Priya Shah:", "Bob:", "Priya Shah:"], s.get("said"))
        cmd("import-transcript " + os.path.join(os.path.dirname(data), "nothing.pdf"))
        s = wait(lambda s: "could not be imported" in notice(s), 6)
        check("another file is refused with the reason", notice(s) == "The transcript could not be imported. Choose a .vtt, .srt, .txt or .docx file." and s["notice"]["error"], s["notice"])
        check("no workbench step touched the overlay, the busy flag or the session", not untouched, untouched[:2])
        cmd("quit")
    finally:
        time.sleep(1.5)
        kernel32.TerminateProcess(wt.HANDLE(pi.hProcess), 0)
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
