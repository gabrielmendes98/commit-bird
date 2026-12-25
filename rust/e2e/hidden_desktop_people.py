"""Runs the app on a hidden Windows desktop against one stateful fake GitHub and checks the People
section of Settings (step 4): members, roles, teams and pending invitations, and the invitations a
person sends or cancels.

Checks: nothing is read at start or by opening Settings; an owner and a plain member of the same
organization; the confirm panel names everything and nothing is sent before the tick and the confirm;
exactly one write with the exact method, path and body, then the list is read again; who is refused
(member, invited, unknown, not a person, wrong address); seats; a missing admin:org scope (its
command is shown and never run); cancelling an invitation; a repository of an owner's workspace and
the check right before its write; a write without an answer is said and not repeated; Meeting focus
before, during and after a call; the complete list of writes; and that no token is in any file.

The real `gh` is never started: the app is given the fake (commit-bird-fake-gh) through COMMIT_BIRD_GH, and
with COMMIT_BIRD_DATA_DIR set nothing else can be used. Nothing appears on the screen, the real mouse and
keyboard are never touched (posted window messages and the automation file only), and the only
network address is the mock server on its own free port. The Copy button of the scope command is not
pressed, because the clipboard belongs to the person at this PC.
usage: python hidden_desktop_people.py <app.exe> <mock.exe> <workdir>
(commit-bird-fake-gh.exe must be next to mock.exe)
"""
import ctypes, ctypes.wintypes as wt, json, os, shutil, socket, subprocess, sys, threading, time, urllib.request

app, mock, work = (os.path.abspath(p) for p in sys.argv[1:4])
sys.stdout.reconfigure(encoding="utf8", errors="replace")
user32, kernel32 = ctypes.WinDLL("user32", use_last_error=True), ctypes.WinDLL("kernel32", use_last_error=True)
user32.CreateDesktopW.restype = wt.HANDLE
user32.CreateDesktopW.argtypes = [wt.LPCWSTR, wt.LPCWSTR, ctypes.c_void_p, wt.DWORD, wt.DWORD, ctypes.c_void_p]
user32.SetThreadDesktop.argtypes = [wt.HANDLE]
user32.CloseDesktop.argtypes = [wt.HANDLE]
user32.PostMessageW.argtypes = [wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM]
user32.GetWindowLongW.argtypes = [wt.HWND, ctypes.c_int]
user32.GetClassNameW.argtypes = [wt.HWND, wt.LPWSTR, ctypes.c_int]
user32.GetKeyboardLayout.restype = wt.HKL
user32.VkKeyScanExW.argtypes = [wt.WCHAR, wt.HKL]
user32.RegisterHotKey.argtypes = [wt.HWND, ctypes.c_int, wt.UINT, wt.UINT]
user32.UnregisterHotKey.argtypes = [wt.HWND, ctypes.c_int]
user32.IsWindowVisible.argtypes = [wt.HWND]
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
DESKTOP = f"commit-bird-hidden-people-{os.getpid()}"
ALICE_TOKEN, BOB_TOKEN = "ghp_alice_fake_token_0001", "ghp_bob_fake_token_0002"
ACCEPT = "Accept: application/vnd.github+json"
SCOPE_COMMAND = "gh auth refresh -h github.com -s admin:org"
PERSONAL_TEXT = "People are per GitHub workspace. Personal stays on this PC."
TICK = "I checked who is invited, and where"
NEW_MAIL = "new.person@example.com"
WAITS = "Meeting focus is on. GitHub waits until it ends."
ACME_READS = ["user/memberships/orgs/acme", "orgs/acme/members?role=admin&per_page=100", "orgs/acme/members?role=member&per_page=100", "orgs/acme/invitations?per_page=100", "orgs/acme/teams?per_page=100"]
LIB_READS = ["repos/octo/lib", "repos/octo/lib/collaborators?per_page=100", "repos/octo/lib/invitations?per_page=100"]
IDS = {"alice": 101, "bob": 102, "carol": 103, "dave": 104, "erin": 105, "frank": 106, "grace": 107, "heidi": 108, "ivan": 109, "judy": 110, "kim": 111, "lena": 112, "mona": 113, "octo": 120}
CTRL, SHIFT, ALT = 0x11, 0x10, 0x12
CTRL_ALT_SHIFT = 0x1 | 0x2 | 0x4
# The id `global_hotkey` registers for Ctrl+Alt+Shift+F13: modifiers << 16 | key (keyboard-types `Code::F13`).
TOGGLE_ID = (0x1 | 0x8 | 0x200) << 16 | 172
# The same for Ctrl+Shift+F13.
FOCUS_ID = (0x8 | 0x200) << 16 | 172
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
    auto, data, gh_dir = (os.path.join(work, n) for n in ("auto", "data", "gh"))
    for folder in (auto, data, gh_dir):
        os.makedirs(folder)
    fake = os.path.join(os.path.dirname(mock), "commit-bird-fake-gh.exe")
    shutil.copy(fake, os.path.join(gh_dir, "gh.exe"))
    scenario = subprocess.run([fake, "--dump-scenario", "workbench"], capture_output=True, text=True, check=True).stdout
    open(os.path.join(gh_dir, "fake-gh-scenario.json"), "w", encoding="utf8").write(scenario)
    state_file, log_file = os.path.join(work, "ghstate.json"), os.path.join(work, "ghlog.jsonl")

    # ---- the fake GitHub
    def read_state():
        return json.load(open(state_file, encoding="utf8"))

    def write_state(new):
        tmp = state_file + ".tmp"
        with open(tmp, "w", encoding="utf8") as f:
            json.dump(new, f)
        for _ in range(40):
            try:
                return os.replace(tmp, state_file)
            except PermissionError:
                time.sleep(0.05)
        os.replace(tmp, state_file)

    def change(edit):
        """Somebody else changes something on GitHub: only while no call of the app runs."""
        new = read_state()
        edit(new)
        write_state(new)

    def fault(method, path, kind, phase="before"):
        change(lambda st: st["faults"].append({"method": method, "path": path, "phase": phase, "kind": kind, "times": 1}))

    def answering_slowly(path):
        """Waits until the planted slow answer for this path is on its way: the fake has used the fault,
        saved its state and let go of its lock. Only then is the call in its four seconds, and stopping
        it leaves no lock behind that would hold up the next call."""
        end = time.time() + 15
        while time.time() < end:
            try:
                if not any(f["path"] == path and f["times"] for f in read_state()["faults"]) and not os.path.exists(state_file + ".lock"):
                    return True
            except (OSError, ValueError):
                pass
            time.sleep(0.02)
        return False

    def seed():
        repo = lambda private, permissions: {"private": private, "permissions": permissions, "labels": [], "issues": [], "next_number": 1, "seq": 0, "branches": ["main"], "invitations": []}
        users = {login: {"id": number} for login, number in IDS.items()}
        users["globex"] = {"id": 900, "type": "Organization"}
        crowd = {f"m{n:03d}": "member" for n in range(320)}
        users["m319"] = {"id": 1319}
        write_state({
            "clock": 0, "faults": [], "hooks": [], "next_invitation": 501, "users": users,
            "orgs": {
                "acme": {"members": {"alice": "admin", "carol": "admin", "bob": "member"}, "teams": [{"id": 7, "name": "Platform", "slug": "platform"}, {"id": 8, "name": "Design", "slug": "design"}],
                         "plan": {"name": "team", "seats": 10, "filled_seats": 7},
                         "invitations": [{"id": 499, "login": None, "email": "eve@example.com", "role": "direct_member", "inviter": "alice", "created_at": "2025-12-30T00:00:00Z", "team_ids": []},
                                         {"id": 500, "login": "erin", "email": None, "role": "direct_member", "inviter": "carol", "created_at": "2025-12-31T00:00:00Z", "team_ids": []}]},
                "bigco": {"members": {"alice": "admin", **crowd}, "teams": [], "plan": {"name": "free", "seats": 0, "filled_seats": 321}, "invitations": []},
                "globex": {"members": {"alice": "admin", "grace": "member"}, "teams": [], "plan": None, "invitations": []}},
            "repos": {
                "octo/lib": repo(True, {"alice": "admin", "bob": "write", "carol": "triage"}),
                "octo/open": repo(False, {"alice": "admin"}),
                "octo/tools": repo(True, {"alice": "write", "bob": "admin"}),
                "octo/docs": repo(True, {"alice": "read", "bob": "admin"}),
                "globex/site": repo(True, {"alice": "admin"})}})

    def acme():
        return read_state()["orgs"]["acme"]

    def lib():
        return read_state()["repos"]["octo/lib"]

    def invited(place):
        """Who has an invitation there, on GitHub."""
        return [i.get("login") or i.get("email") for i in place["invitations"]]

    def gh_log():
        try:
            return [json.loads(line) for line in open(log_file, encoding="utf8") if line.strip()]
        except OSError:
            return []

    def writes(since=0):
        return [c for c in gh_log()[since:] if c["args"][0] == "api" and c["method"] != "GET"]

    def reads(since=0):
        return [c["path"] for c in gh_log()[since:] if c["args"][0] == "api" and c["method"] == "GET"]

    expected = []

    def wrote(name, since, *wanted):
        """Exactly these writes since then, whole: arguments, body, account. They are added to the list that the last check compares with everything that was ever written."""
        seen = [(c["args"], json.loads(c["body"]) if c["body"] else None, c["account"], c["refused"]) for c in writes(since)]
        want = []
        for method, path, body in wanted:
            args = ["api", "--method", method, "-i", "-H", ACCEPT] + (["--input", "-"] if body is not None else []) + [path]
            want.append((args, body, "alice", False))
        expected.extend((args, body) for args, body, _, _ in want)
        check(name, seen == want, seen)

    seed()
    names = ["HOTKEY", "SCREENSHOT_HOTKEY", "FULL_SCREENSHOT_HOTKEY", "STEALTH_HOTKEY", "SCREEN_ASSIST_HOTKEY", "IMPROVE_SOLUTION_HOTKEY", "CLEAR_CHAT_HOTKEY", "SETTINGS_HOTKEY"]
    names += ["OVERLAY_%s_HOTKEY" % n for n in ("TOGGLE", "LEFT", "RIGHT", "UP", "DOWN", "SCROLL_UP", "SCROLL_DOWN", "OPACITY_DOWN", "OPACITY_UP", "RESET")]
    settings = {n: "" for n in names}
    settings["shortcutVersion"] = "2"
    # Another key than the other scripts: a shortcut belongs to one program at a time.
    settings["STEALTH_HOTKEY"] = "Ctrl+Alt+Shift+F17"
    settings["OVERLAY_TOGGLE_HOTKEY"] = "Ctrl+Alt+Shift+F13"
    json.dump(settings, open(os.path.join(data, "settings.json"), "w"))
    json.dump({"focusHotkey": "", "repoFolders": []}, open(os.path.join(data, "workbench-settings.json"), "w"))

    desktop = user32.CreateDesktopW(DESKTOP, None, None, 0, 0x10000000, None)
    if not desktop or not user32.SetThreadDesktop(desktop):
        sys.exit(f"cannot create the hidden desktop: {ctypes.get_last_error()}")
    port = free_port()
    mock_proc = subprocess.Popen([mock], env=dict(os.environ, HOST="127.0.0.1", PORT=str(port), MOCK_DELAY_MS="50"), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    pi = PROCESS_INFORMATION()

    def start():
        env = dict(os.environ, COMMIT_BIRD_AUTOMATION=auto, COMMIT_BIRD_DATA_DIR=data, AGENT_PROVIDER="openai", AGENT_API_KEY="mock", STT_PROVIDER="openai", STT_PROVIDER_API_KEY="mock",
                   COMMIT_BIRD_OPENAI_BASE_URL=f"http://127.0.0.1:{port}/v1", COMMIT_BIRD_GROQ_BASE_URL=f"http://127.0.0.1:{port}/openai/v1",
                   COMMIT_BIRD_GH=os.path.join(gh_dir, "gh.exe"), FAKE_GH_STATE=state_file, FAKE_GH_LOG=log_file)
        block = ctypes.create_unicode_buffer("\0".join(f"{k}={v}" for k, v in sorted(env.items(), key=lambda kv: kv[0].upper())) + "\0\0")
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
        check("the app runs on the hidden desktop", bool(s.get("overlayRect")) and window(), s)

    def stop():
        cmd("quit")
        if kernel32.WaitForSingleObject(wt.HANDLE(pi.hProcess), 8000) != 0:
            kernel32.TerminateProcess(wt.HANDLE(pi.hProcess), 0)

    def cmd(line):
        with open(os.path.join(auto, "commands.txt"), "a", encoding="utf8") as f:
            f.write(line + chr(10))

    def state():
        for _ in range(60):
            try:
                return json.load(open(os.path.join(auto, "state.json"), encoding="utf8"))
            except Exception:
                time.sleep(0.03)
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

    def settle():
        """Returns when a state written after everything asked so far is there. The app reads the
        commands and then writes the state, every 100 ms, so the second write from now is enough."""
        path, last, at, seen, end = os.path.join(auto, "state.json"), None, 0.0, 0, time.time() + 5
        while seen < 3 and time.time() < end:
            try:
                stamp = os.stat(path).st_mtime_ns
            except OSError:
                stamp = last
            now = time.time()
            if stamp != last:
                # One write can touch the time more than once: those belong together.
                seen += now - at > 0.06
                last, at = stamp, now
            time.sleep(0.01)

    def idle(s):
        return not s["github"]["work"]

    assistant = ("status", "overlayText", "overlayVisible", "overlayShown", "opacity", "latestReply", "busy", "listening", "session", "chatActive")
    untouched = []

    def do(line, pred=None, timeout=12):
        """Commands (one per line), then the state when no GitHub call runs any more and `pred` holds. The assistant must look the same before and after."""
        before = {k: state()[k] for k in assistant}
        cmd(line)
        settle()
        s = wait(lambda s: idle(s) and (pred(s) if pred else True), timeout)
        after = {k: s[k] for k in assistant}
        if before != after:
            untouched.append((line, before, after))
        return s

    def ok_if(name, pred, s, detail=None):
        try:
            good = bool(pred(s))
        except Exception as e:
            good, detail = False, repr(e)
        check(name, good, detail if detail is not None else (notice(s), s.get("people")))

    def people(s):
        return s["people"]

    def notice(s):
        return (s.get("notice") or {}).get("text", "")

    def note(s):
        return (people(s)["note"] or {}).get("text", "")

    def who(s):
        return [p["who"] for p in people(s)["pending"]]

    def members(s):
        return [(m["login"], m["role"]) for m in people(s)["members"]]

    def quiet(seconds, since):
        """Nothing calls gh by itself for a while."""
        time.sleep(seconds)
        return len(gh_log()) == since

    # ---- the window, by posted messages only
    def window():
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

    def probes():
        return state().get("probes", {})

    def reveal(name):
        """Scrolls the page until the element is in the window and returns its middle."""
        cmd("scroll-main 0")
        settle()
        if name not in probes():
            return None
        _, y, _, h = probes()[name]
        # The visible part of the page: below its header and above what stays at its foot.
        _, top, _, height = probes()["page"]
        cmd(f"scroll-main {max(0, y + h / 2 - top - height / 2):.0f}")
        settle()
        x, y, w, h = probes()[name]
        return (x + w / 2, y + h / 2) if top < y + h / 2 < top + height else None

    def click(name):
        at = reveal(name)
        if at is None:
            check(f"{name} can be clicked", False, probes().get(name))
            return
        h, point = window(), (int(at[1]) & 0xFFFF) << 16 | (int(at[0]) & 0xFFFF)
        for message, keys, pause in ((0x0200, 0, 0.15), (0x0201, 1, 0.1), (0x0202, 0, 0.1)):
            user32.PostMessageW(h, message, keys, point)
            time.sleep(pause)
        settle()

    def click_fixed(name):
        """A click on something that does not scroll with the page: the bar at its foot, the way out."""
        x, y, w, h = probes().get(name) or (0, 0, 0, 0)
        check(f"{name} is in the window", w and h, sorted(probes()))
        point = (int(y + h / 2) & 0xFFFF) << 16 | (int(x + w / 2) & 0xFFFF)
        for message, keys, pause in ((0x0200, 0, 0.15), (0x0201, 1, 0.1), (0x0202, 0, 0.1)):
            user32.PostMessageW(window(), message, keys, point)
            time.sleep(pause)
        settle()

    def press(name, pred=None, timeout=12):
        click(name)
        return wait(lambda s: idle(s) and (pred(s) if pred else True), timeout)

    def key(vk, times=1):
        """A key posted to the window, like a press on the keyboard."""
        for _ in range(times):
            user32.PostMessageW(window(), 0x0100, vk, 1)
            time.sleep(0.04)
            user32.PostMessageW(window(), 0x0101, vk, 0xC0000001)
            time.sleep(0.04)
        settle()

    def chord(vk, *held):
        """A key while others are held, as the keyboard driver would say it: posted, and the held ones only in the state of the window's thread."""
        me, tid = kernel32.GetCurrentThreadId(), user32.GetWindowThreadProcessId(window(), None)
        user32.AttachThreadInput(me, tid, True)
        keys = (ctypes.c_ubyte * 256)()
        for k in held:
            keys[k] = keys[{CTRL: 0xA2, SHIFT: 0xA0, ALT: 0xA4}[k]] = 0x80
        user32.SetKeyboardState(keys)
        down, up, context = (0x104, 0x105, 0x20000000) if ALT in held and CTRL not in held else (0x100, 0x101, 0)
        scan = user32.MapVirtualKeyW(vk, 0) << 16
        user32.PostMessageW(window(), down, vk, 1 | scan | context)
        time.sleep(0.08)
        user32.PostMessageW(window(), up, vk, 0xC0000001 | scan)
        time.sleep(0.08)
        user32.SetKeyboardState((ctypes.c_ubyte * 256)())
        user32.AttachThreadInput(me, tid, False)
        settle()

    def hotkey_window():
        """The window of the app that Windows tells about system-wide shortcuts."""
        found = []

        @ENUM
        def cb(h, _):
            p, name = wt.DWORD(), ctypes.create_unicode_buffer(64)
            user32.GetWindowThreadProcessId(h, ctypes.byref(p))
            user32.GetClassNameW(h, name, 64)
            if p.value == pi.dwProcessId and name.value == "global_hotkey_app":
                found.append(h)
            return True
        user32.EnumDesktopWindows(desktop, cb, 0)
        return found[0] if found else None

    def type_text(text):
        for c in text:
            user32.PostMessageW(window(), 0x0102, ord(c), 1)
            time.sleep(0.02)
        settle()

    def workbench_file():
        return json.load(open(os.path.join(data, "workbench-settings.json"), encoding="utf8"))

    def workspace_id(name, account):
        return next(w["id"] for w in state()["workspaces"] if w["name"] == name and w["account"] == account)

    def refused(name, line, words, calls=None):
        """The invitation is refused in these words: no panel, no write. `calls`: how many reads it took, when that matters."""
        n = len(gh_log())
        s = do(line)
        fits = all(word in note(s) for word in words) and people(s)["note"]["error"] and people(s)["confirm"] is None and not writes(n)
        check(name, fits and (calls is None or len(gh_log()) - n == calls), (people(s)["note"], people(s)["confirm"], writes(n), len(gh_log()) - n))
        return s

    def panel(login, extra=""):
        """Opens the confirm panel for somebody who may be invited. Nothing is written by that."""
        n = len(gh_log())
        s = do(f"invite {login}{extra}", lambda s: people(s)["confirm"])
        if not people(s)["confirm"] or people(s)["confirm"]["rows"]["Invited"] != login or writes(n):
            check(f"the confirm panel for {login} opens without a write", False, (people(s)["note"], people(s)["confirm"], writes(n)))
        return s

    try:
        # ================= nothing is read before somebody asks
        start()
        check("nothing calls gh at start", quiet(1.5, 0), gh_log())
        s = do("page settings", lambda s: s["page"] == "Settings")
        ok_if("Personal says that people are per workspace", lambda s: people(s)["personalLine"] == PERSONAL_TEXT and people(s)["place"] is None and not people(s)["loaded"], s)
        click("settings:github")
        check("the section of GitHub is there, with its button", "ghConnect" in probes(), sorted(probes()))
        click("settings:members")
        check("... and has no Load people button", "loadPeople" not in probes() and "settings:members" in probes() and "ghConnect" not in probes(), sorted(probes()))
        s = do("load-people")
        ok_if("asked anyway, it says the same and reads nothing", lambda s: notice(s) == PERSONAL_TEXT and gh_log() == [], s, (notice(s), gh_log()))

        # ================= an owner of the organization
        s = do("add-workspace org acme alice", lambda s: people(s)["place"] == "acme")
        ok_if("in a workspace the section waits for Load people", lambda s: people(s)["account"] == "alice" and people(s)["personalLine"] is None and not people(s)["loaded"] and people(s)["members"] is None, s)
        do("page board", lambda s: s["page"] == "Board")
        do("page settings", lambda s: s["page"] == "Settings")
        check("opening Settings in a GitHub workspace reads nothing", quiet(1.5, 0), gh_log())
        check("nothing is unsaved yet, so there is no bar", "saveSettings" not in probes(), sorted(probes()))
        s = press("loadPeople", lambda s: people(s)["loaded"])
        ok_if("a click on Load people shows owners and members with their role", lambda s: members(s) == [("alice", "Owner"), ("carol", "Owner"), ("bob", "Member")] and people(s)["more"] is None, s)
        ok_if("... the pending invitations with role, who invited and when", lambda s: [(p["id"], p["who"], p["line"]) for p in people(s)["pending"]] == [
            (499, "eve@example.com", "Member · invited by alice · 2025-12-30T00:00:00Z"), (500, "erin", "Member · invited by carol · 2025-12-31T00:00:00Z")], s)
        ok_if("... the teams, and an owner may invite", lambda s: people(s)["teams"] == ["Platform", "Design"] and people(s)["mayInvite"] and people(s)["only"] is None, s)
        check("it read exactly that, as alice, and wrote nothing", reads() == ACME_READS and {c["account"] for c in gh_log() if c["args"][0] == "api"} == {"alice"} and not writes(), gh_log())
        check("the owner has the Invite form", reveal("inviteOpen") is not None, sorted(probes()))

        # ---- by login, with the posted mouse
        n = len(gh_log())
        do("type-invite dave")
        s = press("inviteOpen", lambda s: people(s)["confirm"])
        ok_if("Invite opens a panel that names organization, person, role, team and account", lambda s: people(s)["confirm"]["rows"] == {"Organization": "acme", "Invited": "dave", "Role": "Member", "Team": "no team", "Sent by": "alice"}, s)
        ok_if("... and the seats", lambda s: people(s)["confirm"]["notes"] == ["This uses one paid seat: 7 of 10 used on the Team plan."], s)
        ok_if("... with a tick that is off", lambda s: people(s)["confirm"]["tick"] == TICK and not people(s)["confirm"]["understood"], s)
        check("until here it only read: the people again, the login, the plan", reads(n) == ACME_READS + ["users/dave", "orgs/acme"] and not writes(n), reads(n))
        n = len(gh_log())
        s = press("inviteConfirm")
        ok_if("Send without the tick does nothing", lambda s: people(s)["confirm"] and len(gh_log()) == n, s)
        s = do("invite-confirm")
        ok_if("... also when asked past the button: it says to tick first", lambda s: people(s)["confirm"] and TICK in notice(s) and len(gh_log()) == n, s)
        s = press("inviteTick", lambda s: people(s)["confirm"]["understood"])
        ok_if("the tick alone sends nothing", lambda s: people(s)["confirm"]["understood"] and len(gh_log()) == n, s)
        s = press("inviteConfirm", lambda s: "dave" in who(s))
        wrote("the confirm sends one invitation with the id of dave, the fixed role and no team", n, ("POST", "orgs/acme/invitations", {"invitee_id": 104, "role": "direct_member", "team_ids": []}))
        ok_if("the panel is closed and the result is said", lambda s: people(s)["confirm"] is None and note(s) == "GitHub sent the invitation to dave for acme." and not people(s)["note"]["error"], s)
        ok_if("the account, person and seats were checked again and the list shows the result",
              lambda s: reads(n) == ACME_READS + ["users/dave", "orgs/acme"] + ACME_READS
              and gh_log()[-1]["method"] == "GET" and who(s) == ["eve@example.com", "erin", "dave"]
              and not people(s)["stale"], s, reads(n))
        n = len(gh_log())
        s = press("inviteOpen")
        ok_if("the form is empty again: Invite does nothing", lambda s: people(s)["confirm"] is None and len(gh_log()) == n, s)

        # ---- with a team, and the confirm pressed twice
        s = panel("frank", ";team=Platform")
        ok_if("the panel names the team", lambda s: people(s)["confirm"]["rows"]["Team"] == "Platform" and people(s)["confirm"]["rows"]["Invited"] == "frank", s)
        n = len(gh_log())
        s = do("invite-understood on" + chr(10) + "invite-confirm" + chr(10) + "invite-confirm", lambda s: "frank" in who(s))
        wrote("confirmed twice it is sent once, with the id of the team", n, ("POST", "orgs/acme/invitations", {"invitee_id": 106, "role": "direct_member", "team_ids": [7]}))

        # ---- by e-mail
        n = len(gh_log())
        s = panel(NEW_MAIL, ";team=Design")
        ok_if("the panel for an address names it, the team, and that it cannot be compared with the members", lambda s: people(s)["confirm"]["rows"] == {"Organization": "acme", "Invited": NEW_MAIL, "Role": "Member", "Team": "Design", "Sent by": "alice"}
              and len(people(s)["confirm"]["notes"]) == 2 and "cannot be compared with the members" in people(s)["confirm"]["notes"][1], s)
        check("an address is not looked up as a login", reads(n) == ACME_READS + ["orgs/acme"], reads(n))
        n = len(gh_log())
        s = do("invite-understood on" + chr(10) + "invite-confirm", lambda s: NEW_MAIL in who(s))
        wrote("an address is sent as an address", n, ("POST", "orgs/acme/invitations", {"email": NEW_MAIL, "role": "direct_member", "team_ids": [8]}))
        check("on GitHub there are three new invitations and no new member", invited(acme()) == ["eve@example.com", "erin", "dave", "frank", NEW_MAIL] and acme()["members"] == {"alice": "admin", "carol": "admin", "bob": "member"}, acme())

        # ---- Back, and another workspace, send nothing
        panel("heidi")
        n = len(gh_log())
        s = do("invite-understood on" + chr(10) + "invite-cancel" + chr(10) + "invite-confirm")
        ok_if("Back closes the panel and nothing can be sent from it", lambda s: people(s)["confirm"] is None and len(gh_log()) == n, s)

        # ================= who is refused, without a write
        refused("a member is refused by name and role", "invite bob", ["bob is already in acme (Member)."])
        refused("... in any spelling, an owner too", "invite CAROL", ["carol is already in acme (Owner)."])
        refused("somebody with an invitation is refused, with its details", "invite erin", ["erin already has an invitation to acme (Member · invited by carol"])
        refused("... also an address, in any spelling", "invite EVE@Example.com", ["eve@example.com already has an invitation to acme"])
        refused("an unknown login is refused", "invite nobody", ["There is no GitHub account named nobody."])
        refused("an organization is refused", "invite globex", ["globex is not a person's account."])
        refused("a team that is not in the list is refused", "invite heidi;team=Ghosts", ["That team was not found."])
        for text in ("eve@", "eve@x", "a@b.co,c@d.co"):
            refused(f"the address {text} is refused before anything is read", "invite " + text, ["That is not an e-mail address."], 0)
        for text in ("../x", "a b", "--input"):
            refused(f"the login {text} is refused before anything is read", "invite " + text, ["That is not a GitHub login."], 0)
        refused("an empty field is refused before anything is read", "invite", ["Write a GitHub login or an e-mail address."], 0)

        # ================= seats
        def plan(value):
            change(lambda st: st["orgs"]["acme"].update(plan=value))
        seats = lambda s: people(s)["confirm"]["notes"][0]
        plan({"name": "team", "seats": 10, "filled_seats": 10})
        ok_if("all seats used: the panel warns before the person decides", lambda s: seats(s) == "All paid seats are in use: 10 of 10 used on the Team plan. GitHub may refuse this invitation or need one more paid seat.", panel("heidi"))
        plan(None)
        ok_if("seats unknown: it says so and guesses nothing", lambda s: seats(s) == "The plan could not be read. An invitation can use a paid seat.", panel("heidi"))
        plan({"name": "free", "seats": 0, "filled_seats": 3})
        ok_if("the Free plan has no paid seats", lambda s: seats(s) == "The Free plan has no paid seats.", panel("heidi"))
        plan({"name": "team", "seats": 10, "filled_seats": 7})
        fault("GET", "orgs/acme", "http500")
        ok_if("the plan cannot be read: the same honest line", lambda s: seats(s) == "The plan could not be read. An invitation can use a paid seat.", panel("heidi"))
        do("invite-cancel")

        # ================= confirmations use fresh permissions and the original account
        panel("heidi")
        accounts = os.path.join(data, "workspaces.json")
        n = len(gh_log())
        os.rename(accounts, accounts + ".saved")
        try:
            s = do("invite-understood on" + chr(10) + "invite-confirm",
                   lambda s: "saved GitHub account" in note(s))
            ok_if("a missing account file blocks confirmation before even a read",
                  lambda s: "saved GitHub account" in note(s) and people(s)["confirm"] is None
                  and len(gh_log()) == n, s)
        finally:
            os.rename(accounts + ".saved", accounts)
        do("load-people", lambda s: not people(s)["stale"])
        panel("heidi")
        plan({"name": "team", "seats": 10, "filled_seats": 10})
        n = len(gh_log())
        s = do("invite-understood on" + chr(10) + "invite-confirm", lambda s: "details changed" in note(s))
        ok_if("a changed seat warning requires another review",
              lambda s: "details changed" in note(s) and not writes(n) and people(s)["confirm"] is None, s)
        plan({"name": "team", "seats": 10, "filled_seats": 7})
        panel("heidi")
        change(lambda st: st["orgs"]["acme"]["members"].update(alice="member"))
        n = len(gh_log())
        s = do("invite-understood on" + chr(10) + "invite-confirm", lambda s: not people(s)["mayInvite"])
        ok_if("losing owner access blocks a confirmed invitation without switching accounts",
              lambda s: "Only owners of acme can invite" in note(s) and not writes(n)
              and {c["token_account"] for c in gh_log()[n:] if c["args"][0] == "api"} == {"alice"}, s)
        change(lambda st: st["orgs"]["acme"]["members"].update(alice="admin"))
        do("load-people", lambda s: people(s)["mayInvite"])
        do("cancel-invitation erin", lambda s: people(s)["cancel"])
        change(lambda st: st["orgs"]["acme"]["members"].update(alice="member"))
        n = len(gh_log())
        s = do("cancel-invitation-confirm", lambda s: not people(s)["mayInvite"])
        ok_if("a demoted owner cannot cancel from a previously opened panel",
              lambda s: "Only owners of acme can invite" in note(s) and not writes(n)
              and "erin" in invited(acme()), s)
        change(lambda st: st["orgs"]["acme"]["members"].update(alice="admin"))
        do("load-people", lambda s: people(s)["mayInvite"])
        panel("ivan")
        change(lambda st: st["orgs"]["acme"]["members"].update(ivan="member"))
        n = len(gh_log())
        s = do("invite-understood on" + chr(10) + "invite-confirm", lambda s: "is already in acme" in note(s))
        check("somebody joined before confirmation, so no POST is made", not writes(n), writes(n))
        ok_if("the membership change is shown in the refreshed list",
              lambda s: "ivan is already in acme" in note(s) and people(s)["command"] is None
              and ("ivan", "Member") in members(s) and "ivan" not in who(s), s)

        # ---- the scope
        change(lambda st: st.update(scopes={"alice": "gist, read:org, repo"}))
        n = len(gh_log())
        s = do("load-people")
        ok_if("without the admin:org scope the members are shown, the invitations say what is missing", lambda s: len(members(s)) == 4 and people(s)["pending"] is None and "The gh login of alice does not have the admin:org scope" in people(s)["pendingError"], s)
        ok_if("... with the command to copy, and what to do with it", lambda s: people(s)["command"] == SCOPE_COMMAND and "run this command in a terminal, then try again" in people(s)["pendingError"], s)
        check("the command has its Copy button on the page", reveal("copyScope") is not None, sorted(probes()))
        s = refused("an invitation is refused for the same reason, before any write", "invite judy", ["does not have the admin:org scope"])
        ok_if("... with the command", lambda s: people(s)["command"] == SCOPE_COMMAND, s)
        check("the command was only shown: gh ran nothing but reads", all(c["args"][:2] == ["auth", "token"] or c.get("method") == "GET" for c in gh_log()[n:]), gh_log()[n:])
        change(lambda st: st.pop("scopes"))
        body = {"invitee_id": 110, "role": "direct_member", "team_ids": []}
        for kind, words in (("scope", "The gh login of alice does not have the admin:org scope"), ("http403", "Usually the gh login does not have the admin:org scope")):
            panel("judy")
            fault("POST", "orgs/acme/invitations", kind)
            n = len(gh_log())
            s = do("invite-understood on" + chr(10) + "invite-confirm", lambda s: "did not happen" in note(s))
            wrote(f"a write that is refused ({kind}) is tried once", n, ("POST", "orgs/acme/invitations", body))
            ok_if("... and the note says why, with the command", lambda s: words in note(s) and people(s)["command"] == SCOPE_COMMAND and "judy" not in who(s) and "judy" not in invited(acme()), s)

        # ================= a write without an answer
        panel("heidi")
        fault("POST", "orgs/acme/invitations", "unreachable", "after")
        n = len(gh_log())
        s = do("invite-understood on" + chr(10) + "invite-confirm", lambda s: "The list read after it" in note(s))
        ok_if("no answer, but it was sent: both are said", lambda s: note(s).startswith("The invitation of heidi to acme did not get an answer, so it may have reached GitHub.") and note(s).endswith("The list read after it shows an invitation of heidi.") and people(s)["note"]["error"] and "heidi" in who(s), s)
        check("nothing happens by itself afterwards", quiet(3, len(gh_log())), gh_log()[n:])
        wrote("it was sent once", n, ("POST", "orgs/acme/invitations", {"invitee_id": 108, "role": "direct_member", "team_ids": []}))
        refused("trying again is refused: the invitation is there", "invite heidi", ["heidi already has an invitation to acme"])
        panel("judy")
        fault("POST", "orgs/acme/invitations", "unreachable")
        n = len(gh_log())
        s = do("invite-understood on" + chr(10) + "invite-confirm", lambda s: "The list read after it" in note(s))
        ok_if("no answer and it was not sent: the list says that too", lambda s: "may have reached GitHub" in note(s) and note(s).endswith("The list read after it shows no invitation of judy.") and "judy" not in who(s), s)
        wrote("... also sent once", n, ("POST", "orgs/acme/invitations", body))
        panel("lena")
        fault("POST", "orgs/acme/invitations", "hang", "after")
        n = len(gh_log())
        s = do("invite-understood on" + chr(10) + "invite-confirm", lambda s: "The list read after it" in note(s), 40)
        ok_if("a write that hangs is ended after 20 seconds and said the same way", lambda s: "did not get an answer, so it may have reached GitHub. GitHub did not answer in time." in note(s) and note(s).endswith("shows an invitation of lena."), s)
        wrote("... and is not repeated", n, ("POST", "orgs/acme/invitations", {"invitee_id": 112, "role": "direct_member", "team_ids": []}))

        # ================= cancelling an invitation
        before, n = acme(), len(gh_log())
        s = press("cancelInvitation500", lambda s: people(s)["cancel"])
        ok_if("Cancel invitation asks first and says what stays", lambda s: people(s)["cancel"] == "Cancel the invitation of erin to acme, as alice? Only this invitation is removed. Nobody who already joined is changed.", s)
        s = press("dialogCancel", lambda s: not people(s)["cancel"])
        ok_if("Keep it closes the question, nothing was called", lambda s: people(s)["cancel"] is None and len(gh_log()) == n, s)
        press("cancelInvitation500", lambda s: people(s)["cancel"])
        key(0x1B)
        s = wait(lambda s: not people(s)["cancel"])
        ok_if("Esc closes only the question, Settings stays open", lambda s: people(s)["cancel"] is None and s["page"] == "Settings" and len(gh_log()) == n, s)
        click("inviteTeam")
        check("a press on Team opens its list", "selectOption0" in probes(), sorted(probes()))
        key(0x1B)
        check("Esc closes only the list", "selectOption0" not in probes() and state()["page"] == "Settings", (state()["page"], sorted(probes())))
        click("inviteWho")
        type_text("x")
        key(0x1B)
        s = wait(lambda s: s["page"] != "Settings")
        ok_if("Esc with the cursor in a field goes back to the page that was open", lambda s: s["page"] == "Board" and len(gh_log()) == n, s)
        s = do("page settings", lambda s: s["page"] == "Settings")
        check("Settings opens where it was", "cancelInvitation500" in probes(), sorted(probes()))
        do("type-invite ")
        key(0x1B)
        s = wait(lambda s: s["page"] != "Settings")
        ok_if("Esc goes back too when nothing was pressed in Settings", lambda s: s["page"] == "Board", s)
        do("page settings", lambda s: s["page"] == "Settings")
        click_fixed("settings:github")
        check("a section opens with one press", "ghConnect" in probes(), sorted(probes()))
        key(0x1B)
        s = wait(lambda s: s["page"] != "Settings")
        ok_if("... and right after a press on a section", lambda s: s["page"] == "Board", s)
        do("page settings", lambda s: s["page"] == "Settings")
        click_fixed("settings:members")
        press("cancelInvitation500", lambda s: people(s)["cancel"])
        check("the question is on the screen", "cancelConfirm" in probes(), sorted(probes()))
        do("page board", lambda s: s["page"] == "Board")
        check("another page has no question of the members on it", not {"cancelConfirm", "dialogCancel"} & set(probes()), sorted(probes()))
        do("page settings", lambda s: s["page"] == "Settings")
        do("cancel-invitation-keep", lambda s: not people(s)["cancel"])
        press("cancelInvitation500", lambda s: people(s)["cancel"])
        s = press("cancelConfirm", lambda s: "erin" not in who(s))
        wrote("confirmed: one DELETE of that invitation, without a body", n, ("DELETE", "orgs/acme/invitations/500", None))
        ok_if("access and invitation were rechecked before cancellation and the list was read after it",
              lambda s: note(s) == "The invitation of erin to acme was cancelled."
              and people(s)["cancel"] is None and reads(n) == ACME_READS + ACME_READS, s)
        check("nobody else changed: the same members, teams and other invitations", acme() == {**before, "invitations": [i for i in before["invitations"] if i["id"] != 500]}, acme())
        n = len(gh_log())
        s = do("cancel-invitation 500" + chr(10) + "cancel-invitation-confirm")
        ok_if("an invitation that is not in the list cannot be cancelled", lambda s: "That invitation is not in the list." in notice(s) and len(gh_log()) == n, s)
        for login, phase, words in (("lena", "after", "The list read after it does not show the invitation of lena any more."), ("dave", "before", "The list read after it still shows the invitation of dave.")):
            number = next(i["id"] for i in acme()["invitations"] if i["login"] == login)
            do(f"cancel-invitation {login}", lambda s: people(s)["cancel"])
            fault("DELETE", f"orgs/acme/invitations/{number}", "unreachable", phase)
            n = len(gh_log())
            s = do("cancel-invitation-confirm" + chr(10) + "cancel-invitation-confirm", lambda s: "The list read after it" in note(s))
            ok_if(f"a cancel without an answer ({phase} it reached GitHub) says what the list shows", lambda s: note(s).startswith(f"Cancelling the invitation of {login} to acme did not get an answer, so it may have reached GitHub.") and note(s).endswith(words), s)
            wrote("... and is sent once", n, ("DELETE", f"orgs/acme/invitations/{number}", None))
        do("cancel-invitation eve@example.com", lambda s: people(s)["cancel"])
        change(lambda st: st["orgs"]["acme"].update(invitations=[i for i in st["orgs"]["acme"]["invitations"] if i["id"] != 499]))
        n = len(gh_log())
        s = do("cancel-invitation-confirm", lambda s: "no longer listed" in note(s))
        check("an invitation that was answered meanwhile gets no DELETE", not writes(n), writes(n))
        ok_if("the old invitation disappears from the refreshed list",
              lambda s: "no longer listed" in note(s) and "eve@example.com" not in who(s), s)

        # ================= Meeting focus
        panel("kim")
        do("invite-understood on")
        n = len(gh_log())
        do("focus", lambda s: s["focusActive"])
        s = do("invite-confirm" + chr(10) + "load-people" + chr(10) + "invite mona")
        ok_if("during focus neither a write nor a read starts, and the panel stays", lambda s: len(gh_log()) == n and people(s)["confirm"]["rows"]["Invited"] == "kim", s, (gh_log()[n:], people(s)))
        ok_if("... each message is held", lambda s: s["heldMessages"] == [WAITS] * 3 and WAITS not in notice(s), s, (s["heldMessages"], notice(s)))
        s = do("cancel-invitation frank" + chr(10) + "cancel-invitation-confirm", lambda s: len(s["heldMessages"]) == 4)
        ok_if("a cancel waits as well", lambda s: len(gh_log()) == n and people(s)["cancel"] and len(s["heldMessages"]) == 4 and "frank" in invited(acme()), s)
        do("cancel-invitation-keep")
        s = do("leave-focus", lambda s: not s["focusActive"])
        ok_if("leaving focus shows one summary", lambda s: s["heldMessages"] == [] and notice(s).startswith("While Meeting focus was on: " + WAITS), s)
        check("... and sends nothing that waited", quiet(2, n), gh_log()[n:])
        # A read that runs when focus starts.
        fault("GET", "orgs/acme/members", "slow")
        cmd("load-people")
        slow = answering_slowly("orgs/acme/members")
        s = wait(lambda s: s["github"]["work"] == "people")
        check("a slow read is running", slow and s["github"]["work"] == "people" and not s["busy"], s["github"])
        s = do("focus", lambda s: s["focusActive"])
        ok_if("focus stops a read, without an error, and holds the message", lambda s: s["heldMessages"] == ["The GitHub request was stopped."] and people(s)["error"] is None and people(s)["loaded"], s, (s["heldMessages"], people(s)["error"]))
        do("leave-focus", lambda s: not s["focusActive"])
        # A write that runs when focus starts.
        panel("mona")
        fault("POST", "orgs/acme/invitations", "slow")
        n = len(gh_log())
        cmd("invite-understood on" + chr(10) + "invite-confirm")
        slow = answering_slowly("orgs/acme/invitations")
        s = wait(lambda s: s["github"]["work"] == "invite")
        check("a slow write is running", slow and s["github"]["work"] == "invite" and len(writes(n)) == 1 and not s["busy"], (s["github"], writes(n)))
        s = do("focus", lambda s: s["focusActive"])
        ok_if("focus lets a write that started finish, and holds its message", lambda s: "mona" in invited(acme()) and s["heldMessages"] == ["GitHub sent the invitation to mona for acme."] and "mona" not in notice(s), s, (s["heldMessages"], notice(s), invited(acme())))
        wrote("... it was sent once", n, ("POST", "orgs/acme/invitations", {"invitee_id": 113, "role": "direct_member", "team_ids": []}))
        ok_if("only the checks before the write ran, and the list says it is old",
              lambda s: reads(n) == ACME_READS + ["users/mona", "orgs/acme"]
              and people(s)["stale"] and "mona" not in who(s), s, (reads(n), people(s)))
        s = do("leave-focus", lambda s: not s["focusActive"])
        ok_if("leaving focus says what was sent", lambda s: notice(s) == "While Meeting focus was on: GitHub sent the invitation to mona for acme.", s, notice(s))
        s = do("load-people", lambda s: not people(s)["stale"])
        ok_if("Refresh shows it", lambda s: "mona" in who(s) and not people(s)["stale"], s)

        # ================= a plain member of the same organization
        alice_acme = workspace_id("acme", "alice")
        panel("kim")
        n = len(gh_log())
        s = do("invite-understood on" + chr(10) + "add-workspace org acme bob" + chr(10) + "invite-confirm", lambda s: people(s)["account"] == "bob")
        ok_if("another workspace forgets the people and the open panel: nothing is sent", lambda s: people(s)["confirm"] is None and not people(s)["loaded"] and len(gh_log()) == n, s)
        s = press("loadPeople", lambda s: people(s)["loaded"])
        ok_if("a plain member sees the members", lambda s: members(s) == [("alice", "Owner"), ("carol", "Owner"), ("bob", "Member"), ("ivan", "Member")], s)
        ok_if("... and who can invite, in words", lambda s: not people(s)["mayInvite"] and people(s)["only"] == "Only owners of acme can invite. Owners: alice, carol." and people(s)["pending"] is None and people(s)["pendingError"] is None, s)
        check("... read as bob, without asking for what only owners see", reads(n) == ACME_READS[:3] and {c["token_account"] for c in gh_log()[n:] if c["args"][0] == "api"} == {"bob"}, reads(n))
        check("there is no form and no Cancel button", "loadPeople" in probes() and not [p for p in probes() if p.startswith(("invite", "cancel"))], sorted(probes()))
        refused("asked past the page, it is refused in the same words", "invite kim", ["Only owners of acme can invite. Owners: alice, carol."], 0)
        n = len(gh_log())
        s = do("cancel-invitation 501" + chr(10) + "cancel-invitation-confirm")
        ok_if("... a cancel too", lambda s: people(s)["cancel"] is None and len(gh_log()) == n, s)

        # ---- more people than are read
        do("add-workspace org bigco alice", lambda s: people(s)["place"] == "bigco")
        s = do("load-people", lambda s: people(s)["loaded"], 20)
        ok_if("a long list says honestly that more exist", lambda s: len(members(s)) == 301 and people(s)["more"] == "More members exist than the 301 read here.", s, people(s)["more"])
        n = len(gh_log())
        refused("a member past the end of the list is still refused", "invite m319", ["m319 is already in bigco."])
        check("... because that one person was asked for", "orgs/bigco/members/m319" in reads(n), reads(n))

        # ================= the repositories of an owner's workspace
        s = do("add-workspace owner octo alice", lambda s: s["workspaceLine"] == "Owner octo, as alice")
        n = len(gh_log())
        s = do("load-people")
        ok_if("without a repository there is nothing to read yet", lambda s: people(s)["place"] is None and notice(s) == "Choose a repository first." and len(gh_log()) == n, s)
        do("add-project Library", lambda s: s["projects"])
        do(chr(10).join("add-repository octo/" + name for name in ("tools", "lib", "open", "docs")), lambda s: len(people(s)["repositories"]) == 4)
        s = do("people-repository octo/other")
        ok_if("only repositories of its projects can be chosen", lambda s: people(s)["repositories"] == ["octo/docs", "octo/lib", "octo/open", "octo/tools"] and people(s)["repository"] == "" and "Choose a repository of the projects" in notice(s), s)
        s = do("people-repository octo/lib", lambda s: people(s)["place"] == "octo/lib")
        ok_if("choosing one reads nothing", lambda s: not people(s)["loaded"] and len(gh_log()) == n, s)
        s = press("loadPeople", lambda s: people(s)["loaded"])
        ok_if("collaborators are shown with their role, admin may invite", lambda s: members(s) == [("alice", "Admin"), ("bob", "Write"), ("carol", "Triage")] and people(s)["mayInvite"] and people(s)["pending"] == [], s)
        check("it read exactly that", reads(n) == LIB_READS and not writes(n), reads(n))
        for login, permission, word in (("dave", "Read", "pull"), ("frank", "Triage", "triage"), ("grace", "Write", "push")):
            s = panel(login, f";permission={permission.lower()}")
            ok_if(f"the panel names repository, person, permission {permission}, visibility and account", lambda s: people(s)["confirm"]["rows"] == {"Repository": "octo/lib", "Invited": login, "Permission": permission, "Visibility": "Private", "Sent by": "alice"}
                  and people(s)["confirm"]["notes"] == ["In a repository of a personal account GitHub may give write access, whatever permission is chosen here."], s)
            n = len(gh_log())
            s = do("invite-understood on" + chr(10) + "invite-confirm" + chr(10) + "invite-confirm", lambda s: login in who(s))
            wrote(f"one PUT for {login}, with the permission {word}", n, ("PUT", f"repos/octo/lib/collaborators/{login}", {"permission": word}))
            ok_if("... checked again right before it and read again after it", lambda s: reads(n) == LIB_READS + [f"users/{login}"] + LIB_READS and note(s) == f"GitHub sent the invitation to {login} for octo/lib.", s, reads(n))
        ok_if("the pending list shows the three permissions", lambda s: [(p["who"], p["line"].split(" · ")[0]) for p in people(s)["pending"]] == [("dave", "Read"), ("frank", "Triage"), ("grace", "Write")], s)
        same = lib()["permissions"]
        check("nobody who had access was changed", same == {"alice": "admin", "bob": "write", "carol": "triage"}, same)

        # ---- an invitation would change the permission of somebody with access
        refused("somebody with access is refused, and why", "invite bob;permission=read", ["bob already has access to octo/lib (Write). An invitation would change that permission, so nothing is sent."])
        refused("... in any spelling", "invite Carol;permission=write", ["carol already has access to octo/lib (Triage)."])
        refused("the owner is refused", "invite octo", ["octo owns octo/lib."])
        refused("somebody with an invitation is refused", "invite dave;permission=write", ["dave already has an invitation to octo/lib (Read"])
        refused("an address is refused before anything is read", "invite eve@example.com", ["A repository invitation needs a GitHub login, not an e-mail address."], 0)
        check("... and GitHub still has the same people and invitations", lib()["permissions"] == same and invited(lib()) == ["dave", "frank", "grace"], lib())

        # ---- things change between the check and the confirm
        panel("heidi", ";permission=read")
        change(lambda st: st["repos"]["octo/lib"]["permissions"].update(heidi="admin"))
        n = len(gh_log())
        s = do("invite-understood on" + chr(10) + "invite-confirm", lambda s: "was not sent" in note(s))
        ok_if("somebody got access meanwhile: the check right before the write refuses", lambda s: note(s).startswith("The invitation of heidi to octo/lib was not sent. heidi already has access to octo/lib (Admin).") and people(s)["note"]["error"], s)
        check("... no write, and the new permission is untouched", not writes(n) and lib()["permissions"]["heidi"] == "admin", (writes(n), lib()["permissions"]))
        panel("judy")
        change(lambda st: st["repos"]["octo/lib"]["invitations"].append({"id": 8000, "login": "judy", "role": "write", "inviter": "octo", "created_at": "2026-01-02T00:00:00Z"}))
        n = len(gh_log())
        s = do("invite-understood on" + chr(10) + "invite-confirm", lambda s: "was not sent" in note(s))
        ok_if("somebody else invited them meanwhile: not sent", lambda s: "judy already has an invitation to octo/lib (Write · invited by octo" in note(s) and not writes(n), s)
        panel("lena")
        change(lambda st: st["users"]["lena"].update(id=7777))
        n = len(gh_log())
        s = do("invite-understood on" + chr(10) + "invite-confirm", lambda s: "was not sent" in note(s))
        ok_if("another account has the login now: not sent", lambda s: "The account behind this login changed. Nothing was sent." in note(s) and not writes(n), s)
        # The last moment: access that comes after the last read and before the write. No check can see
        # it and GitHub replaces the permission, so what counts is that the app says so.
        panel("ivan", ";permission=read")
        fault("GET", "users/ivan", "slow")
        n = len(gh_log())
        cmd("invite-understood on" + chr(10) + "invite-confirm")
        check("the last read before the write is running", answering_slowly("users/ivan") and not writes(n), gh_log()[n:])
        change(lambda st: st["repos"]["octo/lib"]["permissions"].update(ivan="admin"))
        s = wait(lambda s: idle(s) and "ivan" in dict(members(s)) and note(s), 15)
        wrote("somebody got access after the last read: one PUT", n, ("PUT", "repos/octo/lib/collaborators/ivan", {"permission": "pull"}))
        check("... GitHub replaced their permission, as it does", lib()["permissions"]["ivan"] == "read" and dict(members(s))["ivan"] == "Read", (lib()["permissions"], members(s)))
        ok_if("... and the app says that a permission may have been replaced, not only that they were added", lambda s: "permission" in note(s), s, note(s))
        panel("kim")
        fault("GET", "repos/octo/lib/collaborators", "slow")
        n = len(gh_log())
        cmd("invite-understood on" + chr(10) + "invite-confirm")
        check("the check right before the write is running", answering_slowly("repos/octo/lib/collaborators") and not writes(n), gh_log()[n:])
        s = do("focus", lambda s: s["focusActive"])
        ok_if("Meeting focus that starts during that check stops the invitation before the write", lambda s: s["heldMessages"] == ["The invitation of kim to octo/lib was not sent, because Meeting focus started first."] and not writes(n) and "kim" not in invited(lib()), s, (s["heldMessages"], writes(n)))
        do("leave-focus", lambda s: not s["focusActive"])

        # ---- without an answer, and cancelled
        panel("mona", ";permission=triage")
        fault("PUT", "repos/octo/lib/collaborators/mona", "unreachable", "after")
        n = len(gh_log())
        s = do("invite-understood on" + chr(10) + "invite-confirm", lambda s: "The list read after it" in note(s))
        ok_if("a repository invitation without an answer is said the same way", lambda s: "may have reached GitHub" in note(s) and note(s).endswith("The list read after it shows an invitation of mona."), s)
        wrote("... and sent once", n, ("PUT", "repos/octo/lib/collaborators/mona", {"permission": "triage"}))
        before, number = lib(), next(i["id"] for i in lib()["invitations"] if i["login"] == "frank")
        do("cancel-invitation frank", lambda s: people(s)["cancel"])
        n = len(gh_log())
        s = do("cancel-invitation-confirm" + chr(10) + "cancel-invitation-confirm", lambda s: "frank" not in who(s))
        wrote("a repository invitation is cancelled by one DELETE", n, ("DELETE", f"repos/octo/lib/invitations/{number}", None))
        check("... and nobody else changed", lib() == {**before, "invitations": [i for i in before["invitations"] if i["id"] != number]} and note(s) == "The invitation of frank to octo/lib was cancelled.", (lib(), note(s)))

        # ---- the other repositories
        do("people-repository octo/open", lambda s: people(s)["place"] == "octo/open")
        do("load-people", lambda s: people(s)["loaded"])
        ok_if("a public repository is named as public", lambda s: people(s)["confirm"]["rows"]["Visibility"] == "Public", panel("dave"))
        do("people-repository octo/tools", lambda s: people(s)["place"] == "octo/tools")
        n = len(gh_log())
        s = do("load-people", lambda s: people(s)["loaded"])
        ok_if("another repository forgets the panel; without admin access it says who can invite", lambda s: people(s)["confirm"] is None and not people(s)["mayInvite"] and people(s)["only"] == "Only people with admin access to octo/tools can invite. Admin access: bob.", s)
        check("... its invitations are not asked for, and there is no form", reads(n) == ["repos/octo/tools", "repos/octo/tools/collaborators?per_page=100"] and "inviteOpen" not in probes(), (reads(n), sorted(probes())))
        do("people-repository octo/docs", lambda s: people(s)["place"] == "octo/docs")
        s = do("load-people", lambda s: people(s)["loaded"])
        ok_if("with read access the list is refused and that is shown in its place", lambda s: people(s)["members"] is None and people(s)["membersError"] and people(s)["only"] == "Only people with admin access to octo/docs can invite.", s)

        # ---- a repository of an organization adds a member at once
        do("add-workspace owner globex alice", lambda s: s["workspaceLine"] == "Owner globex, as alice")
        do("add-project Site", lambda s: s["projects"])
        do("add-repository globex/site", lambda s: people(s)["repositories"] == ["globex/site"])
        do("people-repository globex/site", lambda s: people(s)["place"] == "globex/site")
        do("load-people", lambda s: people(s)["loaded"])
        s = panel("grace", ";permission=write")
        ok_if("the panel says that a member may be added directly", lambda s: people(s)["confirm"]["notes"] == ["In an organization's repository GitHub may add an existing member directly, without an invitation."], s)
        n = len(gh_log())
        s = do("invite-understood on" + chr(10) + "invite-confirm", lambda s: ("grace", "Write") in members(s))
        wrote("one PUT", n, ("PUT", "repos/globex/site/collaborators/grace", {"permission": "push"}))
        ok_if("... and it says that nobody was invited but added", lambda s: note(s).startswith("GitHub added grace to globex/site directly, without an invitation.") and not people(s)["note"]["error"] and people(s)["pending"] == [], s)

        # ================= a restart reads nothing and kept nothing
        do("workspace " + alice_acme, lambda s: people(s)["place"] == "acme")
        do("load-people", lambda s: people(s)["loaded"])
        do("page board", lambda s: s["page"] == "Board")
        stop()
        n = len(gh_log())
        start()
        s = do("page settings", lambda s: s["page"] == "Settings")
        ok_if("after a restart the people are not there until somebody asks", lambda s: people(s)["place"] == "acme" and people(s)["account"] == "alice" and not people(s)["loaded"] and quiet(2, n), s, (people(s), gh_log()[n:]))
        kept = []
        for root, _, files in os.walk(data):
            for name in files:
                text = open(os.path.join(root, name), "rb").read().decode("utf8", "replace")
                kept += [(name, word) for word in ("example.com", "heidi", "mona", "carol", "invitation") if word in text]
        check("nothing that was read about people is in the data folder", not kept, kept)

        # ================= Code and reviews, and the bar for what is not saved
        before = workbench_file()
        do("focus", lambda s: s["focusActive"])
        click("settings:code")
        s = wait(lambda s: "sessionsFolder" in s["probes"])
        ok_if("during Meeting focus the section opens and looks for no CLI", lambda s: "sessionsFolder" in s["probes"] and not s["code"]["clis"], s)
        do("focus", lambda s: not s["focusActive"])
        s = wait(lambda s: s["code"]["clis"])
        ok_if("... and looks for both when it ends, without a press", lambda s: len(s["code"]["clis"]) == 2 and s["page"] == "Settings", s, s["code"]["clis"])
        click("sessionsFolder")
        type_text("C:" + chr(92) + "mc")
        check("what was typed shows the bar", {"saveSettings", "resetSettings"} <= set(probes()), sorted(probes()))
        check("... and is not stored before Save", workbench_file() == before, workbench_file())
        click_fixed("resetSettings")
        check("Reset takes the bar away and stores nothing", "saveSettings" not in probes() and workbench_file() == before, (sorted(probes()), workbench_file()))
        click("sessionsFolder")
        type_text("C:" + chr(92) + "mc")
        click("reviewCliSelect")
        click("selectOption2")
        click_fixed("saveSettings")
        wait(lambda s: "sessionsFolder" in workbench_file())
        check("Save stores the folder, the CLI and the theme of the form, and nothing else changes", workbench_file() == {**before, "appearance": "dark", "sessionsFolder": "C:" + chr(92) + "mc", "reviewCli": "codex"}, (workbench_file(), notice(state())))
        check("... and the bar is gone, in the same section", "saveSettings" not in probes() and "sessionsFolder" in probes(), sorted(probes()))
        click("sessionsFolder")
        key(0x23)
        key(0x08, 5)
        click("reviewCliSelect")
        click("selectOption0")
        click_fixed("saveSettings")
        wait(lambda s: "sessionsFolder" not in workbench_file())
        check("an empty field and the first choice clear them again", workbench_file() == {**before, "appearance": "dark"}, workbench_file())
        # ---- a main setting, through its switch
        def auto_answer():
            return json.load(open(os.path.join(data, "settings.json"), encoding="utf8")).get("AUTO_ANSWER", "off")
        click_fixed("settings:transcription")
        was = auto_answer()
        click("autoAnswer")
        check("a switch shows the bar and stores nothing yet", "saveSettings" in probes() and auto_answer() == was, (auto_answer(), sorted(probes())))
        click("autoAnswer")
        check("switched back there is nothing to save", "saveSettings" not in probes(), sorted(probes()))
        click("autoAnswer")
        click_fixed("saveSettings")
        wait(lambda s: auto_answer() != was and "saveSettings" not in s["probes"])
        check("Save stores the switch and the bar is gone", {was, auto_answer()} == {"on", "off"} and "saveSettings" not in probes(), (was, auto_answer(), notice(state()), sorted(probes())))
        click("autoAnswer")
        click_fixed("saveSettings")
        wait(lambda s: auto_answer() == was)
        check("... and back again", auto_answer() == was and "saveSettings" not in probes(), auto_answer())

        # ================= a second press on the button of an open menu closes it
        def pressed_twice(button, row):
            """Opens the menu of a button with a press, presses the button again, and gives what was there after each, and while the button was held."""
            click_fixed(button)
            wait(lambda s: row in s["probes"], 3)
            opened = row in probes()
            x, y, w, h = probes()[button]
            point = (int(y + h / 2) & 0xFFFF) << 16 | (int(x + w / 2) & 0xFFFF)
            user32.PostMessageW(window(), 0x0201, 1, point)
            time.sleep(0.15)
            settle()
            held = row in probes()
            user32.PostMessageW(window(), 0x0202, 0, point)
            settle()
            return opened, held, row in probes()
        click_fixed("settings:code")
        for n in range(3):
            check(f"a select: the first press opens, the second closes on its release ({n + 1})", pressed_twice("shellSelect", "selectOption0") == (True, True, False), sorted(probes()))
        click_fixed("reviewCliSelect")
        opened = "selectOption0" in probes()
        click_fixed("sessionsFolder")
        type_text("C")
        check("a press beside an open menu closes it and reaches what it was on", opened and "selectOption0" not in probes() and "saveSettings" in probes(), (opened, sorted(probes())))
        click_fixed("resetSettings")
        do("page board", lambda s: s["page"] == "Board")
        s = wait(lambda s: "nav-projects" in s["probes"], 4)
        check("Board shares the meeting sidebar without a workspace menu", "nav-meeting" in s["probes"] and "workspaceMenu" not in s["probes"])
        do("page settings", lambda s: s["page"] == "Settings")

        # ================= a shortcut is recorded, and runs nothing while it is
        TOGGLE, CHAT, REGION = "OVERLAY_TOGGLE_HOTKEY", "CLEAR_CHAT_HOTKEY", "SCREENSHOT_HOTKEY"
        ENTER, ESCAPE, BACKSPACE, F13, K = 0x0D, 0x1B, 0x08, 0x7C, 0x4B

        def form(name):
            return state()["shortcutForm"][name]

        def recording():
            return state()["recordingShortcut"], state()["shortcutsOff"]

        def free(held=CTRL_ALT_SHIFT):
            """Whether Windows would give the shortcut to somebody else: the app does not hold it."""
            got = user32.RegisterHotKey(None, 1, held, F13)
            if got:
                user32.UnregisterHotKey(None, 1)
            return bool(got)

        def pressed_system_wide():
            """What Windows posts for the shortcut. Returns whether the overlay was shown or hidden by it."""
            was = state()["overlayVisible"]
            user32.PostMessageW(hotkey_window(), 0x0312, TOGGLE_ID, 0)
            return wait(lambda s: s["overlayVisible"] != was, 1.5)["overlayVisible"] != was

        def works(name):
            """The registered shortcut runs its action, twice, so that the overlay is as it was."""
            held = wait(lambda s: not s["shortcutsOff"], 3)
            check(name, not held["shortcutsOff"] and not free() and pressed_system_wide() and pressed_system_wide(), recording())

        click_fixed("settings:shortcuts")
        check("there is no overlay shortcut in this section", "shortcut:" + CHAT in probes() and "shortcut:" + TOGGLE not in probes(), sorted(probes()))
        works("a registered shortcut runs its action")
        click("shortcut:" + CHAT)
        check("a click on the keys starts to record", recording() == (CHAT, True), recording())
        check("... and the app gives its system-wide shortcuts back to Windows", free())
        check("... so that the same shortcut runs nothing", not pressed_system_wide())
        key(K)
        check("a key alone is not taken", recording() == (CHAT, True) and form(CHAT)["keys"] == "", (recording(), form(CHAT)))
        chord(F13, CTRL, ALT, SHIFT)
        check("the keys of another action are taken, and it is named at once", form(CHAT) == {"keys": "Ctrl+Alt+Shift+F13", "error": "Already used by “Show or hide overlay”."}, form(CHAT))
        check("... the field is done", recording()[0] is None, recording())
        works("... and the shortcut works again")
        click("shortcut:" + CHAT)
        layout = user32.GetKeyboardLayout(user32.GetWindowThreadProcessId(window(), None))
        chord(user32.VkKeyScanExW(chr(92), layout) & 0xFF, CTRL, SHIFT)
        check("Shift and a sign are the key itself", form(CHAT) == {"keys": "Ctrl+Shift+" + chr(92), "error": None}, form(CHAT))
        check("the bar for what is not saved is there", "saveSettings" in probes(), sorted(probes()))
        click("shortcut:" + CHAT)
        key(ESCAPE)
        check("Esc keeps the keys and stays in Settings", recording()[0] is None and form(CHAT)["keys"] == "Ctrl+Shift+" + chr(92) and state()["page"] == "Settings", (recording(), form(CHAT), state()["page"]))
        works("... with every shortcut on again")
        click("shortcut:" + CHAT + "Edit")
        check("the pencil in the field records too, and goes away while it does", recording() == (CHAT, True) and not {"shortcut:" + CHAT + "Edit", "shortcut:" + CHAT + "Reset"} & set(probes()), (recording(), sorted(probes())))
        key(ESCAPE)
        check("... with the way back beside it once the keys are other ones", recording()[0] is None and {"shortcut:" + CHAT + "Edit", "shortcut:" + CHAT + "Reset"} <= set(probes()), (recording(), sorted(probes())))
        key(ENTER)
        check("Enter on it records as a click does", recording() == (CHAT, True), recording())
        key(BACKSPACE)
        check("Backspace turns the shortcut off", recording()[0] is None and form(CHAT)["keys"] == "" and "saveSettings" not in probes(), (recording(), form(CHAT)))
        works("... and the others work again")
        click("shortcut:STEALTH_HOTKEY")
        key(BACKSPACE)
        check("stealth mode cannot lose its shortcut", recording() == ("STEALTH_HOTKEY", True) and form("STEALTH_HOTKEY")["keys"] == "Ctrl+Alt+Shift+F17", (recording(), form("STEALTH_HOTKEY")))
        click("shortcut:" + REGION)
        check("a press on another field moves the recording there", recording() == (REGION, True), recording())
        click_fixed("settings:code")
        check("another section ends it", recording() == (None, False), recording())
        works("... and the shortcuts are on")
        # ---- the ways out that no key and no press in the window tells
        for what, line, back in (("another page", "page board", None), ("Meeting focus", "focus", "focus")):
            do("page settings", lambda s: s["page"] == "Settings")
            click_fixed("settings:shortcuts")
            click("shortcut:" + CHAT)
            check(f"before {what} it records", recording() == (CHAT, True) and free(), recording())
            do(line)
            check(f"{what} ends it", recording() == (None, False), recording())
            if back:
                do(back, lambda s: not s["focusActive"])
            works("... and the shortcuts are on")
        do("page settings", lambda s: s["page"] == "Settings")
        click_fixed("settings:shortcuts")
        click("shortcut:" + CHAT)
        check("before the window goes it records", recording() == (CHAT, True) and free(), recording())
        user32.PostMessageW(window(), 0x0010, 0, 0)
        # Closing an idle workspace now quits the app. The old state file is a
        # snapshot from before exit and cannot tell us whether shortcuts work.
        exited = kernel32.WaitForSingleObject(wt.HANDLE(pi.hProcess), 8000) == 0
        check("closing while recording exits and releases the shortcut", exited and window() is None and free(), exited)
        if not exited:
            raise RuntimeError("the workspace did not close")
        kernel32.CloseHandle(wt.HANDLE(pi.hProcess))
        kernel32.CloseHandle(wt.HANDLE(pi.hThread))
        start()
        check("a new process starts outside shortcut recording", recording() == (None, False), recording())
        works("... and the shortcuts are on again")
        do("page settings", lambda s: s["page"] == "Settings")
        wait(lambda s: window())
        # ---- a session
        click_fixed("settings:shortcuts")
        click("shortcut:" + CHAT)
        cmd("capture")
        s = wait(lambda s: s["listening"] and not s["shortcutsOff"], 15)
        check("a session that starts ends it", s["listening"] and recording() == (None, False), (s["listening"], recording()))
        cmd("page settings")
        wait(lambda s: s["page"] == "Settings" and "settings:shortcuts" in s["probes"])
        click_fixed("settings:shortcuts")
        click("shortcut:" + CHAT)
        check("... and none can be recorded while it runs", recording() == (None, False), recording())
        works("... so that its shortcuts work")
        cmd("end")
        wait(lambda s: not s["listening"] and not s["session"], 15)
        # ---- saved, in the form of the settings file
        cmd("page settings")
        wait(lambda s: s["page"] == "Settings" and "settings:shortcuts" in s["probes"])
        click_fixed("settings:shortcuts")
        click("shortcut:" + CHAT)
        chord(F13, ALT, SHIFT)
        click_fixed("saveSettings")
        saved = lambda: json.load(open(os.path.join(data, "settings.json"), encoding="utf8"))
        wait(lambda s: saved().get(CHAT))
        check("Save stores the new keys, and the others as they were", saved()[CHAT] == "Alt+Shift+F13" and saved()["STEALTH_HOTKEY"] == "Ctrl+Alt+Shift+F17" and saved()[TOGGLE] == "Ctrl+Alt+Shift+F13" and saved()[REGION] == "", {k: v for k, v in saved().items() if "HOTKEY" in k and v})
        works("... and the shortcuts work after it")
        click("shortcut:" + CHAT + "Reset")
        check("the small button brings the default back, without recording", form(CHAT)["keys"] not in ("", "Alt+Shift+F13") and recording() == (None, False) and "shortcut:" + CHAT + "Reset" not in probes(), (form(CHAT), recording()))
        # ---- the one of Meeting focus, with the same part
        click_fixed("resetSettings")
        click_fixed("settings:meeting")
        click("shortcut:FOCUS_HOTKEY")
        check("the shortcut of Meeting focus is recorded the same way", recording()[0] == "FOCUS_HOTKEY", recording())
        chord(0x4D, CTRL, ALT, SHIFT)
        check("... and shown", form("FOCUS_HOTKEY")["keys"] == "Ctrl+Alt+Shift+M", form("FOCUS_HOTKEY"))
        click_fixed("resetSettings")
        check("Reset puts back what is saved", form("FOCUS_HOTKEY")["keys"] == "" and "saveSettings" not in probes(), form("FOCUS_HOTKEY"))
        before = workbench_file()
        click("shortcut:FOCUS_HOTKEY")
        chord(F13, CTRL, SHIFT)
        click_fixed("saveSettings")
        s = wait(lambda s: s["focusRegistered"] and "saveSettings" not in s["probes"])
        check("Save stores it with the settings of the board, and nothing else there", workbench_file() == {**before, "focusHotkey": "Ctrl+Shift+F13"} and s["focusRegistered"], (workbench_file(), notice(s)))
        user32.PostMessageW(hotkey_window(), 0x0312, FOCUS_ID, 0)
        on = wait(lambda s: s["focusActive"], 4)["focusActive"]
        user32.PostMessageW(hotkey_window(), 0x0312, FOCUS_ID, 0)
        check("... and it switches Meeting focus on and off", on and not free(0x2 | 0x4) and not wait(lambda s: not s["focusActive"], 4)["focusActive"], on)
        click("shortcut:FOCUS_HOTKEY")
        check("while it is recorded Windows has it back like the others", recording() == ("FOCUS_HOTKEY", True) and free(0x2 | 0x4) and free(), recording())
        user32.PostMessageW(hotkey_window(), 0x0312, FOCUS_ID, 0)
        check("... and does nothing", not wait(lambda s: s["focusActive"], 1)["focusActive"], recording())
        key(BACKSPACE)
        click_fixed("saveSettings")
        s = wait(lambda s: not s["focusRegistered"] and "saveSettings" not in s["probes"])
        check("Backspace and Save switch it off again", workbench_file() == before and not s["focusRegistered"], (workbench_file(), notice(s)))
        works("... and the other shortcuts still work")
        # ---- a saved key: dots stand for it, and they are never what is typed or saved
        click_fixed("settings:agent")
        check("dots stand for the saved key, and nothing is there to save", "agentKeySaved" in probes() and "saveSettings" not in probes(), sorted(probes()))
        click("agentKey")
        check("they make room for a new key", "agentKeySaved" not in probes() and "saveSettings" not in probes(), sorted(probes()))
        type_text("x")
        check("... which is something to save", "agentKeySaved" not in probes() and "saveSettings" in probes(), sorted(probes()))
        key(BACKSPACE)
        check("... until it is taken away again", "saveSettings" not in probes(), sorted(probes()))
        type_text("x")
        click_fixed("resetSettings")
        check("Reset brings the dots back", "agentKeySaved" in probes() and "saveSettings" not in probes(), sorted(probes()))
        click_fixed("settingsClose")
        s = wait(lambda s: s["page"] != "Settings")
        ok_if("the round button leaves Settings", lambda s: s["page"] != "Settings", s)

        # ================= the whole run
        calls = gh_log()
        apis = [c for c in calls if c["args"][0] == "api"]
        check("every write of the run was asked for by a step above, whole and in this order", [(c["args"], json.loads(c["body"]) if c["body"] else None) for c in writes()] == expected, len(writes()))

        def shape(c):
            parts = c["path"].split("/")
            return c["method"], "/".join([parts[0]] + (["ORG"] if parts[0] == "orgs" else ["OWNER", "NAME"]) + [parts[2] if parts[0] == "orgs" else parts[3]] + [("N" if p.isdigit() else "LOGIN") for p in parts[3 if parts[0] == "orgs" else 4:]])
        shapes = {shape(c) for c in writes()}
        check("the writes have exactly the four shapes of people", shapes == {("POST", "orgs/ORG/invitations"), ("DELETE", "orgs/ORG/invitations/N"), ("PUT", "repos/OWNER/NAME/collaborators/LOGIN"), ("DELETE", "repos/OWNER/NAME/invitations/N")}, shapes)
        check("gh was only asked for a token or an api call: no switch, refresh, login or logout", {tuple(c["args"][:2]) for c in calls if c["args"][0] != "api"} == {("auth", "token")}, {tuple(c["args"][:2]) for c in calls})
        check("the fake refused nothing", not [c for c in calls if c["refused"]], [c for c in calls if c["refused"]])
        check("every call had its own token, no ambient one, no console window and prompts off", all(c["token_account"] in ("alice", "bob") and c["prompt_disabled"] == "1" for c in apis) and not any(c["github_token_set"] or c["gh_debug_set"] or c["console_window"] for c in calls), "")
        asked = json.loads(urllib.request.urlopen(f"http://127.0.0.1:{port}/__requests", timeout=5).read())
        # The app listened for a moment above. A sound this PC made then is sent as audio, and the
        # stand-in answers with a text of its own, from which notes are made.
        of_a_sound = [r for r in asked if r["path"] == "/v1/audio/transcriptions" or r["summary"].get("reply_kind") == "notes"]
        named = [r for r in asked if any(word in json.dumps(r).lower() for word in [*(f'"{login}"' for login in IDS), "example.com", "invitation", "collaborator"])]
        check("nothing about people went to the AI", named == [] and len(of_a_sound) == len(asked), asked)
        check("no step touched the overlay, the busy flag or the session", not untouched, untouched[:2])
        stop()
        found = []
        for root, _, files in os.walk(work):
            for name in files:
                # The program itself and the scenario the fake signs in from.
                if name in ("gh.exe", "fake-gh-scenario.json"):
                    continue
                text = open(os.path.join(root, name), "rb").read().decode("utf8", "replace")
                found += [(name, token) for token in (ALICE_TOKEN, BOB_TOKEN, "ghp_") if token in text]
        check("no token is in state.json, the data folder, the logs or the state of the fake", not found, found)
    finally:
        # Only the processes this script started.
        kernel32.TerminateProcess(wt.HANDLE(pi.hProcess), 0)
        mock_proc.kill()
        user32.CloseDesktop(desktop)
    print(f"{sum(results)}/{len(results)} checks passed", flush=True)


# SetThreadDesktop needs a thread that owns no windows.
finished = []
t = threading.Thread(target=lambda: (main(), finished.append(True)))
t.start()
t.join()
sys.exit(0 if finished and results and all(results) else 1)
