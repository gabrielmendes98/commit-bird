"""Is the meeting assistant as fast as before while two terminals print without end?

Runs the app on a hidden desktop with the mock server; sound is fed into the app, nothing is played
or recorded. The app measures itself (`crates/app/src/timing.rs`). Every value is measured with and
without the terminals, in turns, so that a change of the PC's load hits both. The limit is the value
without terminals plus 10 percent or 50 ms, the larger. Run it while nothing compiles.
usage: python hidden_desktop_speed.py <app.exe> <mock.exe> <workdir> [values per block, default 12]
"""
import ctypes, ctypes.wintypes as wt, json, os, shutil, socket, subprocess, sys, threading, time

app, mock, work = (os.path.abspath(p) for p in sys.argv[1:4])
ROUNDS = int(sys.argv[4]) if len(sys.argv) > 4 else 12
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


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


results = []


def check(name, ok, detail=""):
    results.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + (f"  [{detail}]" if not ok else ""), flush=True)


FLOOD = """import os, random, sys, time
os.system("")
words = "alpha beta gamma delta warning: error src/main.rs 1024 == => fn let".split()
random.seed(1)
lines = []
for _ in range(500):
    out, at = [], 0
    while at < 190:
        w = random.choice(words)
        out.append(f"\\x1b[{random.choice([0, 1, 31, 32, 33, 34, 35, 36, 90, 94, 42])}m{w}\\x1b[0m")
        at += len(w) + 1
    lines.append(" ".join(out))
n = 0
while True:
    sys.stdout.write("\\n".join(random.sample(lines, 100)) + "\\n")
    sys.stdout.flush()
    n += 100
    open(sys.argv[1], "w").write(str(n))
"""


def compiling():
    tasks = subprocess.run(["tasklist"], capture_output=True, text=True, errors="replace").stdout
    return tasks.count("rustc.exe") + tasks.count("link.exe")


def main():
    shutil.rmtree(work, ignore_errors=True)
    auto, data = os.path.join(work, "auto"), os.path.join(work, "data")
    os.makedirs(auto)
    os.makedirs(data)
    open(os.path.join(work, "flood.py"), "w").write(FLOOD)
    names = ["HOTKEY", "SCREENSHOT_HOTKEY", "FULL_SCREENSHOT_HOTKEY", "STEALTH_HOTKEY", "SCREEN_ASSIST_HOTKEY", "IMPROVE_SOLUTION_HOTKEY", "CLEAR_CHAT_HOTKEY", "SETTINGS_HOTKEY"]
    names += ["OVERLAY_%s_HOTKEY" % n for n in ("TOGGLE", "LEFT", "RIGHT", "UP", "DOWN", "SCROLL_UP", "SCROLL_DOWN", "OPACITY_DOWN", "OPACITY_UP", "RESET")]
    json.dump({**{n: "" for n in names}, "shortcutVersion": "2", "STEALTH_HOTKEY": "Ctrl+Alt+Shift+F14"}, open(os.path.join(data, "settings.json"), "w"))
    json.dump({"focusHotkey": ""}, open(os.path.join(data, "workbench-settings.json"), "w"))
    desktop = user32.CreateDesktopW(DESKTOP, None, None, 0, 0x10000000, None)
    if not desktop or not user32.SetThreadDesktop(desktop):
        sys.exit(f"cannot create the hidden desktop: {ctypes.get_last_error()}")
    port = free_port()
    mock_proc = subprocess.Popen([mock], env=dict(os.environ, HOST="127.0.0.1", PORT=str(port), MOCK_DELAY_MS="5"), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    env = dict(os.environ, COMMIT_BIRD_AUTOMATION=auto, COMMIT_BIRD_DATA_DIR=data, AGENT_PROVIDER="openai", AGENT_API_KEY="mock",
               STT_PROVIDER="openai", STT_PROVIDER_API_KEY="mock", COMMIT_BIRD_OPENAI_BASE_URL=f"http://127.0.0.1:{port}/v1", COMMIT_BIRD_GROQ_BASE_URL=f"http://127.0.0.1:{port}/openai/v1")
    block = ctypes.create_unicode_buffer("\0".join(f"{k}={v}" for k, v in sorted(env.items(), key=lambda kv: kv[0].upper())) + "\0\0")
    si = STARTUPINFOW()
    si.cb = ctypes.sizeof(si)
    si.lpDesktop = DESKTOP
    pi = PROCESS_INFORMATION()
    if not kernel32.CreateProcessW(app, None, None, None, False, 0x400 | 0x08000000, block, work, ctypes.byref(si), ctypes.byref(pi)):
        mock_proc.kill()
        sys.exit(f"cannot start the app: {ctypes.get_last_error()}")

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
        while True:
            s = state()
            try:
                if pred(s):
                    return s
            except Exception:
                pass
            if time.time() > end:
                return s
            time.sleep(0.05)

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

    def measured(kind, text=""):
        """One more value, or None when it did not come."""
        before = len(state()["times"]["ms"].get(kind, []))
        cmd(f"time {kind} {text}".strip())
        s = wait(lambda s: len(s["times"]["ms"].get(kind, [])) > before and not s["busy"], 12)
        values = s["times"]["ms"].get(kind, [])
        return values[-1] if len(values) > before else None

    resources = []
    def sample():
        times = [wt.FILETIME() for _ in range(4)]
        handle = wt.HANDLE(pi.hProcess)
        class Memory(ctypes.Structure):
            _fields_ = [("size", wt.DWORD), ("faults", wt.DWORD)] + [
                (name, ctypes.c_size_t) for name in ("peak", "rss", "pp", "p", "np", "n", "swap", "max_swap")]
        mem = Memory()
        mem.size = ctypes.sizeof(mem)
        if not kernel32.GetProcessTimes(handle, *(ctypes.byref(t) for t in times)):
            raise ctypes.WinError()
        if not ctypes.windll.psapi.GetProcessMemoryInfo(handle, ctypes.byref(mem), mem.size):
            raise ctypes.WinError()
        cpu = sum((t.dwHighDateTime << 32) | t.dwLowDateTime for t in times[2:]) / 1e7
        return time.monotonic(), cpu, mem.rss / (1024 * 1024)

    def record(label, start):
        end = sample()
        elapsed = end[0] - start[0]
        resources.append(dict(phase=label, seconds=round(elapsed, 2),
                              cpu_one_core_percent=round(100 * (end[1] - start[1]) / elapsed, 2),
                              working_set_mib=round(end[2], 1)))
        print("Resources", resources[-1], flush=True)

    counters = []

    def printed():
        """Lines of all terminals so far. A file that is being written is read again."""
        total = 0
        for path in counters:
            for _ in range(50):
                text = open(path).read() if os.path.exists(path) else ""
                if text:
                    total += int(text)
                    break
                time.sleep(0.01)
        return total

    def terminals(on):
        names = [f"lines{len(counters) + n}.txt" for n in (0, 1)] if on else []
        counters.extend(os.path.join(work, name) for name in names)
        spec = [{"shell": "cmd", "cwd": work, "letters": 9, "row": 11, "width": 1016, "height": 566, "run": [f'"{sys.executable}" flood.py {name}']} for name in names]
        path = os.path.join(work, f"grids-{time.time_ns()}.json")
        json.dump(spec, open(path, "w", encoding="utf8"))
        cmd("page code")
        cmd("trial grids " + path)
        if on:
            s = wait(lambda s: len(s["trial"]["grids"]) == 2 and all(any("alpha" in r for r in g["rows"]) for g in s["trial"]["grids"]), 20)
            check("two terminals print without end", len(s["trial"]["grids"]) == 2 and all(any("alpha" in r for r in g["rows"]) for g in s["trial"]["grids"]))
        else:
            wait(lambda s: s["trial"] and s["trial"].get("grids") == [])

    def block_of(kinds, into, busy):
        lines, start = printed(), time.perf_counter()
        for n in range(ROUNDS):
            if not state()["listening"]:
                cmd("newchat")
                wait(lambda s: not s["conversation"])
            for kind in kinds:
                into.setdefault(kind, []).append(measured(kind, f"question {n}" if kind == "answer" else ""))
        rate = (printed() - lines) / (time.perf_counter() - start)
        check(f"the terminals {'print' if busy else 'are gone'} during the measurement", rate > 1000 if busy else rate == 0, f"{rate:.0f} lines a second")
        if busy:
            print(f"  {rate:.0f} lines a second", flush=True)

    def compare(title, without, with_them):
        for kind, values in without.items():
            other = with_them[kind]
            missing = sum(v is None for v in values + other)
            check(f"{title}, {kind}: every value came", missing == 0, f"{missing} missing")
            a, b = sorted(v for v in values if v is not None), sorted(v for v in other if v is not None)
            if not a or not b:
                continue
            middle = lambda v: (v[(len(v) - 1) // 2] + v[len(v) // 2]) / 2
            limit = middle(a) + max(50, middle(a) / 10)
            print(f"  {title}, {kind}: without {middle(a):.1f} ms (most {a[-1]:.1f}), with {middle(b):.1f} ms (most {b[-1]:.1f}), limit {limit:.1f}, {len(a)} and {len(b)} values", flush=True)
            check(f"{title}, {kind}: within the limit", middle(b) <= limit, (middle(a), middle(b)))

    try:
        s = wait(lambda s: s.get("overlayRect") and "times" in s, 20)
        h = workspace()
        check("the app runs on the hidden desktop", h and "times" in s)
        print(f"programs that compile: {compiling()}", flush=True)
        user32.SetWindowPos(h, None, 0, 0, 1400, 1300, 0x2 | 0x4 | 0x10 | 0x400)
        tid, me = user32.GetWindowThreadProcessId(h, None), kernel32.GetCurrentThreadId()
        user32.AttachThreadInput(me, tid, True)
        user32.SetActiveWindow(h)
        user32.AttachThreadInput(me, tid, False)
        if not state()["overlayShown"]:
            cmd("toggle-overlay")
        check("the overlay is shown", wait(lambda s: s["overlayShown"])["overlayShown"])

        start = sample()
        time.sleep(3)
        record("idle", start)
        # The terminals are on the screen, and the person asks in the overlay.
        seen = {False: {}, True: {}}
        measured("overlay"), measured("answer", "warm up")
        for on in (False, True, False, True):
            terminals(on)
            block_of(["overlay", "answer"], seen[on], on)
        compare("terminals in sight", seen[False], seen[True])

        # A meeting listens. Meeting focus hides the terminals, and their programs go on.
        heard = {False: {}, True: {}}
        for on in (False, True, False, True):
            terminals(on)
            cmd("capture")
            s = wait(lambda s: s["listening"] and s["focusActive"])
            check(f"a meeting listens {'beside the terminals' if on else 'alone'}", s["listening"] and s["focusActive"], (s["listening"], s["status"], s["overlayText"]))
            start = sample()
            block_of(["overlay", "segment", "answer"], heard[on], on)
            record("meeting with terminals" if on else "meeting", start)
            check("... and nothing went wrong in it", state()["listening"] and state()["status"] != "Error", state()["overlayText"])
            cmd("end")
            wait(lambda s: not s["listening"] and not s["session"] and not s["busy"], 15)
        compare("meeting", heard[False], heard[True])
        print(f"programs that compile: {compiling()}", flush=True)
        json.dump({"resources": resources, "in sight": [seen[False], seen[True]], "meeting": [heard[False], heard[True]]}, open(os.path.join(work, "values.json"), "w"), indent=1)
        cmd("trial grids " + os.path.join(work, "nothing.json"))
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
