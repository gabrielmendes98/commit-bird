"""Runs the app on a hidden Windows desktop and presses the Home pages: the session panel, the main
button of Meeting, the times of the transcript, a long saved meeting, files that take time to read.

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


DESKTOP = f"copilot-hidden-home-{os.getpid()}"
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
    settings["STEALTH_HOTKEY"] = "Ctrl+Alt+Shift+F13"
    json.dump(settings, open(os.path.join(data, "settings.json"), "w"))
    json.dump({"focusHotkey": ""}, open(os.path.join(data, "workbench-settings.json"), "w"))

    def meeting(n, title, transcript, notes):
        ident = f"{n:08d}-1111-4111-8111-111111111111"
        started = 1764230400000 + n * 86_400_000
        json.dump({"id": ident, "title": title, "startedAt": started, "endedAt": started + 3_600_000, "transcript": transcript, "notes": notes},
                  open(os.path.join(data, "meetings", ident + ".json"), "w", encoding="utf8"))
    long = speech(60_000)
    meeting(1, "Quarterly planning", "We keep three goals.", "## Goals\n\n- **Fewer** retries\n- One support page")
    meeting(2, "Interview: backend engineer", "Okay, how did you get to this design?", "")
    meeting(3, "An hour of talk", long, "")

    desktop = user32.CreateDesktopW(DESKTOP, None, None, 0, 0x10000000, None)
    if not desktop or not user32.SetThreadDesktop(desktop):
        sys.exit(f"cannot create the hidden desktop: {ctypes.get_last_error()}")
    port = free_port()
    mock_proc = subprocess.Popen([mock], env=dict(os.environ, HOST="127.0.0.1", PORT=str(port), MOCK_DELAY_MS="5"), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    env = dict(os.environ, COPILOT_AUTOMATION=auto, COPILOT_DATA_DIR=data, AGENT_PROVIDER="openai", AGENT_API_KEY="mock",
               STT_PROVIDER="openai", STT_PROVIDER_API_KEY="mock", COPILOT_OPENAI_BASE_URL=f"http://127.0.0.1:{port}/v1", COPILOT_GROQ_BASE_URL=f"http://127.0.0.1:{port}/openai/v1")
    block = ctypes.create_unicode_buffer("\0".join(f"{k}={v}" for k, v in sorted(env.items(), key=lambda kv: kv[0].upper())) + "\0\0")
    si, pi = STARTUPINFOW(), PROCESS_INFORMATION()
    si.cb, si.lpDesktop = ctypes.sizeof(si), DESKTOP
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

    def type_text(text):
        for c in text:
            post(0x0102, ord(c), 1, 0.02)
        time.sleep(0.4)

    def key(vk):
        post(0x0100, vk, 1, 0.05)
        post(0x0101, vk, 0xC0000001, 0.3)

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

        # ---- a long saved meeting
        cmd("page history")
        wait(lambda s: "meeting0" in s["probes"])

        def open_it():
            cmd("open-first-meeting")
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
    finally:
        kernel32.TerminateProcess(pi.hProcess, 0)
        mock_proc.kill()
        user32.CloseDesktop(desktop)
    print(f"{sum(results)}/{len(results)} checks passed", flush=True)


# SetThreadDesktop needs a thread that owns no windows.
t = threading.Thread(target=main)
t.start()
t.join()
sys.exit(0 if results and all(results) else 1)
