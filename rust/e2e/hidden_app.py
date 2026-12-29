"""What the off-screen scripts for agents and rooms share: the app on a hidden Windows desktop, the
mock server on a free port of 127.0.0.1, and the ways to drive and to read them.

Same rules as hidden_desktop.py: nothing appears on the screen, and the real mouse, keyboard,
microphone and speakers are never used. Everything goes through posted window messages or the
automation file. What the app prints goes into a file, so that a script can look for secrets in it.
"""
import ctypes, ctypes.wintypes as wt, json, msvcrt, os, shutil, socket, subprocess, sys, threading, time, urllib.request

user32, kernel32 = ctypes.WinDLL("user32", use_last_error=True), ctypes.WinDLL("kernel32", use_last_error=True)
user32.CreateDesktopW.restype = wt.HANDLE
user32.CreateDesktopW.argtypes = [wt.LPCWSTR, wt.LPCWSTR, ctypes.c_void_p, wt.DWORD, wt.DWORD, ctypes.c_void_p]
user32.SetThreadDesktop.argtypes = [wt.HANDLE]
user32.CloseDesktop.argtypes = [wt.HANDLE]
user32.PostMessageW.argtypes = [wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM]
user32.GetWindowLongW.argtypes = [wt.HWND, ctypes.c_int]
user32.IsWindowVisible.argtypes = [wt.HWND]
user32.GetWindowThreadProcessId.argtypes = [wt.HWND, ctypes.POINTER(wt.DWORD)]
ENUM = ctypes.WINFUNCTYPE(wt.BOOL, wt.HWND, wt.LPARAM)
user32.EnumDesktopWindows.argtypes = [wt.HANDLE, ENUM, wt.LPARAM]
kernel32.TerminateProcess.argtypes = [wt.HANDLE, wt.UINT]
kernel32.WaitForSingleObject.argtypes = [wt.HANDLE, wt.DWORD]
kernel32.CloseHandle.argtypes = [wt.HANDLE]


class STARTUPINFOW(ctypes.Structure):
    _fields_ = [("cb", wt.DWORD), ("lpReserved", wt.LPWSTR), ("lpDesktop", wt.LPWSTR), ("lpTitle", wt.LPWSTR),
                ("dwX", wt.DWORD), ("dwY", wt.DWORD), ("dwXSize", wt.DWORD), ("dwYSize", wt.DWORD),
                ("dwXCountChars", wt.DWORD), ("dwYCountChars", wt.DWORD), ("dwFillAttribute", wt.DWORD),
                ("dwFlags", wt.DWORD), ("wShowWindow", wt.WORD), ("cbReserved2", wt.WORD),
                ("lpReserved2", ctypes.c_void_p), ("hStdInput", wt.HANDLE), ("hStdOutput", wt.HANDLE), ("hStdError", wt.HANDLE)]


class PROCESS_INFORMATION(ctypes.Structure):
    _fields_ = [("hProcess", wt.HANDLE), ("hThread", wt.HANDLE), ("dwProcessId", wt.DWORD), ("dwThreadId", wt.DWORD)]


results = []


def check(name, ok, detail=""):
    results.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + (f"  [{detail}]" if not ok else ""), flush=True)


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def run(main):
    """SetThreadDesktop needs a thread that owns no windows. The exit code says if every check passed."""
    def body():
        try:
            main()
        except Exception as e:
            check("the script runs to its end", False, repr(e))
            raise
        finally:
            print(f"{sum(results)}/{len(results)} checks passed", flush=True)
    t = threading.Thread(target=body)
    t.start()
    t.join()
    sys.exit(0 if results and all(results) else 1)


class HiddenApp:
    """An app with a data folder of its own. `key` is the function key of the one shortcut it registers,
    which no other script uses. Both servers of the mock answer at `base`."""

    def __init__(self, name, app, mock, work, key, workbench=None, mock_env=None):
        shutil.rmtree(work, ignore_errors=True)
        self.app, self.work = app, work
        self.auto, self.data = os.path.join(work, "auto"), os.path.join(work, "data")
        self.log = os.path.join(work, "app.log")
        os.makedirs(self.auto)
        os.makedirs(os.path.join(self.data, "meetings"))
        names = ["HOTKEY", "SCREENSHOT_HOTKEY", "FULL_SCREENSHOT_HOTKEY", "SCREEN_ASSIST_HOTKEY", "IMPROVE_SOLUTION_HOTKEY", "CLEAR_CHAT_HOTKEY", "SETTINGS_HOTKEY"]
        names += ["OVERLAY_%s_HOTKEY" % n for n in ("TOGGLE", "LEFT", "RIGHT", "UP", "DOWN", "SCROLL_UP", "SCROLL_DOWN", "OPACITY_DOWN", "OPACITY_UP", "RESET")]
        self.write("settings.json", dict({n: "" for n in names}, shortcutVersion="2", STEALTH_HOTKEY=key))
        self.write("workbench-settings.json", dict({"focusHotkey": "", "repoFolders": []}, **(workbench or {})))
        self.desktop_name = f"commit-bird-hidden-{name}-{os.getpid()}"
        self.desktop = user32.CreateDesktopW(self.desktop_name, None, None, 0, 0x10000000, None)
        if not self.desktop or not user32.SetThreadDesktop(self.desktop):
            sys.exit(f"cannot create the hidden desktop: {ctypes.get_last_error()}")
        port = free_port()
        self.base = f"http://127.0.0.1:{port}"
        self.mock = subprocess.Popen([mock], env=dict(os.environ, HOST="127.0.0.1", PORT=str(port), MOCK_DELAY_MS="5", **(mock_env or {})), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.env = dict(os.environ, COMMIT_BIRD_AUTOMATION=self.auto, COMMIT_BIRD_DATA_DIR=self.data, AGENT_PROVIDER="openai", AGENT_API_KEY="mock", STT_PROVIDER="openai", STT_PROVIDER_API_KEY="mock",
                        COMMIT_BIRD_OPENAI_BASE_URL=self.base + "/v1", COMMIT_BIRD_GROQ_BASE_URL=self.base + "/openai/v1", RUST_LOG="debug")
        self.process = None

    # ---- files and servers
    def path(self, *parts):
        return os.path.join(self.data, *parts)

    def write(self, name, value):
        with open(self.path(name), "w", encoding="utf8") as f:
            json.dump(value, f)

    def read(self, name):
        try:
            with open(self.path(name), encoding="utf8") as f:
                return f.read()
        except OSError:
            return ""

    def ask(self, path):
        """What the mock says about what it was asked."""
        with urllib.request.urlopen(self.base + path, timeout=5) as answer:
            return json.load(answer)

    def everything(self, *skip):
        """Every file the app and its automation wrote, by name, as text."""
        found = {}
        for folder, _, files in os.walk(self.work):
            for name in files:
                path = os.path.join(folder, name)
                if os.path.relpath(path, self.work).replace(os.sep, "/") not in skip:
                    with open(path, "rb") as f:
                        found[os.path.relpath(path, self.work)] = f.read().decode("utf8", "replace")
        return found

    # ---- the process
    def start_process(self):
        """Launch without assuming the profile is compatible or the workspace can open."""
        for name in ("state.json", "commands.txt"):
            try:
                os.remove(os.path.join(self.auto, name))
            except OSError:
                pass
        block = ctypes.create_unicode_buffer("\0".join(f"{k}={v}" for k, v in sorted(self.env.items(), key=lambda kv: kv[0].upper())) + "\0\0")
        si, self.process = STARTUPINFOW(), PROCESS_INFORMATION()
        si.cb, si.lpDesktop, si.dwFlags = ctypes.sizeof(si), self.desktop_name, 0x100
        with open(self.log, "ab") as log:
            handle = msvcrt.get_osfhandle(log.fileno())
            os.set_handle_inheritable(handle, True)
            si.hStdOutput = si.hStdError = handle
            if not kernel32.CreateProcessW(self.app, None, None, None, True, 0x400 | 0x08000000, block, self.work, ctypes.byref(si), ctypes.byref(self.process)):
                sys.exit(f"cannot start the app: {ctypes.get_last_error()}")

    def start(self):
        self.start_process()
        s = self.wait(lambda s: s.get("overlayRect"), 20)
        check("the app runs on the hidden desktop", bool(s.get("overlayRect")) and self.workspace(), s or self.fate())
        return s

    def fate(self):
        """What became of an app that says nothing. It ends with 0 when it finds another one with its data folder."""
        code = wt.DWORD()
        kernel32.GetExitCodeProcess(self.process.hProcess, ctypes.byref(code))
        return f"it ended with code {code.value}" if self.ended(0) else "it runs and says nothing"

    def ended(self, timeout=8):
        return kernel32.WaitForSingleObject(self.process.hProcess, int(timeout * 1000)) == 0

    def kill(self):
        """The end without a goodbye, as after a power cut. Only the process this script started."""
        if self.process:
            kernel32.TerminateProcess(self.process.hProcess, 1)
            # Until it is gone it holds the lock of its data folder, and the next one would hand over to it and end.
            if not self.ended(60):
                check("a stopped app is gone within a minute", False)
            kernel32.CloseHandle(self.process.hThread)
            kernel32.CloseHandle(self.process.hProcess)
            self.process = None

    def close(self):
        self.kill()
        self.mock.kill()
        user32.CloseDesktop(self.desktop)

    # ---- reading
    def state(self):
        for _ in range(30):
            try:
                with open(os.path.join(self.auto, "state.json"), encoding="utf8") as f:
                    return json.load(f)
            except (OSError, ValueError):
                time.sleep(0.05)
        return {}

    def wait(self, pred, timeout=8):
        """The state as soon as it is as wanted, or the last one."""
        end = time.time() + timeout
        while True:
            s = self.state()
            try:
                if pred(s):
                    return s
            except (KeyError, IndexError, TypeError, AttributeError):
                pass
            if time.time() >= end:
                return s
            time.sleep(0.05)

    def notice(self, s=None):
        return ((s or self.state()).get("notice") or {}).get("text", "")

    def probes(self):
        return self.state().get("probes", {})

    # ---- driving
    def cmd(self, line):
        with open(os.path.join(self.auto, "commands.txt"), "a", encoding="utf8") as f:
            f.write(line + "\n")

    def workspace(self):
        found = []

        @ENUM
        def each(h, _):
            owner = wt.DWORD()
            user32.GetWindowThreadProcessId(h, ctypes.byref(owner))
            if owner.value == self.process.dwProcessId and user32.IsWindowVisible(h) and not user32.GetWindowLongW(h, -20) & 0x8:
                found.append(h)
            return True
        user32.EnumDesktopWindows(self.desktop, each, 0)
        return found[0] if found else None

    def post(self, msg, wparam, lparam, pause):
        user32.PostMessageW(self.workspace(), msg, wparam, lparam)
        time.sleep(pause)

    def side_button(self, forward=False):
        # WM_XBUTTONDOWN/UP go to the isolated app only.
        which = 2 if forward else 1
        point = (180 << 16) | 320
        self.post(0x020B, (which << 16) | (16 << which), point, 0.12)
        self.post(0x020C, which << 16, point, 0.3)

    def right_click(self, name):
        state = self.wait(lambda s: name in s["probes"])
        x, y, w, h = state["probes"][name]
        pt = (int(y + h / 2) << 16) | int(x + w / 2)
        self.post(0x0200, 0, pt, 0.15)
        self.post(0x0204, 2, pt, 0.1)
        self.post(0x0205, 0, pt, 0.3)

    def click_at(self, x, y):
        at = (int(y) & 0xFFFF) << 16 | (int(x) & 0xFFFF)
        self.post(0x0200, 0, at, 0.15)
        self.post(0x0201, 1, at, 0.1)
        self.post(0x0202, 0, at, 0.3)

    def click(self, name, timeout=6):
        """Waits for an element and clicks in its middle, once it stays where it is."""
        last, end = None, time.time() + timeout
        while time.time() < end:
            now = self.probes().get(name)
            if now and now == last:
                x, y, w, h = now
                self.click_at(x + w / 2, y + h / 2)
                return True
            last = now
            time.sleep(0.15)
        check(f"{name} can be clicked", False, sorted(self.probes()))
        return False

    def type(self, text):
        for c in text:
            self.post(0x0102, ord(c), 1, 0.01)
        time.sleep(0.3)

    def key(self, vk):
        self.post(0x0100, vk, 1, 0.05)
        self.post(0x0101, vk, 0xC0000001, 0.3)

    def page(self, name):
        self.cmd("page " + name)
        return self.wait(lambda s: s["page"].lower() == name.lower(), 5)

    def reveal(self, name):
        """Scrolls the page until the element is in its visible part."""
        self.cmd("scroll-main 0")
        s = self.wait(lambda s: name in s["probes"] and "page" in s["probes"], 6)
        if name not in s["probes"]:
            return check(f"{name} is on the page", False, sorted(s["probes"]))
        time.sleep(0.4)
        s = self.state()
        (_, y, _, h), (_, top, _, height) = s["probes"][name], s["probes"]["page"]
        if y + h > top + height:
            self.cmd(f"scroll-main {max(0, y + h / 2 - top - height / 2):.0f}")
            time.sleep(0.6)
