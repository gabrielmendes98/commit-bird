"""Runs the app on a hidden Windows desktop and checks the view of a terminal (`ui/code/terminal.rs`)
with real shells: typed text, accents, AltGr, keys, paste, selection, copy, the menu, scrolling, size,
and that a hidden terminal costs nothing.
With `measure` it does not check but measures: the time of a frame, how often the window is built,
the CPU, and the time from a key to its character.

Same rules as hidden_desktop.py: nothing appears on the screen, the real mouse, keyboard and
clipboard are never touched, everything goes through posted window messages or the automation file.
Held keys are set in the input state that the window shares with this script for that moment.
usage: python hidden_desktop_terminal.py <app.exe> <mock.exe> <workdir> [measure]
"""
import ctypes, ctypes.wintypes as wt, json, os, shutil, socket, subprocess, sys, threading, time

app, mock, work = (os.path.abspath(p) for p in sys.argv[1:4])
MEASURE = sys.argv[4:] == ["measure"]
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
user32.VkKeyScanExW.argtypes = [wt.WCHAR, wt.HKL]
user32.GetKeyboardLayout.restype = wt.HKL
user32.GetKeyboardLayoutList.argtypes = [ctypes.c_int, ctypes.POINTER(wt.HKL)]
user32.MapVirtualKeyExW.argtypes = [wt.UINT, wt.UINT, wt.HKL]
kernel32.GetProcessTimes.argtypes = [wt.HANDLE] + [ctypes.POINTER(wt.FILETIME)] * 4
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


DESKTOP = f"commit-bird-hidden-terminal-{os.getpid()}"
CTRL, SHIFT, ALT = 0x11, 0x10, 0x12
results = []


def check(name, ok, detail=""):
    results.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + (f"  [{detail}]" if not ok else ""), flush=True)


def main():
    shutil.rmtree(work, ignore_errors=True)
    auto, data = (os.path.join(work, n) for n in ("auto", "data"))
    for folder in (auto, data):
        os.makedirs(folder)
    names = ["HOTKEY", "SCREENSHOT_HOTKEY", "FULL_SCREENSHOT_HOTKEY", "SCREEN_ASSIST_HOTKEY", "IMPROVE_SOLUTION_HOTKEY", "CLEAR_CHAT_HOTKEY", "SETTINGS_HOTKEY"]
    names += ["OVERLAY_%s_HOTKEY" % n for n in ("TOGGLE", "LEFT", "RIGHT", "UP", "DOWN", "SCROLL_UP", "SCROLL_DOWN", "OPACITY_DOWN", "OPACITY_UP", "RESET")]
    settings = {**{n: "" for n in names}, "shortcutVersion": "2", "STEALTH_HOTKEY": "Ctrl+Alt+Shift+F15"}
    json.dump(settings, open(os.path.join(data, "settings.json"), "w"))
    json.dump({"focusHotkey": "", "repoFolders": []}, open(os.path.join(data, "workbench-settings.json"), "w"))

    desktop = user32.CreateDesktopW(DESKTOP, None, None, 0, 0x10000000, None)
    if not desktop or not user32.SetThreadDesktop(desktop):
        sys.exit(f"cannot create the hidden desktop: {ctypes.get_last_error()}")
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = s.getsockname()[1]
    mock_proc = subprocess.Popen([mock], env=dict(os.environ, HOST="127.0.0.1", PORT=str(port)), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    env = dict(os.environ, COMMIT_BIRD_AUTOMATION=auto, COMMIT_BIRD_DATA_DIR=data, AGENT_PROVIDER="openai", AGENT_API_KEY="mock",
               STT_PROVIDER="openai", STT_PROVIDER_API_KEY="mock", COMMIT_BIRD_OPENAI_BASE_URL=f"http://127.0.0.1:{port}/v1", COMMIT_BIRD_GROQ_BASE_URL=f"http://127.0.0.1:{port}/openai/v1")
    env.pop("COMMIT_BIRD_KEEP_WORKSPACE", None)
    block = ctypes.create_unicode_buffer("\0".join(f"{k}={v}" for k, v in sorted(env.items(), key=lambda kv: kv[0].upper())) + "\0\0")
    pi, si = PROCESS_INFORMATION(), STARTUPINFOW()
    si.cb, si.lpDesktop = ctypes.sizeof(si), DESKTOP
    if not kernel32.CreateProcessW(app, None, None, None, False, 0x400 | 0x08000000, block, work, ctypes.byref(si), ctypes.byref(pi)):
        mock_proc.kill()
        sys.exit(f"cannot start the app: {ctypes.get_last_error()}")

    def cmd(line):
        with open(os.path.join(auto, "commands.txt"), "a", encoding="utf8") as f:
            f.write(line + chr(10))

    def state():
        for _ in range(60):
            try:
                return json.load(open(os.path.join(auto, "state.json"), encoding="utf8"))
            except Exception:
                time.sleep(0.02)
        return {}

    def wait(pred, timeout=6):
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

    def post(msg, wparam, x, y, pause):
        user32.PostMessageW(workspace(), msg, wparam, (int(y) & 0xFFFF) << 16 | (int(x) & 0xFFFF))
        time.sleep(pause)

    def click(x, y, right=False):
        down, up, button = (0x0204, 0x0205, 2) if right else (0x0201, 0x0202, 1)
        post(0x0200, 0, x, y, 0.1)
        post(down, button, x, y, 0.05)
        post(up, 0, x, y, 0.3)

    def with_held(held, act):
        """Does something while these keys count as held in the window."""
        me = kernel32.GetCurrentThreadId()
        user32.AttachThreadInput(me, tid, True)
        keys = (ctypes.c_ubyte * 256)()
        for k in held:
            keys[k] = keys[{CTRL: 0xA2, SHIFT: 0xA0, ALT: 0xA5 if CTRL in held else 0xA4}[k]] = 0x80
        user32.SetKeyboardState(keys)
        act()
        user32.SetKeyboardState((ctypes.c_ubyte * 256)())
        user32.AttachThreadInput(me, tid, False)

    def key(vk, *held, pause=0.15):
        """One key with others held, as the keyboard driver would say it."""
        extended = 0x1000000 if vk in (0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x2D, 0x2E) else 0
        scan = user32.MapVirtualKeyExW(vk, 0, layout) << 16
        down, up, context = (0x104, 0x105, 0x20000000) if held == (ALT,) else (0x100, 0x101, 0)

        def press():
            user32.PostMessageW(workspace(), down, vk, 1 | scan | extended | context)
            time.sleep(0.05)
            user32.PostMessageW(workspace(), up, vk, 0xC0000001 | scan | extended)
            time.sleep(pause)
        with_held(held, press) if held else press()

    def type_text(text):
        for c in text:
            user32.PostMessageW(workspace(), 0x0102, ord(c), 1)
            time.sleep(0.01)
        time.sleep(0.1)

    def middle(name):
        x, y, w, h = wait(lambda s: name in s["probes"])["probes"][name]
        return x + w / 2, y + h / 2

    def settled(quiet=0.35):
        """The state once the workspace was not built again for this long. The cursor of a text
        field blinks twice a second, and the workspace is built for it."""
        last = None
        for _ in range(40):
            s = state()
            if last == s["renders"]["workspace"]:
                return s
            last = s["renders"]["workspace"]
            time.sleep(quiet)
        return s

    def count(seconds):
        a, start = state()["renders"], time.perf_counter()
        time.sleep(seconds)
        b, took = state()["renders"], time.perf_counter() - start
        return {k: b[k] - a[k] for k in a}, took

    def grid(n=0, s=None):
        return (s or state())["trial"]["grids"][n]

    def rows(n=0, s=None):
        return [r.rstrip() for r in grid(n, s)["rows"]]

    def see(name, pred, timeout=6, n=0, diagnostic=None):
        s = wait(lambda s: pred(grid(n, s)), timeout)
        g = grid(n, s)
        passed = pred(g)
        if not passed and diagnostic:
            name += f" ({diagnostic(g)})"
        check(name, passed, {k: g[k] for k in g if k != "rows"} | {"rows": [r for r in rows(n, s) if r][-6:], "events": s["trial"]["events"][-4:]})
        return g

    def shows(text):
        return lambda g: text in [r.rstrip() for r in g["rows"]]

    def opened(spec, name="grids.json", prints=True):
        path, nothing = os.path.join(work, name), os.path.join(work, "nothing.json")
        json.dump([], open(nothing, "w"))
        json.dump(spec, open(path, "w", encoding="utf8"))
        cmd("trial grids " + nothing)
        wait(lambda s: s["trial"] and s["trial"].get("grids") == [])
        cmd("trial grids " + path)
        return wait(lambda s: len(s["trial"]["grids"]) == len(spec) and all(g["shown"] and (not prints or any(r.strip() for r in g["rows"])) for g in s["trial"]["grids"]), 15)

    def at(row, column, n=0, part=0.25):
        """A point in a cell, from its left edge."""
        x, y, w, hh = grid(n)["cell"]
        return x + (column + part) * w, y + (row + 0.5) * hh

    def drag(start, end, hold=0):
        post(0x0200, 0, *start, 0.05)
        post(0x0201, 1, *start, 0.05)
        post(0x0200, 1, (start[0] + end[0]) / 2, (start[1] + end[1]) / 2, 0.05)
        post(0x0200, 1, *end, 0.05 + hold)
        post(0x0202, 0, *end, 0.15)

    def clicks(point, times):
        for n in range(times):
            post(0x0201, 1, *point, 0.03)
            post(0x0202, 0, *point, 0.03)
        time.sleep(0.2)

    def wheel(notches):
        x, y = at(3, 3)
        corner = wt.POINT(int(x), int(y))
        user32.ClientToScreen(workspace(), ctypes.byref(corner))
        user32.PostMessageW(workspace(), 0x020A, ctypes.c_uint32((notches * 120 & 0xFFFF) << 16).value, (corner.y & 0xFFFF) << 16 | (corner.x & 0xFFFF))
        time.sleep(0.3)

    def line(text):
        type_text(text)
        key(0x0D)

    def clip(text):
        cmd("trial clip " + json.dumps(text))
        wait(lambda s: s["trial"]["clip"] == text)

    def checks():
        # ---- a shell, its size and typed text
        opened([{"shell": "cmd", "cwd": work}])
        g = grid()
        x, y, w, hh = state()["probes"]["trialGrid0"]
        fits = (int((w - 16) / g["cell"][2]), int((hh - 16) / g["cell"][3]))
        see(f"the shell has the size of the slot, {fits[0]} x {fits[1]}", lambda g: (g["columns"], len(g["rows"])) == fits)
        check("the cells are 8 x 18", g["cell"][2:] == [8, 18], g["cell"])
        check("without a click it has no keyboard", not g["awake"] and state()["trial"]["events"] == [])
        click(*at(5, 5))
        see("a click gives it the keyboard", lambda g: g["awake"])
        check("... and the page hears of it", state()["trial"]["events"] == ["cursor true"], state()["trial"]["events"])
        line("echo \u00e9 \u00e3 \u00e7 \u00df \u20ac")
        see("accents and the euro sign arrive as typed", shows("\u00e9 \u00e3 \u00e7 \u00df \u20ac"))
        type_text("echo abx")
        key(0x08)
        type_text("c")
        key(0x0D)
        see("Backspace takes one character away", shows("abc"))
        for c in "ECHO":
            key(ord(c), pause=0.02)
        key(0x20, pause=0.02)
        for c in "KEYS":
            key(ord(c), pause=0.02)
        key(0x0D)
        see("pressed keys come once, as the system translates them", shows("keys"))
        key(0x26)
        see("Up brings the last line back", lambda g: g["rows"][g["cursor"][0]].rstrip().endswith("echo keys"))
        key(0x1B)
        see("Esc empties it", lambda g: g["rows"][g["cursor"][0]].rstrip().endswith(">"))

        # ---- AltGr and dead keys, with the layout the window has
        found = None
        for vk in [*range(0x30, 0x3A), *range(0x41, 0x5B), *range(0xBA, 0xC1), *range(0xDB, 0xE0), 0xE2]:
            for c in "\u00b2\u00b3\u00a3\u20ac@\\{[":
                scan = user32.VkKeyScanExW(c, layout) & 0xFFFF
                if scan >> 8 == 6 and scan & 0xFF == vk:
                    found = found or (vk, c)
        print(f"layout {(layout or 0) & 0xFFFFFFFF:#x}, AltGr gives {found and ascii(found[1])}", flush=True)
        # What the system makes of AltGr and a key: a character, while Ctrl and Alt are held.
        type_text("echo ")
        with_held([CTRL, ALT], lambda: type_text("\u00b2\u00a3"))
        key(0x0D)
        see("a character that comes while Ctrl and Alt are held is text", shows("\u00b2\u00a3"))
        if found:
            type_text("echo ")
            key(found[0], CTRL, ALT)
            key(0x0D)
            see("AltGr gives its character, once", shows(found[1]))
        dead = {0x4160416: (0xDE, None, "\u00e3")}.get((layout or 0) & 0xFFFFFFFF)
        if dead:
            type_text("echo ")
            key(dead[0])
            key(0x41)
            key(0x0D)
            see("a dead key goes into the next letter", shows(dead[2]))

        # ---- every other key, as a program sees it
        script = os.path.join(work, "keys.ps1")
        open(script, "w").write("[Console]::TreatControlCAsInput = $true\n'ready'\nwhile (1) { $k = [Console]::ReadKey($true); if ($k.Key -eq 'Q') { break }; \"$([int]$k.Modifiers) $($k.Key) $([int]$k.KeyChar)\" }\n")
        line(f"cls & powershell -NoProfile -ExecutionPolicy Bypass -File keys.ps1")
        see("a program that reads keys runs", shows("ready"), 20)
        told = len(state()["trial"]["events"])
        for name, vk, held, wanted in [("Ctrl+R", 0x52, [CTRL], "4 R 18"), ("Ctrl+C without a selection", 0x43, [CTRL], "4 C 3"), ("Ctrl+K", 0x4B, [CTRL], "4 K 11"),
                                       ("Tab", 0x09, [], "0 Tab 9"), ("Shift+Tab", 0x09, [SHIFT], "2 Tab 9"), ("Esc", 0x1B, [], "0 Escape 27"), ("Left", 0x25, [], "0 LeftArrow 0"),
                                       ("Ctrl+Left", 0x25, [CTRL], "4 LeftArrow 0"), ("Shift+Right", 0x27, [SHIFT], "2 RightArrow 0"), ("Home", 0x24, [], "0 Home 0"), ("Delete", 0x2E, [], "0 Delete 0"),
                                       ("F5", 0x74, [], "0 F5 0"), ("Alt+B", 0x42, [ALT], "1 B 98"), ("Page Up", 0x21, [], "0 PageUp 0"), ("Ctrl+V", 0x56, [CTRL], "4 V 22")]:
            before = rows().count(wanted)
            key(vk, *held)
            see(f"{name} goes to the program", lambda g: [r.rstrip() for r in g["rows"]].count(wanted) == before + 1, 3)
        key(0x0D, CTRL)
        time.sleep(0.2)
        print("Ctrl+Enter arrives as", [r for r in rows() if r][-1], flush=True)
        key(0x21, CTRL)
        key(0x22, CTRL)
        key(0x54, CTRL, SHIFT)
        key(0x57, CTRL, SHIFT)
        check("the keys of the tabs go to the page", state()["trial"]["events"][told:] == ["Previous", "Next", "New", "Close"], state()["trial"]["events"][told:])
        check("... and the app did nothing else with any of them", state()["page"] == "Code" and not state()["listening"], state()["page"])
        type_text("q")

        # ---- select and copy
        line("cls & echo alpha beta gamma& echo see https://example.com/a_b, ok")
        see("text to select", shows("alpha beta gamma"))
        row = rows().index("alpha beta gamma")
        drag(at(row, 6), at(row, 9, part=0.75))
        see("dragging selects from cell to cell", lambda g: g["selected"] == "beta")
        key(0x43, CTRL)
        s = wait(lambda s: s["trial"]["clip"] == "beta")
        check("Ctrl+C copies it and takes the selection away", s["trial"]["clip"] == "beta" and grid()["selected"] is None, s["trial"]["clip"])
        clicks(at(row, 12), 2)
        see("a double click takes the word", lambda g: g["selected"] == "gamma")
        clicks(at(row, 2), 3)
        see("a triple click takes the line", lambda g: (g["selected"] or "").rstrip() == "alpha beta gamma")
        key(0x43, CTRL, SHIFT)
        check("Ctrl+Shift+C copies", wait(lambda s: (s["trial"]["clip"] or "").rstrip() == "alpha beta gamma")["trial"]["clip"].rstrip() == "alpha beta gamma")
        click(*at(row, 2))
        see("a click takes the selection away", lambda g: g["selected"] is None)

        # ---- the menu
        click(*at(row + 1, 10), right=True)
        s = wait(lambda s: "terminalCopyAddress" in s["probes"])
        check("a right click on an address offers to copy it", "terminalCopyAddress" in s["probes"] and "terminalPaste" in s["probes"], list(s["probes"]))
        click(*middle("terminalCopyAddress"))
        check("... without the comma after it", wait(lambda s: s["trial"]["clip"] == "https://example.com/a_b")["trial"]["clip"] == "https://example.com/a_b", state()["trial"]["clip"])
        click(*at(row, 2), right=True)
        s = wait(lambda s: "terminalSelectAll" in s["probes"])
        check("beside an address it does not", "terminalCopyAddress" not in s["probes"])
        click(*middle("terminalSelectAll"))
        see("Select all takes everything", lambda g: "alpha beta gamma" in (g["selected"] or "") and "example" in g["selected"])
        click(*at(row, 2))

        # ---- paste
        clip("echo pasted")
        key(0x56, CTRL, SHIFT)
        see("one line is pasted at once and does not run", lambda g: g["rows"][g["cursor"][0]].rstrip().endswith(">echo pasted"))
        key(0x0D)
        see("Enter runs it", shows("pasted"))
        clip("echo first\r\necho second\r\n")
        # The next prompt comes after what the command printed, and belongs to the rows before the paste.
        wait(lambda s: rows(0, s)[grid(0, s)["cursor"][0]].endswith(">"))
        before = rows()
        key(0x56, CTRL, SHIFT)
        s = wait(lambda s: "terminalPasteNow" in s["probes"])
        check("several lines ask first, and nothing was sent", "terminalPasteNow" in s["probes"] and rows() == before and "paste 2" in s["trial"]["events"], s["trial"]["events"][-3:])
        key(0x1B, pause=0.4)
        s = wait(lambda s: "terminalPasteNow" not in s["probes"])
        check("Esc says no", "terminalPasteNow" not in s["probes"] and rows() == before, ("terminalPasteNow" in s["probes"], [r for r in before if r][-4:], [r for r in rows() if r][-4:]))
        see("... and the terminal has the keyboard again", lambda g: g["awake"])
        click(*at(2, 2), right=True)
        click(*middle("terminalPaste"))
        click(*middle("terminalPasteNow"))
        see("Paste in the menu and in the question sends them", lambda g: shows("first")(g) and any(r.rstrip().endswith("echo second") for r in g["rows"]))
        key(0x0D)
        see("the last line waits for Enter", shows("second"))

        # ---- scrolling
        line("cls & for /l %i in (1,1,300) do @echo row %i.")
        see("300 rows", shows("row 300."), 15)
        wheel(2)
        g = see("the wheel goes back", lambda g: g["offset"] > 0)
        up = g["offset"]
        key(0x21, SHIFT)
        see("Shift+Page Up goes back by a page", lambda g: g["offset"] == up + len(g["rows"]) - 1)
        type_text("x")
        see("typing returns to the end", lambda g: g["offset"] == 0)
        key(0x08)
        x, y, w, hh = state()["probes"]["trialGrid0"]
        post(0x0200, 0, x + w - 6, y + hh - 24, 0.2)
        drag((x + w - 6, y + hh - 24), (x + w - 6, y + 30))
        see("the scrollbar goes back", lambda g: g["offset"] > 100)
        wheel(-100)
        see("the wheel comes to the end again", lambda g: g["offset"] == 0)
        row = len(rows()) // 2
        first = int(rows()[row].split()[1].rstrip("."))
        post(0x0201, 1, *at(row, 0), 0.05)
        cx, cy = at(0, 2)
        post(0x0200, 1, cx, cy - 60, 1.0)
        post(0x0200, 1, cx + 1, cy - 60, 0.1)
        post(0x0202, 0, cx, cy - 60, 0.2)
        see("dragging over the edge scrolls and selects on", lambda g: g["offset"] > 5 and f"row {first - row - 5}." in (g["selected"] or ""))
        click(*at(2, 2))
        wheel(-100)

        # ---- size
        line("cls")
        size(940, 620)
        x, y, w, hh = wait(lambda s: s["probes"]["trialGrid0"][3] < 560)["probes"]["trialGrid0"]
        fits = (int((w - 16) / 8), int((hh - 16) / 18))
        see(f"a smaller window makes {fits[0]} x {fits[1]}", lambda g: (g["columns"], len(g["rows"])) == fits)
        line("mode con")
        see("the shell knows the size", lambda g: any(r.split()[-1:] == [str(fits[0])] for r in g["rows"] if r.strip()))
        size(1280, 800)
        see("and a larger one again", lambda g: g["columns"] > fits[0])

        # ---- hidden, and at rest
        line("for /l %i in (1,1,100000) do @echo flood %i")
        see("a flood draws", lambda g: any("flood 1" in r for r in g["rows"]))
        cmd("trial hide 0")
        wait(lambda s: not s["trial"]["grids"][0]["shown"])
        time.sleep(0.5)
        a = grid()
        hidden, _ = count(3)
        b = grid()
        check("hidden it is not drawn and takes no picture, while the shell prints on", hidden["terminal"] == 0 and a["drawn"] == b["drawn"] and b["generation"] > a["generation"] + 50, (hidden, a["generation"], b["generation"]))
        cmd("trial show 0")
        see("shown again it has the newest screen", lambda g: g["shown"] and g["drawn"] > b["generation"])
        click(*at(5, 5))
        key(0x43, CTRL)
        see("Ctrl+C ends the flood", lambda g: g["rows"][g["cursor"][0]].rstrip().endswith(">"))
        time.sleep(11)
        still, _ = count(3)
        check("ten seconds after the last key nothing is drawn any more", still["terminal"] == 0 and still["workspace"] == 0, still)

        # ---- a program that has printed nothing yet: a shell with a blank prompt
        check("a terminal that printed something does not say that it starts", not grid()["waits"])
        opened([{"shell": "git-bash", "cwd": work, "env": {"PS1": " "}}], "silent.json", prints=False)
        x, y, w, hh = state()["probes"]["trialGrid0"]
        fits = (int((w - 16) / 8), int((hh - 16) / 18))
        see("one that printed nothing yet says that it starts, and has the size of the slot", lambda g: g["waits"] and not any(r.strip() for r in g["rows"]) and (g["columns"], len(g["rows"])) == fits)
        click(w / 2 + x, hh / 2 + y)
        see("a press on the words gives the terminal the keyboard", lambda g: g["awake"] and g["waits"])
        # A visible grid can precede Bash reading input. PS1 is a single space, so
        # the cursor moves one column while the startup message remains visible.
        def input_status(g):
            # Keep the profile and terminal contents out of the shared CI log.
            return (f"awake={g['awake']}, waiting={g['waits']}, characters={len(g['rows'][0].strip())}, "
                    f"row={g['cursor'][0]}, column={g['cursor'][1]}, pending_frame={g['generation'] != g['drawn']}")

        see("the blank prompt is ready for typing", lambda g: g["awake"] and g["waits"] and g["cursor"] == [0, 1], diagnostic=input_status)
        type_text("abc")
        see("the first letters end the words, and no key was lost", lambda g: not g["waits"] and g["rows"][0].strip() == "abc", diagnostic=input_status)
        key(0x55, CTRL)
        key(0x4C, CTRL)
        see("a screen that is empty again later does not bring them back", lambda g: not any(r.strip() for r in g["rows"]) and not g["waits"])

    def now():
        t = wt.FILETIME()
        kernel32.GetSystemTimePreciseAsFileTime(ctypes.byref(t))
        return ((t.dwHighDateTime << 32 | t.dwLowDateTime) - 116444736000000000) / 1e7

    def busy_seconds():
        t = [wt.FILETIME() for _ in range(4)]
        kernel32.GetProcessTimes(pi.hProcess, *map(ctypes.byref, t))
        return sum((x.dwHighDateTime << 32 | x.dwLowDateTime) / 1e7 for x in t[2:])

    def cpu(name, seconds=10):
        a, start = busy_seconds(), time.perf_counter()
        drawn, took = count(seconds)
        print(f"{name}: {100 * (busy_seconds() - a) / (time.perf_counter() - start):.2f} % of one core, terminals drawn {drawn['terminal']} times in {took:.1f} s", flush=True)

    def log():
        path = os.path.join(work, f"log-{time.time_ns()}.json")
        cmd("trial log " + path)
        while not os.path.exists(path):
            time.sleep(0.05)
        return json.load(open(path, encoding="utf8"))

    def spread(values):
        v = sorted(values)
        return f"median {v[len(v) // 2]:.2f} ms, p99 {v[min(len(v) - 1, int(len(v) * 0.99))]:.2f} ms, most {v[-1]:.2f} ms"

    def frames(name, seconds=10):
        wait(lambda s: False, 1)
        cmd("trial meter on")
        time.sleep(0.3)
        a = [g["generation"] for g in state()["trial"]["grids"]]
        drawn, took = count(seconds)
        b = state()["trial"]["grids"]
        painted = log()
        cmd("trial meter off")
        print(f"{name}: in {took:.1f} s the workspace was built {drawn['workspace']} times, the shell {drawn['shell']} times", flush=True)
        for n, g in enumerate(b):
            mine = [p for p in painted if p["grid"] == n]
            print(f"  grid {n}, {g['columns']} x {len(g['rows'])}, {'shown' if g['shown'] else 'hidden'}: {(g['generation'] - a[n]) / took:.0f} new screens a second, drawn {len(mine) / (max(p['at'] for p in painted) - min(p['at'] for p in painted)) * 1e6 if mine else 0:.1f} times a second", flush=True)
            if mine:
                print(f"    the view alone: {spread([p['own'] for p in mine])}", flush=True)
                print(f"    from its render to the end of its painting: {spread([p['whole'] for p in mine])}", flush=True)
        check(f"{name}: no build of the workspace or the shell comes from output", drawn["workspace"] == 0 and drawn["shell"] == 0, drawn)

    def latency(name, times=40):
        click(*at(3, 3, part=0.5))
        key(0x0D)
        cmd("trial meter on")
        time.sleep(0.5)
        text, took = "", []
        sent = []
        for n in range(times):
            text += "abcdefghijklmnopqrstuvwxyz"[n % 26]
            sent.append(now())
            user32.PostMessageW(workspace(), 0x0102, ord(text[-1]), 1)
            time.sleep(0.11 + (n * 7 % 16) / 1000)
        time.sleep(0.5)
        painted = [p for p in log() if p["grid"] == 0]
        for n, start in enumerate(sent):
            seen = [p["at"] / 1e6 for p in painted if ">" + text[: n + 1] in p["line"] and p["at"] / 1e6 >= start]
            if seen:
                took.append((seen[0] - start) * 1000)
        cmd("trial meter off")
        print(f"{name}: {len(took)} of {times} characters, {spread(took)}", flush=True)
        check(f"{name}: every character was seen", len(took) == times, len(took))
        key(0x1B)

    def measure():
        compiling = lambda: subprocess.run(["tasklist"], capture_output=True, text=True, errors="replace").stdout.count("rustc.exe")
        print(f"rustc processes before: {compiling()}", flush=True)
        flood = os.path.join(work, "flood.py")
        open(flood, "w").write("""import os, random, sys
os.system("")  # the console takes colours from now on
words = [w * 1 for w in "alpha beta gamma delta warning: error src/main.rs 1024 == => fn let".split()]
random.seed(1)
lines = []
for _ in range(500):
    out, at = [], 0
    while at < 190:
        w = random.choice(words)
        out.append(f"\\x1b[{random.choice([0, 1, 31, 32, 33, 34, 35, 36, 90, 94, 42])}m{w}\\x1b[0m")
        at += len(w) + 1
    lines.append(" ".join(out))
while True:
    sys.stdout.write("\\n".join(random.sample(lines, 100)) + "\\n")
    sys.stdout.flush()
""")
        idle = lambda: wait(lambda s: False, 2)
        cmd("page board")
        idle()
        cpu("the app on the Board, without a terminal")
        cmd("page code")
        idle()
        cpu("the empty Code page")
        opened([{"shell": "cmd", "cwd": work}])
        idle()
        cpu("one idle terminal without the keyboard")
        line(f'"{sys.executable}" -c "import os; os.system(''); print(chr(27) + chr(91) + chr(49) + chr(32) + chr(113))"')
        click(*at(5, 5))
        time.sleep(0.5)
        print(f"the cursor blinks: {grid()['blinking']}", flush=True)
        cpu("one idle terminal with the keyboard", 8)
        time.sleep(4)
        cpu("the same, after ten seconds without a key")
        latency("from a posted key to the painted character")
        # Two terminals of 200 x 50, in letters small enough for one window.
        size(1400, 1300)
        small = {"shell": "cmd", "cwd": work, "letters": 9, "row": 11, "width": 1016, "height": 566}
        opened([small, {**small, "run": [f'"{sys.executable}" flood.py']}], "latency.json")
        wait(lambda s: any("alpha" in r for r in s["trial"]["grids"][1]["rows"]))
        latency("the same while another terminal prints without end")
        for name, spec in [("two terminals", small)]:
            opened([{**spec, "run": [f'"{sys.executable}" flood.py']}] * 2, "flood.json")
            s = wait(lambda s: all(any("alpha" in r for r in g["rows"]) for g in s["trial"]["grids"]))
            sizes = [(g["columns"], len(g["rows"])) for g in s["trial"]["grids"]]
            check("both are 200 x 50", sizes == [(200, 50)] * 2, sizes)
            print(f"  its rows look like this: {ascii(rows(0)[20][:100])}, and have {grid()['runs'] / 50:.0f} pieces of one style each", flush=True)
            frames(name)
            cpu("  the app with both", 5)
            cmd("trial hide 1")
            frames("one of them hidden")
            cpu("  the app with one hidden", 5)
        print(f"rustc processes after: {compiling()}", flush=True)

    try:
        wait(lambda s: s.get("overlayRect"), 20)
        h = workspace()
        check("the app runs on the hidden desktop", h, state().get("status"))
        tid, me = user32.GetWindowThreadProcessId(h, None), kernel32.GetCurrentThreadId()
        layout = user32.GetKeyboardLayout(tid)
        size = lambda w, hh: user32.SetWindowPos(h, None, 0, 0, w, hh, 0x2 | 0x4 | 0x10 | 0x400)
        size(1280, 800)
        # A window that is not the active one draws at half the rate.
        user32.AttachThreadInput(me, tid, True)
        user32.SetActiveWindow(h)
        user32.AttachThreadInput(me, tid, False)
        cmd("page code")
        measure() if MEASURE else checks()
        cmd("quit")
        kernel32.WaitForSingleObject(wt.HANDLE(pi.hProcess), 3000)
    finally:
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
