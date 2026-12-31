"""Runs the app on a hidden Windows desktop and drives it with posted window messages.

Nothing appears on the screen, and the real mouse and keyboard are never touched. The
clipboard is written only if the unreadable-document check fails. Shortcuts are blank in
the test settings, except one unused combination that stealth needs.
Limits: a hidden desktop has no foreground window and no screen capture, and posted messages
go straight to the window, so this does not prove which window real input would reach.
usage: python hidden_desktop.py <app.exe> <mock.exe> <workdir> [--baseline]
"""
import base64, ctypes, ctypes.wintypes as wt, json, os, shutil, socket, subprocess, sys, threading, time

app, mock, work = (os.path.abspath(p) for p in sys.argv[1:4])
# One hidden desktop for each run, so that two scripts can run at the same time.
DESKTOP = f"commit-bird-hidden-test-{os.getpid()}"
user32, kernel32 = ctypes.WinDLL("user32", use_last_error=True), ctypes.WinDLL("kernel32", use_last_error=True)
user32.CreateDesktopW.restype = wt.HANDLE
user32.CreateDesktopW.argtypes = [wt.LPCWSTR, wt.LPCWSTR, ctypes.c_void_p, wt.DWORD, wt.DWORD, ctypes.c_void_p]
user32.SetThreadDesktop.argtypes = [wt.HANDLE]
user32.CloseDesktop.argtypes = [wt.HANDLE]
user32.PostMessageW.argtypes = [wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM]
user32.GetWindowLongW.argtypes = [wt.HWND, ctypes.c_int]
user32.IsWindowVisible.argtypes = [wt.HWND]
user32.SetActiveWindow.argtypes = [wt.HWND]
user32.ClientToScreen.argtypes = [wt.HWND, ctypes.POINTER(wt.POINT)]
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


class GUITHREADINFO(ctypes.Structure):
    _fields_ = [("cbSize", wt.DWORD), ("flags", wt.DWORD), ("hwndActive", wt.HWND), ("hwndFocus", wt.HWND), ("hwndCapture", wt.HWND),
                ("hwndMenuOwner", wt.HWND), ("hwndMoveSize", wt.HWND), ("hwndCaret", wt.HWND), ("rcCaret", wt.RECT)]


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


results = []


def check(name, ok, detail=""):
    results.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + (f"  [{detail}]" if not ok else ""), flush=True)


def main():
    baseline = "--baseline" in sys.argv
    shutil.rmtree(work, ignore_errors=True)
    auto, data = os.path.join(work, "auto"), os.path.join(work, "data")
    os.makedirs(auto)
    os.makedirs(data)
    names = ["HOTKEY", "SCREENSHOT_HOTKEY", "FULL_SCREENSHOT_HOTKEY", "STEALTH_HOTKEY", "SCREEN_ASSIST_HOTKEY", "IMPROVE_SOLUTION_HOTKEY", "CLEAR_CHAT_HOTKEY", "SETTINGS_HOTKEY"]
    names += ["OVERLAY_%s_HOTKEY" % n for n in ("TOGGLE", "LEFT", "RIGHT", "UP", "DOWN", "SCROLL_UP", "SCROLL_DOWN", "OPACITY_DOWN", "OPACITY_UP", "RESET")]
    settings = {n: "" for n in names}
    settings["shortcutVersion"] = "2"
    # All hidden desktops share global hotkeys. Rooms already uses Ctrl+Alt+Shift+F20.
    settings["STEALTH_HOTKEY"] = "Ctrl+Alt+F19"
    json.dump(settings, open(os.path.join(data, "settings.json"), "w"))
    # The Meeting focus shortcut has its own file and a default; off here as well.
    json.dump({"focusHotkey": ""}, open(os.path.join(data, "workbench-settings.json"), "w"))

    desktop = user32.CreateDesktopW(DESKTOP, None, None, 0, 0x10000000, None)
    if not desktop or not user32.SetThreadDesktop(desktop):
        sys.exit(f"cannot create the hidden desktop: {ctypes.get_last_error()}")
    port = free_port()
    mock_proc = subprocess.Popen([mock], env=dict(os.environ, HOST="127.0.0.1", PORT=str(port), MOCK_DELAY_MS="5"), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    env = dict(os.environ, COMMIT_BIRD_AUTOMATION=auto, COMMIT_BIRD_DATA_DIR=data, COMMIT_BIRD_TEST_AUDIO="synthetic",
               AGENT_PROVIDER="openai", AGENT_API_KEY="mock",
               STT_PROVIDER="openai", STT_PROVIDER_API_KEY="mock", COMMIT_BIRD_OPENAI_BASE_URL=f"http://127.0.0.1:{port}/v1", COMMIT_BIRD_GROQ_BASE_URL=f"http://127.0.0.1:{port}/openai/v1")
    block = ctypes.create_unicode_buffer("\0".join(f"{k}={v}" for k, v in sorted(env.items(), key=lambda kv: kv[0].upper())) + "\0\0")
    si = STARTUPINFOW()
    si.cb = ctypes.sizeof(si)
    si.lpDesktop = DESKTOP
    pi = PROCESS_INFORMATION()
    if not kernel32.CreateProcessW(app, None, None, None, False, 0x400 | 0x08000000, block, work, ctypes.byref(si), ctypes.byref(pi)):
        mock_proc.kill()
        sys.exit(f"cannot start the app: {ctypes.get_last_error()}")
    pid = pi.dwProcessId

    def cmd(line):
        with open(os.path.join(auto, "commands.txt"), "a", encoding="utf8") as f:
            f.write(line + chr(10))

    def state():
        for _ in range(30):
            try:
                return json.load(open(os.path.join(auto, "state.json"), encoding="utf8"))
            except Exception:
                time.sleep(0.1)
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
            time.sleep(0.1)
        return state()

    def windows():
        found = []

        @ENUM
        def cb(h, _):
            p = wt.DWORD()
            user32.GetWindowThreadProcessId(h, ctypes.byref(p))
            if p.value == pid and user32.IsWindowVisible(h):
                found.append((h, bool(user32.GetWindowLongW(h, -20) & 0x8)))
            return True
        user32.EnumDesktopWindows(desktop, cb, 0)
        return found

    def overlay():
        # Stopping the recorder resizes the always-on-top dock and can
        # move it ahead of the overlay in the native window order.
        snapshot = state()
        recorder = snapshot.get("recorder") or {}
        others = [recorder.get(k) for k in ("dock", "card", "desk")]
        others.append(snapshot.get("companion"))
        excluded = {panel["hwnd"] for panel in others if panel and "hwnd" in panel}
        return next((h for h, top in windows() if top and h not in excluded), None)

    def workspace():
        return next((h for h, top in windows() if not top), None)

    def lp(x, y):
        return (int(y) & 0xFFFF) << 16 | (int(x) & 0xFFFF)

    def post(h, msg, wparam, lparam, pause):
        user32.PostMessageW(h, msg, wparam, lparam)
        time.sleep(pause)

    def click(h, x, y):
        post(h, 0x0200, 0, lp(x, y), 0.1)
        post(h, 0x0201, 1, lp(x, y), 0.05)
        post(h, 0x0202, 0, lp(x, y), 0.3)

    def key(h, vk):
        post(h, 0x0100, vk, 1, 0.05)
        post(h, 0x0101, vk, 0xC0000001, 0.5)

    def wheel(h, x, y, notches):
        """Up by this many notches. This message has the place on the screen."""
        at = wt.POINT(int(x), int(y))
        user32.ClientToScreen(h, ctypes.byref(at))
        for _ in range(notches):
            post(h, 0x020A, 120 << 16, lp(at.x, at.y), 0.05)

    def type_text(h, text):
        for c in text:
            post(h, 0x0102, ord(c), 1, 0.02)
        time.sleep(0.3)

    def focus_of(h):
        g = GUITHREADINFO()
        g.cbSize = ctypes.sizeof(g)
        user32.GetGUIThreadInfo(user32.GetWindowThreadProcessId(h, None), ctypes.byref(g))
        return g.hwndFocus

    def activate(h):
        """What a real click does to the window: make it its thread's active window."""
        tid, me = user32.GetWindowThreadProcessId(h, None), kernel32.GetCurrentThreadId()
        user32.AttachThreadInput(me, tid, True)
        user32.SetActiveWindow(h)
        time.sleep(0.2)
        user32.AttachThreadInput(me, tid, False)

    def settled():
        """The overlay rect once it has stopped resizing."""
        last, same = None, 0
        for _ in range(60):
            r = state()["overlayRect"]
            same = same + 1 if r == last else 0
            if same >= 6:
                break
            last = r
            time.sleep(0.1)
        return last

    def spot(name):
        """The middle of a part of the overlay, as the app measured it, in whole client pixels."""
        x, y, w, h = wait(lambda s: name in s["overlayProbes"])["overlayProbes"][name]
        return int(x + w / 2), int(y + h / 2)

    def toolbar_gap():
        """The gap between the live status and the controls, away from the drag handle."""
        if baseline:
            places = wait(lambda s: {"settings", "screen"} <= set(s["overlayProbes"]))["overlayProbes"]
            (ax, ay, aw, ah), (bx, _, _, _) = places["settings"], places["screen"]
            assert bx - (ax + aw) > 20, places
            return (ax + aw + bx) / 2, ay + ah / 2
        return spot("headerGap")

    def show():
        if not state()["overlayShown"]:
            cmd("toggle-overlay")
        wait(lambda s: s["overlayShown"])
        time.sleep(0.3)
        return overlay(), settled()

    def hide():
        if state()["overlayShown"]:
            cmd("toggle-overlay")
            wait(lambda s: not s["overlayShown"])

    def esc_hides(label, h):
        key(h, 0x1B)
        s = wait(lambda s: not s["overlayShown"], 3)
        check(f"Esc hides the overlay {label}", not s["overlayShown"], (s["overlayRect"], s["overlayShown"]))

    def close_and_reopen(label, h):
        before = state()
        buttons = before["overlayProbes"]
        x, y, width, height = buttons["closeOverlay"]
        _, _, w, _ = before["overlayRect"]
        check(label + " has a full-size close button at the top right",
              width >= 30 and height >= 30 and w * .75 < x and x + width <= w and y < height, (w, buttons))
        click(h, *spot("closeOverlay"))
        hidden = wait(lambda s: not s["overlayShown"] and not s["overlayVisible"], 3)
        check(label + " closes the whole popup", not hidden["overlayShown"] and not hidden["overlayVisible"])
        restored, _ = show()
        after = state()
        check(label + " reopens with the same content and session",
              restored == h and after["overlayShown"] and all(before[k] == after[k] for k in
              ("session", "listening", "overlayLayout", "overlayCue", "displayedReply")))
        return after

    def conversation_after(n):
        wait(lambda s: not s["busy"] and len(s["conversation"]) > n, 10)
        time.sleep(0.5)
        wait(lambda s: not s["busy"], 10)
        return [t["q"] for t in state()["conversation"][n:]]

    def new_chat():
        cmd("newchat")
        wait(lambda s: not s["conversation"])

    try:
        s = wait(lambda s: s.get("overlayRect"), 20)
        check("app runs on the hidden desktop", bool(s.get("overlayRect")) and len(windows()) >= 1, (s, windows()))

        # ---- Esc
        h, r = show()
        esc_hides("with nothing focused in it", h)
        for label, spots in (("after clicking the composer", [lambda: spot("composer")]), ("after clicking the header", [lambda: spot("header")]),
                             ("after clicking a gap in the toolbar", [toolbar_gap]), ("after clicking the mode list twice", [lambda: spot("mode")] * 2)):
            h, r = show()
            for at in spots:
                click(h, *at())
                settled()
            esc_hides(label, h)
        h, r = show()
        click(h, *spot("mode"))
        opened = settled()
        check("the mode list opens", opened[3] > r[3] + 20, (r, opened))
        esc_hides("with the mode list open", h)
        h, r = show()
        click(h, *spot("mode"))
        closed = settled()
        check("the mode list closes", closed[3] < opened[3] - 20, (opened, closed))
        click(h, *spot("composer"))
        type_text(h, "typed question")
        key(h, 0x0D)
        asked = conversation_after(0)
        check("typing in the composer and Enter asks it", asked == ["typed question"], asked)
        if not baseline:
            # All three presentations share one overlay and one draft. A resize
            # must shrink the native hit area, not only the painted surface.
            def layout(choice, name):
                click(h, *spot("overlayMore"))
                wait(lambda s: choice in s["overlayProbes"])
                settled()
                click(h, *spot(choice))
                s = wait(lambda s: s["overlayLayout"] == name and choice not in s["overlayProbes"])
                check("switch to " + name, s["overlayLayout"] == name and s["meetingLayout"] == "conversation", s["overlayLayout"])
                return settled()

            s = state()
            check("Glance is the overlay default", s["overlayLayout"] == "glance", s["overlayLayout"])
            original, wide = s["latestReply"], settled()
            click(h, *spot("composer"))
            type_text(h, "a draft across layouts")
            close_and_reopen("Glance with a draft", h)
            click(h, *spot("saveOverlay"))
            s = wait(lambda s: s["savedAnswerCount"] == 1)
            check("Save bookmarks the visible answer", s["savedAnswerCount"] == 1, s["savedAnswerCount"])
            side = layout("overlaySidecar", "sidecar")
            s = state()
            check("Sidecar shows transcript and the same answer", "overlayTranscript" in s["overlayProbes"] and
                  s["displayedReply"] == original and "unsaveOverlay" in s["overlayProbes"] and side[2] < wide[2], (side, wide))
            close_and_reopen("Sidecar", h)
            click(h, *spot("toggleTranscript"))
            wait(lambda s: "overlayTranscript" not in s["overlayProbes"])
            check("the transcript can be tucked away", "overlayTranscript" not in state()["overlayProbes"], sorted(state()["overlayProbes"]))
            click(h, *spot("collapseOverlay"))
            tiny = settled()
            check("collapse reduces the popup", tiny[3] < side[3] and "expandOverlay" in state()["overlayProbes"], (tiny, side))
            close_and_reopen("Collapsed overlay", h)
            click(h, *spot("expandOverlay"))
            settled()
            with open(os.path.join(data, "workbench-settings.json"), encoding="utf8") as f:
                check("Sidecar was saved independently of the Meeting layout", json.load(f)["overlayLayout"] == "sidecar", "workbench-settings.json")
            strip = layout("overlayCueStrip", "cueStrip")
            check("Cue strip keeps the composer tucked away", strip[2] > wide[2] and "composer" not in state()["overlayProbes"], strip)
            click(h, *spot("unsaveOverlay"))
            s = wait(lambda s: s["savedAnswerCount"] == 0)
            check("Cue strip can remove the same bookmark", s["savedAnswerCount"] == 0, s["savedAnswerCount"])
            click(h, *spot("nextCue"))
            s = wait(lambda s: s["overlayCue"] == 2)
            check("Next cue advances the text", s["overlayCue"] == 2, s["overlayCue"])
            settled()
            close_and_reopen("Cue strip on a later cue", h)
            click(h, *spot("overlayMore"))
            wait(lambda s: "overlayGlance" in s["overlayProbes"])
            settled()
            click(h, *spot("overlayMore"))
            s = wait(lambda s: "prevCue" in s["overlayProbes"])
            check("closing More preserves the current cue", s["overlayCue"] == 2, s["overlayCue"])
            settled()
            click(h, *spot("prevCue"))
            s = wait(lambda s: s["overlayCue"] == 1)
            check("Previous cue returns to the first cue", s["overlayCue"] == 1, s["overlayCue"])
            settled()
            click(h, *spot("cueAsk"))
            wait(lambda s: "composer" in s["overlayProbes"])
            settled()
            click(h, *spot("composer"))
            key(h, 0x0D)
            check("Ask sends the original draft once", conversation_after(1) == ["a draft across layouts"], state()["conversation"])
            back = layout("overlayGlance", "glance")
            check("Glance returns to its original width", back[2] == wide[2], (wide, back))
        esc_hides("after an answer", h)
        new_chat()

        # ---- keyboard focus of the window itself
        h, r = show()
        w = workspace()
        activate(w)
        check("activating the workspace gives it the keyboard", focus_of(w) == w, (w, focus_of(w)))
        activate(h)
        check("activating the overlay gives it the keyboard", focus_of(h) == h, (h, focus_of(h)))
        if not baseline:
            check("the overlay test owns its stealth shortcut", state()["stealthAvailable"], settings["STEALTH_HOTKEY"])
        cmd("stealth")
        wait(lambda s: s["stealth"])
        time.sleep(0.6)
        on = user32.GetWindowLongW(h, -20)
        cmd("stealth")
        wait(lambda s: not s["stealth"])
        time.sleep(0.8)
        off = user32.GetWindowLongW(h, -20)
        check("stealth off lets a click focus the overlay again", on & 0x08000000 and not off & 0x08000000, (hex(on), hex(off)))

        # ---- handle drag
        def drag(steps, dx, dy):
            """Client coordinates move with the window, so each step is relative to its new place."""
            post(h, 0x0200, 0, lp(hx, hy), 0.1)
            post(h, 0x0201, 1, lp(hx, hy), 0.15)
            for _ in range(steps):
                post(h, 0x0200, 1, lp(hx + dx, hy + dy), 0.12)
            post(h, 0x0202, 0, lp(hx, hy), 0.5)

        h, r = show()
        hx, hy = spot("handle")
        drag(10, 10, 5)
        r2 = state()["overlayRect"]
        check("dragging the handle moves the overlay with the cursor", (r2[0] - r[0], r2[1] - r[1]) == (100, 50), (r, r2))
        post(h, 0x0200, 0, lp(hx + 60, hy + 40), 0.3)
        check("the overlay stops following after release", state()["overlayRect"] == r2, (r2, state()["overlayRect"]))
        # A fast drag puts the cursor outside the window before it can follow.
        drag(1, -80, -60)
        r3 = state()["overlayRect"]
        check("a fast drag that leaves the window still follows", (r3[0] - r2[0], r3[1] - r2[1]) == (-80, -60), (r2, r3))
        drag(1, -20, -10)
        r4 = state()["overlayRect"]
        check("dragging again works", (r4[0] - r3[0], r4[1] - r3[1]) == (-20, -10), (r3, r4))
        x, y = spot("composer")
        post(h, 0x0200, 0, lp(x, y), 0.1)
        post(h, 0x0201, 1, lp(x, y), 0.1)
        post(h, 0x0200, 1, lp(x + 50, y + 15), 0.2)
        post(h, 0x0202, 0, lp(x + 50, y + 15), 0.3)
        check("dragging elsewhere does not move it", state()["overlayRect"] == r4, (r4, state()["overlayRect"]))
        cmd("reset-overlay")
        settled()

        # ---- Ctrl+Enter
        # No question, no screen, no session: the overlay appears and takes the keyboard.
        hide()
        activate(workspace())
        if not baseline:
            cmd("ask-shortcut")
            wait(lambda s: s["overlayShown"], 4)
            time.sleep(0.6)
            h = overlay()
            check("Ctrl+Enter from elsewhere shows the overlay", bool(h), windows())
            check("... and gives it the keyboard", h and focus_of(h) == h, (h, focus_of(workspace())))
            if h:
                type_text(h, "typed at once")
                key(h, 0x0D)
                asked = conversation_after(0)
                check("... so a question can be typed at once", asked == ["typed at once"], asked)
                esc_hides("after Ctrl+Enter opened it", h)
            new_chat()

            # Only the target window's question is sent.
            h, r = show()
            for target in ("workspace", "overlay"):
                click(h, *spot("composer"))
                type_text(h, "from the overlay")
                cmd("type-workspace from the workspace")
                time.sleep(0.4)
                n = len(state()["conversation"])
                cmd(f"ask-in {target}")
                asked = conversation_after(n)
                check(f"Ctrl+Enter in the {target} sends only that window's question", asked == [f"from the {target}"], (asked, state()["overlayText"]))
                new_chat()
                time.sleep(0.4)
                h, r = show()
            # From another page the workspace goes back to Meeting first (`showPage("meeting")`).
            cmd("page settings")
            wait(lambda s: s["page"] == "Settings")
            w = workspace()
            activate(w)

            def select_menu(probe):
                s = wait(lambda s: probe in s["probes"])
                x, y, width, height = s["probes"][probe]
                click(w, int(x + width / 2), int(y + height / 2))

            select_menu("settings:meeting")
            for probe, value in (("overlaySidecar", "sidecar"), ("overlayCueStrip", "cueStrip"), ("overlayGlance", "glance")):
                select_menu("settingsOverlayLayout")
                select_menu(probe)
                s = wait(lambda s: s["overlayLayout"] == value)
                with open(os.path.join(data, "workbench-settings.json"), encoding="utf8") as f:
                    saved = json.load(f)
                check("Settings changes and saves " + value, saved["overlayLayout"] == value and s["meetingLayout"] == "conversation", saved)
            check("Settings returns the overlay to Glance width", settled()[2] == wide[2], state()["overlayRect"])
            cmd("type-workspace from settings")
            time.sleep(0.4)
            cmd("ask-in workspace")
            asked = conversation_after(0)
            s = state()
            check("Ctrl+Enter on another page returns to Meeting and asks", s["page"] == "Meeting" and asked == ["from settings"], (s["page"], asked))
            new_chat()

        # ---- normal use still works
        cmd("chat Does chat still work?")
        check("chat still answers", conversation_after(0) == ["Does chat still work?"], state().get("overlayText"))

        # ---- the conversation of the main window: each message is a view of its own
        if not baseline:
            def answered(n):
                return wait(lambda s: not s["busy"] and len(s["conversation"]) == n and s["chat"]["messages"] == 2 * n, 12)

            def drawn():
                """The state once nothing is drawn any more: the last frame comes after the last word."""
                last = state()
                for _ in range(20):
                    time.sleep(0.3)
                    s = state()
                    if s["renders"] == last["renders"]:
                        break
                    last = s
                return s

            def built(before, s):
                return [s["renders"][name] - before["renders"][name] for name in ("answer", "message")] + [s["chat"]["moved"] - before["chat"]["moved"]]

            # A view that GPUI keeps builds all the views in it again when it is built itself. So
            # with the whole workspace kept, which the app never does on this page, the numbers of
            # the single messages say nothing.
            kept = os.environ.get("COMMIT_BIRD_KEEP_WORKSPACE") == "1"

            # GPUI builds a view again when it is drawn at another place. Beside that only three
            # messages change with a question: itself, the answer before, which loses its buttons,
            # and the answer when it is done. Each is built to be measured and once more to be kept.
            # First a page that is not full: only the question moves, when those buttons go.
            cmd("page meeting")
            new_chat()
            cmd("chat Question 1")
            answered(1)
            cmd("type-workspace Asked in the window")
            wait(lambda s: s["question"] == "Asked in the window")
            before = drawn()
            cmd("ask-in workspace")
            answered(2)
            s = drawn()
            grown, others, moved = built(before, s)
            check("the question leaves the field when it is sent", s["question"] == "" and s["conversation"][-1]["q"] == "Asked in the window", (s["question"], s["conversation"]))
            check("a growing answer is built for each of its pieces", grown >= 8, (before["renders"], s["renders"]))
            check("a page that is not full shows every message", s["chat"]["visible"] == s["chat"]["messages"] == 4, s["chat"])
            print("built on a page that is not full (growing, done, moved):", grown, others, moved, flush=True)
            if not kept:
                check("... and the messages that are done are left alone", moved <= 1 and others <= moved + 6, (grown, others, moved, s["chat"]))

            # Stop gives the question back, and it does not stand above the next answer.
            cmd("type-workspace Stop this one")
            wait(lambda s: s["question"] == "Stop this one")
            cmd("ask-in workspace")
            wait(lambda s: s["busy"] and s["question"] == "", 4)
            cmd("cancel")
            s = wait(lambda s: not s["busy"] and s["question"] != "", 8)
            check("a question that was stopped is in its field again", s["question"] == "Stop this one" and s["chat"]["messages"] == 4, (s["question"], s["chat"]))
            cmd("chat Asked from elsewhere")
            s = wait(lambda s: s["busy"] and s["chat"]["messages"] > 4, 4)
            check("... and not above the next answer", s["busy"] and s["chat"]["messages"] == 5, (s["busy"], s["chat"]))
            answered(3)
            n = 3
            for _ in range(5):
                n += 1
                cmd(f"chat Question {n}")
                s = answered(n)
            check("every question and every answer is a message", s["chat"]["messages"] == 2 * n, (n, s["chat"]))
            check("the conversation follows its end", s["chat"]["following"], s["chat"])
            # A full page: a line that pushes the others up builds those in view once, no other does.
            before = drawn()
            n += 1
            cmd(f"chat Question {n}")
            answered(n)
            s = drawn()
            grown, others, moved = built(before, s)
            check("on a full page only messages in view are drawn", 0 < s["chat"]["visible"] < s["chat"]["messages"], s["chat"])
            print("built on a full page (growing, done, moved):", grown, others, moved, flush=True)
            if not kept:
                check("... and those that are done are built only when a new line moves them", grown >= 8 and others <= moved + 6, (grown, others, moved, s["chat"]))
                # All of them with every piece of the answer is what it must never be again.
                check("... which is far from all of them with every piece", others * 2 < grown * s["chat"]["visible"], (grown, others, moved, s["chat"]))

            # The wheel: the person reads further up, and a new answer does not take them away.
            w = workspace()
            x, y, width, height = wait(lambda s: "conversation" in s["probes"])["probes"]["conversation"]
            wheel(w, x + width / 2, y + height / 2, 3)
            s = wait(lambda s: not s["chat"]["following"], 4)
            check("scrolling up stops following", not s["chat"]["following"], s["chat"])
            before = drawn()
            n += 1
            cmd("chat Asked while reading")
            answered(n)
            s = drawn()
            grown, others, moved = built(before, s)
            print("built on a full page, scrolled up (growing, done, moved):", grown, others, moved, flush=True)
            if not kept:
                check("nothing moves while the person reads, so no message that is done is built for it", moved == 0 and others <= 6, (grown, others, moved, s["chat"]))
            check("... also when a new answer comes", not s["chat"]["following"] and s["chat"]["messages"] == 2 * n, s["chat"])
            click(w, x + width / 2, y + height - 24)
            s = wait(lambda s: s["chat"]["following"], 4)
            check("Jump to the newest goes to the end and follows again", s["chat"]["following"], s["chat"])

            # The mode is chosen in the composer, at the foot of the window.
            x, y, width, height = wait(lambda s: "modeSelect" in s["probes"])["probes"]["modeSelect"]
            click(w, x + width / 2, y + height / 2)
            s = wait(lambda s: "selectOption1" in s["probes"], 4)
            rows = [place for name, place in s["probes"].items() if name.startswith("selectOption")]
            check("the list of modes opens above the composer", len(rows) > 2 and all(top >= 0 and top + high <= y for _, top, _, high in rows), (y, rows))
            ox, oy, owidth, ohigh = s["probes"]["selectOption1"]
            mode = s["selectedMode"]
            click(w, ox + owidth / 2, oy + ohigh / 2)
            s = wait(lambda s: s["selectedMode"] != mode, 4)
            check("a click chooses the mode", s["selectedMode"] != mode, s["selectedMode"])
            cmd(f"mode {mode}")
            wait(lambda s: s["selectedMode"] == mode, 4)

        # ---- a screenshot question with an unreadable context document. Screen capture does
        # not work on a hidden desktop, so the picture comes from a file.
        if not baseline:
            broken = [{"id": "broken", "name": "broken.txt", "path": os.path.join(data, "missing.txt"), "size": 1, "addedAt": "2026-01-01T00:00:00.000Z"}]
            json.dump(broken, open(os.path.join(data, "context-files.json"), "w"))
            # The built-in modes use no documents; a custom one can.
            cmd("save-mode With documents|Use my documents.")
            s = wait(lambda s: s["selectedMode"] != "general", 4)
            check("a mode that uses documents is active", s["selectedMode"] != "general", s["selectedMode"])
            n = len(state()["conversation"])
            png = os.path.join(work, "shot.png")
            open(png, "wb").write(base64.b64decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=="))
            cmd(f"screenshot-file {png}")
            time.sleep(0.5)
            s = wait(lambda s: not s["busy"] and s["status"] == "Error", 12)
            expected = 'Could not read context document "broken.txt". Remove it and import it again.'
            check("a screenshot question reports an unreadable context document", s["status"] == "Error" and s["overlayText"] == expected, (s["status"], s["overlayText"]))
            check("... asks nothing, and the app is usable afterwards", len(s["conversation"]) == n and not s["busy"], (s["conversation"], s["busy"]))
            check("... and the overlay is back on screen", s["overlayShown"], s["overlayShown"])
        if not baseline and state().get("syntheticInputs"):
            new_chat()
            cmd("capture")
            s = wait(lambda s: s["listening"])
            check("synthetic audio is running", s["listening"] and s["session"])
            h, _ = show()
            s = close_and_reopen("While listening", h)
            check("closing leaves capture running", s["listening"] and s["session"])
            layout("overlayCueStrip", "cueStrip")
            cmd("end")
            s = wait(lambda s: not s["session"] and not s["busy"], 12)
            h, _ = show()
            check("the stopped recording is in Cue strip", not s["session"] and "cueAsk" in state()["overlayProbes"])
            close_and_reopen("Cue strip after recording stops", h)
        cmd("quit")
    finally:
        time.sleep(1.5)
        kernel32.TerminateProcess(pi.hProcess, 0)
        mock_proc.kill()
        user32.CloseDesktop(desktop)
    print(f"{sum(results)}/{len(results)} checks passed", flush=True)


# SetThreadDesktop needs a thread that owns no windows.
def run_checks():
    try:
        main()
    except BaseException:
        results.append(False)
        raise


t = threading.Thread(target=run_checks)
t.start()
t.join()
sys.exit(0 if results and all(results) else 1)
