"""Runs the app on a hidden Windows desktop and checks the stage: the view of the main window that
draws the workspace once and terminals over it (`ui/code/stage.rs`).

A stand-in for a terminal draws itself with every frame. The workspace and the shell must not be
built again for it, and must still be built again for everything of their own: the store, the
pointer, text fields, menus, dialogs, the size of the window and the focus.
After each step the script compares what the window showed with a window that is built anew.

Same rules as hidden_desktop.py: nothing appears on the screen, the real mouse and keyboard are
never touched, everything goes through posted window messages or the automation file.
Limits: a hidden desktop has no screen capture. What lies on top is checked by what gets the click.
usage: python hidden_desktop_stage.py <app.exe> <mock.exe> <workdir> [seconds to count]
"""
import math
import ctypes, ctypes.wintypes as wt, json, os, shutil, socket, subprocess, sys, threading, time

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
user32.SetActiveWindow.argtypes = [wt.HWND]
user32.SetActiveWindow.restype = wt.HWND
user32.AttachThreadInput.argtypes = [wt.DWORD, wt.DWORD, wt.BOOL]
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


DESKTOP = f"commit-bird-hidden-stage-{os.getpid()}"
SECONDS = float(sys.argv[4]) if len(sys.argv) > 4 else 10
results = []


def check(name, ok, detail=""):
    results.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + (f"  [{detail}]" if not ok else ""), flush=True)


def read_measurement(result, sample_id, seconds, clock_only=False):
    """Reject stale or shortened samples. Always include delayed frames in elapsed time."""
    if not result or result["id"] != sample_id or not result.get("frames"):
        raise RuntimeError("missing render measurement")
    if result.get("clockOnly") is not clock_only:
        raise RuntimeError("wrong frame sample type")
    took = result["seconds"]
    if not math.isfinite(took) or took < seconds:
        raise RuntimeError("render measurement ended early")
    a, b = result["before"], result["after"]
    if not {"terminal", "workspace", "shell"} <= a.keys() or a.keys() != b.keys():
        raise RuntimeError("incomplete render counters")
    delta = {key: b[key] - a[key] for key in a}
    if min(delta.values()) < 0:
        raise RuntimeError("render counter reset during measurement")
    timing = result["frames"]
    if not clock_only and timing["observations"] != delta["terminal"]:
        raise RuntimeError("terminal counter disagrees with observed frames")
    return delta, took, {**timing, "compositor": result.get("compositor")}


def desktop_summary(timing, seconds):
    """Desktop-wide counters, independent of the terminal pass criterion."""
    desktop = timing.get("compositor")
    if not desktop:
        return "DWM unavailable"
    hz = desktop["nominalHz"]
    refreshes = desktop["refreshes"] / seconds
    frames = desktop["frames"] / seconds
    return f"DWM {hz:.2f} Hz nominal, {refreshes:.2f} refreshes/s, {frames:.2f} frames/s"


def clock_summary(delta, took, timing):
    """Frame opportunities while paused. Never adjust the active rate or the pass threshold."""
    hz = timing["observations"] / took
    return (f"paused clock {hz:.2f} Hz in {took:.2f}s, {timing['gaps']} gaps over 25 ms, "
            f"{timing['inactive']} inactive ticks, {delta['terminal']} terminal redraws, {desktop_summary(timing, took)}")


def cpu_sample(process):
    """100 ns CPU ticks. System kernel time includes idle time."""
    idle, kernel, user = (wt.FILETIME() for _ in range(3))
    born, ended, app_kernel, app_user = (wt.FILETIME() for _ in range(4))
    if not kernel32.GetSystemTimes(ctypes.byref(idle), ctypes.byref(kernel), ctypes.byref(user)):
        return None
    if not kernel32.GetProcessTimes(wt.HANDLE(process), ctypes.byref(born), ctypes.byref(ended),
                                    ctypes.byref(app_kernel), ctypes.byref(app_user)):
        return None

    def ticks(value):
        return (value.dwHighDateTime << 32) + value.dwLowDateTime

    return ticks(idle), ticks(kernel) + ticks(user), ticks(app_kernel) + ticks(app_user)


def cpu_summary(before, after):
    if before is None or after is None:
        return "CPU unavailable"
    idle, total, app_ticks = (end - start for start, end in zip(before, after))
    if total <= 0 or not 0 <= idle <= total or app_ticks < 0:
        return "CPU unavailable"
    return f"host CPU {(total - idle) / total:.1%}, app CPU {app_ticks / total:.1%}"


def main():
    shutil.rmtree(work, ignore_errors=True)
    auto, data = (os.path.join(work, n) for n in ("auto", "data"))
    for folder in (auto, data):
        os.makedirs(folder)
    names = ["HOTKEY", "SCREENSHOT_HOTKEY", "FULL_SCREENSHOT_HOTKEY", "SCREEN_ASSIST_HOTKEY", "IMPROVE_SOLUTION_HOTKEY", "CLEAR_CHAT_HOTKEY", "SETTINGS_HOTKEY"]
    names += ["OVERLAY_%s_HOTKEY" % n for n in ("TOGGLE", "LEFT", "RIGHT", "UP", "DOWN", "SCROLL_UP", "SCROLL_DOWN", "OPACITY_DOWN", "OPACITY_UP", "RESET")]
    settings = {**{n: "" for n in names}, "shortcutVersion": "2", "STEALTH_HOTKEY": "Ctrl+Alt+Shift+F16"}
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
        end = time.monotonic() + timeout
        while time.monotonic() < end:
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

    def key(vk):
        user32.PostMessageW(workspace(), 0x0100, vk, 1)
        time.sleep(0.05)
        user32.PostMessageW(workspace(), 0x0101, vk, 0xC0000001)
        time.sleep(0.3)

    def type_text(text):
        for c in text:
            user32.PostMessageW(workspace(), 0x0102, ord(c), 1)
            time.sleep(0.03)
        time.sleep(0.3)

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

    def builds_again(name, act, shows=lambda s: True, least=1, quiet=1.2):
        """The workspace is built again for this, and shows what a new one would show."""
        before = settled(quiet)["renders"]
        act()
        s = wait(lambda s: s["renders"]["workspace"] >= before["workspace"] + least and shows(s), 3)
        built, good = s["renders"]["workspace"] - before["workspace"], shows(s)
        check(f"{name}: the workspace is built again", built >= least and good and s["renders"]["shell"] > before["shell"], (before, s["renders"], s["trial"], list(s["probes"])))
        kept = settled()
        cmd("trial refresh")
        anew = wait(lambda s: s["renders"]["workspace"] > kept["renders"]["workspace"])
        anew = settled()
        check(f"{name}: it shows what a new one shows", kept["probes"] == anew["probes"] and kept["trial"] == {**anew["trial"]}, {k: (v, anew["probes"].get(k)) for k, v in kept["probes"].items() if anew["probes"].get(k) != v})
        return anew

    sample_id = 0

    def count(seconds, clock_only=False):
        # The app timestamps both samples and suspends only automation file
        # I/O for the full interval. Never use a previous measurement.
        nonlocal sample_id
        sample_id += 1
        millis = math.ceil(seconds * 1000)
        if not 1 <= millis <= 300_000:
            raise ValueError("render measurement must be between 1 ms and 300 seconds")
        command = "measure-clock" if clock_only else "measure-renders"
        cmd(f"{command} {sample_id} {millis}")
        time.sleep(seconds)
        last = wait(lambda s: s["renderSample"]["id"] == sample_id, 6)
        return read_measurement(last.get("renderSample"), sample_id, seconds, clock_only)

    def activate(h):
        # The frame scheduler throttles inactive windows. Only attach queues on
        # this hidden desktop, and verify activation inside the app after a draw.
        tid, me = user32.GetWindowThreadProcessId(h, None), kernel32.GetCurrentThreadId()
        if not tid or not user32.AttachThreadInput(me, tid, True):
            raise ctypes.WinError(ctypes.get_last_error())
        try:
            user32.SetActiveWindow(h)
        finally:
            if not user32.AttachThreadInput(me, tid, False):
                raise ctypes.WinError(ctypes.get_last_error())

    try:
        wait(lambda s: s.get("overlayRect"), 20)
        h = workspace()
        check("the app runs on the hidden desktop", h, state().get("status"))
        user32.SetWindowPos(h, None, 0, 0, 1280, 800, 0x2 | 0x4 | 0x10)
        activate(h)
        cmd("page code")
        cmd("trial open")
        s = wait(lambda s: s["trial"]["shown"] and "trialSlot" in s["probes"])
        check("the stand-in is in its slot", s["trial"] and s["trial"]["shown"], s["trial"])

        # ---- what the drawing of a terminal costs the rest of the window
        settled()
        idle, took, _ = count(SECONDS)
        print(f"idle for {took:.1f} s: {idle}", flush=True)
        # Separate from both idle and busy samples. Request only GPUI frame
        # callbacks, with no terminal painting or view invalidation.
        clock = clock_summary(*count(min(3, SECONDS), clock_only=True))
        print(clock, flush=True)
        baseline = state()["renders"]["terminal"]
        cmd("trial run")
        for _ in range(3):
            warm = wait(lambda s: s["trial"]["windowActive"] and s["renders"]["terminal"] > baseline + 30, 2)
            if warm["trial"]["windowActive"]:
                break
            activate(h)
        ready = settled()
        check("the active window draws the stand-in before sampling",
              ready["trial"]["windowActive"] and ready["renders"]["terminal"] > baseline + 30)
        # A pair of samples avoids polling or profiling during the timed run.
        before = cpu_sample(pi.hProcess)
        busy, took, timing = count(SECONDS)
        load = cpu_summary(before, cpu_sample(pi.hProcess))
        print(f"drawing for {took:.1f} s: {busy} ({busy['terminal'] / took:.1f} a second)", flush=True)
        rate = busy["terminal"] / took
        active = state()["trial"]["windowActive"] and timing["inactive"] == 0
        cadence = (f"{timing['gaps']} gaps over 25 ms, max {timing['maxGapMs']:.1f} ms, "
                   f"{timing['inactive']} inactive frames, {desktop_summary(timing, took)}")
        check(f"the stand-in draws with every frame ({busy['terminal']} in {took:.3f}s, {rate:.2f} fps, active={active})",
              active and rate > 50, busy)
        check("no build of the workspace is caused by it", busy["workspace"] == 0 and idle["workspace"] == 0, (idle, busy))
        check("no build of the shell is caused by it", busy["shell"] == 0 and idle["shell"] == 0, (idle, busy))

        # ---- everything below happens while it draws
        slot = lambda: state()["probes"]["trialSlot"]
        trial = lambda: state()["trial"]
        builds_again("the pointer on a button of the sidebar", lambda: post(0x0200, 0, *middle("userSettings"), 0.1))
        builds_again("the pointer leaves it", lambda: post(0x0200, 0, *middle("trialSlot"), 0.1))
        builds_again("a click in the terminal, which takes the focus", lambda: click(*middle("trialSlot")), lambda s: s["trial"]["focused"] and s["trial"]["clicks"] == 1)
        key(0x41)
        check("its keys reach it", trial()["keys"] == 1, trial())
        builds_again("only the entity of a select changes", lambda: cmd("trial select"))
        builds_again("the select opens its menu", lambda: click(*middle("trialSelect")), lambda s: "selectOption1" in s["probes"])
        builds_again("a choice closes it", lambda: click(*middle("selectOption0")), lambda s: "selectOption1" not in s["probes"])
        # From here to the menu a text field has the focus, and its cursor blinks.
        builds_again("a click in a text field takes the focus back", lambda: click(*middle("trialField")), lambda s: not s["trial"]["focused"])
        builds_again("typing in a text field", lambda: type_text("typed in it"), lambda s: s["trial"]["field"] == "typed in it", least=9, quiet=0.3)
        check("... and not in the terminal", trial()["keys"] == 1, trial())

        # ---- what floats lies over the terminal
        clicks = trial()["clicks"]
        builds_again("a right click in the terminal opens a menu", lambda: click(*middle("trialSlot"), right=True), lambda s: "trialAsk" in s["probes"], quiet=0.3)
        (x, y, w, hh), (mx, my, mw, mh) = slot(), state()["probes"]["trialAsk"]
        cx, cy = middle("trialSlot")
        check("the menu hangs at the pointer, in the terminal", x < mx < x + w and abs(mx - cx) < 20 and 0 < my - cy < 30, (cx, cy, mx, my))
        builds_again("its row opens a dialog", lambda: click(*middle("trialAsk")), lambda s: s["trial"]["dialog"] and "trialDialogField" in s["probes"])
        check("the menu got that click, not the terminal under it", trial()["clicks"] == clicks, trial())
        click(*middle("trialDialogField"))
        builds_again("typing in the dialog", lambda: type_text("over it"), lambda s: s["trial"]["dialogField"] == "over it", least=5, quiet=0.3)
        check("the dialog got the click and the keys", trial()["clicks"] == clicks and trial()["keys"] == 1, trial())
        builds_again("Esc closes the dialog", lambda: key(0x1B), lambda s: not s["trial"]["dialog"] and s["trial"]["focused"], quiet=0.3)
        check("... the terminal has the focus again, without that key", trial()["keys"] == 1, trial())
        click(*middle("trialSlot"), right=True)
        click(*middle("trialAsk"))
        wait(lambda s: s["trial"]["dialog"])
        builds_again("a click beside the dialog closes it", lambda: click(x + w - 20, y + hh - 20), lambda s: not s["trial"]["dialog"])
        check("... and does not reach the terminal", trial()["clicks"] == clicks, trial())
        check("the terminal has the focus again", trial()["focused"], trial())

        # ---- the store: a project is added, and a message says so
        builds_again("the store changes", lambda: cmd("add-project Checkout"), lambda s: s["notice"])
        cmd("add-project Second")
        told = time.time()
        wait(lambda s: "Second" in json.dumps(s["projects"]))
        time.sleep(0.3)
        px, py, pw, ph = state()["probes"]["page"]
        at = px + pw / 2, py + ph - 16 - 18
        check("the message of the app lies over the terminal's slot", x < at[0] < x + w and y < at[1] < y + hh, (at, slot()))
        click(*at)
        check("the message gets a click, not the terminal under it", trial()["clicks"] == clicks, trial())

        # ---- size
        small = slot()
        builds_again("the window gets another size", lambda: user32.SetWindowPos(h, None, 0, 0, 1500, 900, 0x2 | 0x4 | 0x10), lambda s: s["probes"]["trialSlot"][3] > small[3])
        x, y, w, hh = slot()
        click(x + w - 3, y + 3)
        check("the terminal fills its new slot", trial()["clicks"] == clicks + 1, (trial(), small, slot()))

        # ---- a terminal that is not on the page
        cmd("page board")
        s = wait(lambda s: s["page"] == "Board" and not s["trial"]["shown"])
        time.sleep(0.5)
        hidden, took, _ = count(2)
        check("on another page the terminal is not drawn", not s["trial"]["shown"] and hidden["terminal"] == 0, (s["trial"], hidden))
        cmd("page code")
        wait(lambda s: s["trial"]["shown"])
        # The store changes by itself 9.1 seconds after a message, to take it away.
        time.sleep(max(0, told + 9.6 - time.time()))
        settled()
        again, took, _ = count(2)
        check("back on its page it draws again, alone", again["terminal"] > 50 and again["workspace"] == 0, again)
        cmd("quit")
        kernel32.WaitForSingleObject(wt.HANDLE(pi.hProcess), 3000)
    finally:
        kernel32.TerminateProcess(wt.HANDLE(pi.hProcess), 0)
        mock_proc.kill()
        user32.CloseDesktop(desktop)
    # The regression runner publishes only failure labels and this summary.
    print(f"{sum(results)}/{len(results)} checks passed (stand-in {rate:.2f} fps, {load}, {cadence}, {clock})", flush=True)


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
