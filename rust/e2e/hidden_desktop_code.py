"""Runs the app on a hidden Windows desktop through a whole code session: from the approval of a
ticket to IN PROGRESS, with two repositories, real terminals and a fake CLI.

Checks: the plan makes nothing; a cancel leaves nothing; two starts at once give one session; the
CLI starts in the session folder with the questions on; a ticket moves only after its session was
made, also a shared one while another GitHub call runs; a failed move leaves the session open and can
be tried again; commits show up in the work; terminal output never reaches the store; Meeting focus
holds everything and says it once; closing a tab, a session and the app asks when programs run; the
buttons of the Code page do all of this too, pressed with posted messages; output in two terminals
for ten seconds builds neither the workspace nor the sidebar (builds are counted, not timed); a
Windows shutdown does not ask; and no process of the app stays after it ended.

The real `gh`, `claude` and `codex` are never started: the app is given the fakes through COMMIT_BIRD_GH,
COMMIT_BIRD_CLAUDE and COMMIT_BIRD_CODEX, and with COMMIT_BIRD_DATA_DIR set nothing else can be used. Git runs
with the data folder as its home, the remotes are folders, and no network address is used. Nothing
appears on the screen, the real mouse and keyboard are never touched (the automation file, and
messages posted to the window of this app on the hidden desktop).

Limits: a hidden desktop has no foreground window, so which shortcuts are registered while the cursor
is in a terminal is checked by the unit tests of controller.rs and shortcuts.rs.

The mock answers for the AI and the speech recognition, on this PC only.

usage: python hidden_desktop_code.py <app.exe> <mock.exe> <workdir>
(commit-bird-fake-gh.exe and commit-bird-fake-cli.exe must be next to mock.exe)
"""
import ctypes, ctypes.wintypes as wt, json, os, shutil, socket, subprocess, sys, time

app, mock, work = (os.path.abspath(p) for p in sys.argv[1:4])
user32, kernel32 = ctypes.WinDLL("user32", use_last_error=True), ctypes.WinDLL("kernel32", use_last_error=True)
user32.CreateDesktopW.restype = wt.HANDLE
user32.CreateDesktopW.argtypes = [wt.LPCWSTR, wt.LPCWSTR, ctypes.c_void_p, wt.DWORD, wt.DWORD, ctypes.c_void_p]
user32.SetThreadDesktop.argtypes = [wt.HANDLE]
user32.CloseDesktop.argtypes = [wt.HANDLE]
user32.GetWindowThreadProcessId.argtypes = [wt.HWND, ctypes.POINTER(wt.DWORD)]
user32.GetClassNameW.argtypes = [wt.HWND, wt.LPWSTR, ctypes.c_int]
user32.SendMessageTimeoutW.argtypes = [wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM, wt.UINT, wt.UINT, ctypes.c_void_p]
user32.ClientToScreen.argtypes = [wt.HWND, ctypes.POINTER(wt.POINT)]
user32.PostMessageW.argtypes = [wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM]
user32.SetWindowPos.argtypes = [wt.HWND, wt.HWND, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, wt.UINT]
ENUM = ctypes.WINFUNCTYPE(wt.BOOL, wt.HWND, wt.LPARAM)
user32.EnumDesktopWindows.argtypes = [wt.HANDLE, ENUM, wt.LPARAM]
kernel32.CreateToolhelp32Snapshot.restype = wt.HANDLE
kernel32.CreateToolhelp32Snapshot.argtypes = [wt.DWORD, wt.DWORD]
kernel32.OpenProcess.restype = wt.HANDLE
kernel32.OpenProcess.argtypes = [wt.DWORD, wt.BOOL, wt.DWORD]
kernel32.CloseHandle.argtypes = [wt.HANDLE]
kernel32.WaitForSingleObject.argtypes = [wt.HANDLE, wt.DWORD]
kernel32.TerminateProcess.argtypes = [wt.HANDLE, wt.UINT]


class STARTUPINFOW(ctypes.Structure):
    _fields_ = [("cb", wt.DWORD), ("lpReserved", wt.LPWSTR), ("lpDesktop", wt.LPWSTR), ("lpTitle", wt.LPWSTR),
                ("dwX", wt.DWORD), ("dwY", wt.DWORD), ("dwXSize", wt.DWORD), ("dwYSize", wt.DWORD),
                ("dwXCountChars", wt.DWORD), ("dwYCountChars", wt.DWORD), ("dwFillAttribute", wt.DWORD),
                ("dwFlags", wt.DWORD), ("wShowWindow", wt.WORD), ("cbReserved2", wt.WORD),
                ("lpReserved2", ctypes.c_void_p), ("hStdInput", wt.HANDLE), ("hStdOutput", wt.HANDLE), ("hStdError", wt.HANDLE)]


class PROCESS_INFORMATION(ctypes.Structure):
    _fields_ = [("hProcess", wt.HANDLE), ("hThread", wt.HANDLE), ("dwProcessId", wt.DWORD), ("dwThreadId", wt.DWORD)]


class PROCESSENTRY32W(ctypes.Structure):
    _fields_ = [("dwSize", wt.DWORD), ("cntUsage", wt.DWORD), ("pid", wt.DWORD), ("heap", ctypes.c_size_t), ("module", wt.DWORD),
                ("threads", wt.DWORD), ("parent", wt.DWORD), ("pri", wt.LONG), ("flags", wt.DWORD), ("name", wt.WCHAR * 260)]


kernel32.Process32FirstW.argtypes = kernel32.Process32NextW.argtypes = [wt.HANDLE, ctypes.POINTER(PROCESSENTRY32W)]

# The process id keeps two runs at the same time apart.
DESKTOP = f"commit-bird-hidden-code-{os.getpid()}"
BOARD = "acme/board"
MEETING = "33333333-3333-4333-8333-333333333331"
results = []


def check(name, ok, detail=""):
    results.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + (f"  [{detail}]" if not ok else ""), flush=True)


def uuid(n):
    return f"44444444-4444-4444-8444-{n:012d}"


kernel32.GetProcessTimes.argtypes = [wt.HANDLE] + [ctypes.POINTER(wt.FILETIME)] * 4


def creation_time(pid):
    handle = kernel32.OpenProcess(0x1000, False, pid)  # PROCESS_QUERY_LIMITED_INFORMATION
    if not handle:
        return None
    try:
        times = [wt.FILETIME() for _ in range(4)]
        if kernel32.GetProcessTimes(handle, *(ctypes.byref(t) for t in times)):
            return (times[0].dwHighDateTime << 32) | times[0].dwLowDateTime
    finally:
        kernel32.CloseHandle(handle)
    return None


def descendants(root):
    """Every process started by `root` or below it: {pid: name}."""
    snapshot, entry, rows = kernel32.CreateToolhelp32Snapshot(2, 0), PROCESSENTRY32W(), []
    entry.dwSize = ctypes.sizeof(entry)
    more = kernel32.Process32FirstW(snapshot, ctypes.byref(entry))
    while more:
        rows.append((entry.pid, entry.parent, entry.name))
        more = kernel32.Process32NextW(snapshot, ctypes.byref(entry))
    kernel32.CloseHandle(snapshot)
    born = {root: creation_time(root)}
    found, grown = {}, True
    while grown:
        grown = False
        for pid, parent, name in rows:
            if pid not in found and pid != root and (parent == root or parent in found):
                # Windows can reuse a departed parent's PID for a new process.
                # Keep unqueryable processes in scope, exclude only impossible edges.
                if pid not in born:
                    born[pid] = creation_time(pid)
                if born[parent] is not None and born[pid] is not None and born[pid] < born[parent]:
                    continue
                found[pid] = name
                grown = True
    return found


def open_handles(pids):
    """Handles that keep naming these processes, so that a reused id is not mistaken for one."""
    return {pid: h for pid in pids if (h := kernel32.OpenProcess(0x00100000, False, pid))}


def still_running(handles, timeout):
    """The ones that did not end in time."""
    end = time.time() + timeout
    left = dict(handles)
    while left and time.time() < end:
        left = {pid: h for pid, h in left.items() if kernel32.WaitForSingleObject(h, 0) != 0}
        time.sleep(0.05)
    return sorted(left)


def main():
    if len(work) > 125:
        sys.exit("The work folder is too long: with the names of the sessions its paths pass the 260 characters of Windows.")
    if os.path.exists(work):
        # Only a folder of an earlier run: git makes its files read-only, so they need a second try.
        if os.listdir(work) and not os.path.exists(os.path.join(work, "cli.json")):
            sys.exit(f"{work} is not empty and not from this script")
        shutil.rmtree(work, onerror=lambda remove, path, _: (os.chmod(path, 0o700), remove(path)))
    os.makedirs(work)
    auto, data = os.path.join(work, "auto"), os.path.join(work, "data \u00e9")
    beside = os.path.dirname(mock)
    programs = os.path.join(work, "programs")
    for folder in (auto, data, programs, os.path.join(data, "tickets")):
        os.makedirs(folder)
    shutil.copy(os.path.join(beside, "commit-bird-fake-gh.exe"), os.path.join(programs, "gh.exe"))
    for name in ("claude", "codex"):
        shutil.copy(os.path.join(beside, "commit-bird-fake-cli.exe"), os.path.join(programs, name + ".exe"))
    scenario = subprocess.run([os.path.join(programs, "gh.exe"), "--dump-scenario", "workbench"], capture_output=True, text=True, check=True).stdout
    open(os.path.join(programs, "fake-gh-scenario.json"), "w", encoding="utf8").write(scenario)
    gh_state, gh_log, cli_log = (os.path.join(work, n) for n in ("ghstate.json", "ghlog.jsonl", "clilog.jsonl"))
    cli_scenario = os.path.join(work, "cli.json")
    # The first start works and then stays open for a line; a second one waits, floods and stays.
    commit = {"commit": {"file": "login.txt", "text": "fixed\n", "message": "Repair the sign-in form"}}
    json.dump({"runs": [
        {"when": {"call": 1}, "steps": [{"print": "Reading TICKET.md\n"}, {"ask": "Run the tests?", "yes": [{"print": "Tests passed\n"}]}, commit, {"print": "Done\n"}]},
        {"when": {"call": 2}, "steps": [{"ask": "Flood?", "yes": [{"flood": 3000000}]}, {"echo_lines": True}]},
        {"steps": [{"print": "Ready\n"}, {"echo_lines": True}]},
    ]}, open(cli_scenario, "w", encoding="utf8"))

    # ---- git, only in this folder and with its own settings
    git_home = os.path.join(data, "gitconfig")
    open(git_home, "w", encoding="utf8").write("[user]\n\tname = Test\n\temail = test@example.com\n[init]\n\tdefaultBranch = main\n[core]\n\tautocrlf = false\n")
    git_env = {k: v for k, v in os.environ.items() if not k.upper().startswith("GIT_")}
    git_env.update(HOME=data, USERPROFILE=data, XDG_CONFIG_HOME=data, GIT_CONFIG_GLOBAL=git_home, GIT_CONFIG_NOSYSTEM="1", GIT_TERMINAL_PROMPT="0", GIT_CEILING_DIRECTORIES=work)

    def git(folder, *args):
        done = subprocess.run(["git", *args], cwd=folder, env=git_env, capture_output=True, text=True, encoding="utf8", stdin=subprocess.DEVNULL)
        if done.returncode:
            sys.exit(f"git {args} failed: {done.stdout}{done.stderr}")
        return done.stdout.strip()

    code = os.path.join(work, "code")
    os.makedirs(code)
    for name in ("api", "web"):
        seed, remote = os.path.join(work, "seeds", name), os.path.join(work, "remotes", name + ".git")
        os.makedirs(seed)
        git(seed, "init", "-q", "-b", "main")
        open(os.path.join(seed, "a.txt"), "w").write("one\n")
        git(seed, "add", "a.txt")
        git(seed, "commit", "-q", "-m", "First")
        git(work, "clone", "-q", "--bare", seed, remote)
        git(work, "clone", "-q", remote, os.path.join(code, name))

    # ---- the fake GitHub
    def read_gh():
        return json.load(open(gh_state, encoding="utf8"))

    def write_gh(content):
        json.dump(content, open(gh_state + ".tmp", "w", encoding="utf8"))
        os.replace(gh_state + ".tmp", gh_state)

    write_gh({"clock": 0, "faults": [], "hooks": [], "repos": {BOARD: {"private": True, "permissions": {"alice": "write", "bob": "write"}, "labels": [], "issues": [], "next_number": 1, "seq": 0, "branches": ["main"]}}})

    def fault(**what):
        content = read_gh()
        content["faults"].append(dict({"times": 1}, **what))
        write_gh(content)

    def lines(path):
        try:
            return [json.loads(line) for line in open(path, encoding="utf8") if line.strip()]
        except OSError:
            return []

    def patches(since=0):
        return [c for c in lines(gh_log)[since:] if c["args"][0] == "api" and "PATCH" in c["args"]]

    def cli_starts():
        return [e for e in lines(cli_log) if e["event"] == "start"]

    desktop = user32.CreateDesktopW(DESKTOP, None, None, 0, 0x10000000, None)
    if not desktop or not user32.SetThreadDesktop(desktop):
        sys.exit(f"cannot create the hidden desktop: {ctypes.get_last_error()}")
    pi = PROCESS_INFORMATION()
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = s.getsockname()[1]
    mock_proc = subprocess.Popen([mock], env=dict(os.environ, HOST="127.0.0.1", PORT=str(port), MOCK_DELAY_MS="5"), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    def alive():
        return kernel32.WaitForSingleObject(pi.hProcess, 0) != 0

    def start():
        names = ["HOTKEY", "SCREENSHOT_HOTKEY", "FULL_SCREENSHOT_HOTKEY", "STEALTH_HOTKEY", "SCREEN_ASSIST_HOTKEY", "IMPROVE_SOLUTION_HOTKEY", "CLEAR_CHAT_HOTKEY", "SETTINGS_HOTKEY"]
        names += ["OVERLAY_%s_HOTKEY" % n for n in ("TOGGLE", "LEFT", "RIGHT", "UP", "DOWN", "SCROLL_UP", "SCROLL_DOWN", "OPACITY_DOWN", "OPACITY_UP", "RESET")]
        settings = dict({n: "" for n in names}, shortcutVersion="2", STEALTH_HOTKEY="Ctrl+Alt+F23")
        json.dump(settings, open(os.path.join(data, "settings.json"), "w"))
        if not os.path.exists(os.path.join(data, "workbench-settings.json")):
            json.dump({"focusHotkey": "", "repoFolders": [], "shell": "cmd"}, open(os.path.join(data, "workbench-settings.json"), "w"))
        env = dict(os.environ, COMMIT_BIRD_AUTOMATION=auto, COMMIT_BIRD_DATA_DIR=data, AGENT_PROVIDER="openai", AGENT_API_KEY="mock", STT_PROVIDER="openai", STT_PROVIDER_API_KEY="mock",
                   COMMIT_BIRD_OPENAI_BASE_URL=f"http://127.0.0.1:{port}/v1", COMMIT_BIRD_GROQ_BASE_URL=f"http://127.0.0.1:{port}/openai/v1", COMMIT_BIRD_GH=os.path.join(programs, "gh.exe"),
                   COMMIT_BIRD_CLAUDE=os.path.join(programs, "claude.exe"), COMMIT_BIRD_CODEX=os.path.join(programs, "codex.exe"), FAKE_GH_STATE=gh_state, FAKE_GH_LOG=gh_log,
                   FAKE_CLI_SCENARIO=cli_scenario, FAKE_CLI_LOG=cli_log, COMMIT_BIRD_SHARED_POLL_MS="3600000")
        block = ctypes.create_unicode_buffer("\0".join(f"{k}={v}" for k, v in sorted(env.items(), key=lambda kv: kv[0].upper())) + "\0\0")
        for name in ("state.json", "commands.txt"):
            if os.path.exists(os.path.join(auto, name)):
                os.remove(os.path.join(auto, name))
        si = STARTUPINFOW()
        si.cb = ctypes.sizeof(si)
        si.lpDesktop = DESKTOP
        if not kernel32.CreateProcessW(app, None, None, None, False, 0x400 | 0x08000000, block, work, ctypes.byref(si), ctypes.byref(pi)):
            sys.exit(f"cannot start the app: {ctypes.get_last_error()}")
        s = wait(lambda s: s.get("overlayRect"), 30)
        check("the app runs on the hidden desktop", bool(s.get("overlayRect")), s)
        return s

    def cmd(*commands):
        with open(os.path.join(auto, "commands.txt"), "a", encoding="utf8") as f:
            f.write("".join(line + "\n" for line in commands))

    def state():
        for _ in range(40):
            try:
                return json.load(open(os.path.join(auto, "state.json"), encoding="utf8"))
            except Exception:
                time.sleep(0.05)
        return {}

    def wait(pred, timeout=15):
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

    def expect(name, pred, timeout=15, detail=None):
        """Waits for a state and reports whether it came."""
        s = wait(pred, timeout)
        try:
            good = bool(pred(s))
        except Exception as error:
            good = False
            detail = detail or (lambda _: repr(error))
        check(name, good, detail(s) if detail else (notice(s), s.get("code")))
        return s

    def notice(s):
        return (s.get("notice") or {}).get("text", "")

    def ticket(s, n):
        return next(t for t in s["tickets"] if t["number"] == n)

    def status(s, n):
        return ticket(s, n)["status"]

    def setup(s):
        return s["code"]["setup"] or {}

    def tabs(s):
        return s["code"]["tabs"]

    def session_of(s, n):
        return next((x for x in s["code"]["sessions"] if x["ticket"] == n and not x["closed"]), None)

    def settled(s):
        return all(not t["starting"] for t in tabs(s)) and all(not w["loading"] for w in s["code"]["work"].values())

    def windows(kind=None):
        """The windows of the app, all or the ones of this class."""
        found = []

        @ENUM
        def each(h, _):
            pid, name = wt.DWORD(), ctypes.create_unicode_buffer(100)
            user32.GetWindowThreadProcessId(h, ctypes.byref(pid))
            user32.GetClassNameW(h, name, 100)
            if pid.value == pi.dwProcessId and kind in (None, name.value):
                found.append(h)
            return True
        user32.EnumDesktopWindows(desktop, each, 0)
        return found

    def main_window():
        """The one that is not the overlay, which is always on top."""
        end = time.time() + 15
        while time.time() < end:
            for h in windows():
                if user32.IsWindowVisible(h) and not user32.GetWindowLongW(h, -20) & 0x8:
                    return h
            time.sleep(0.05)
        sys.exit("the app has no window")

    def hit(place, button=1, between=None):
        """Clicks the middle of this place, and does something while the button is down."""
        x, y, w, h = place
        at, window = int(y + h / 2) << 16 | int(x + w / 2), main_window()
        for message, held in ((0x0200, 0), (0x0201 if button == 1 else 0x0207, 1 if button == 1 else 0x10), (0x0202 if button == 1 else 0x0208, 0)):
            if between and message == 0x0202:
                between()
            user32.PostMessageW(window, message, held, at)
            time.sleep(0.08)

    def press(name, button=1):
        """Clicks the middle of what the page drew under this name, with posted messages."""
        place, end = None, time.time() + 15
        while time.time() < end:
            now = state().get("probes", {}).get(name)
            # What still moves is not pressed yet.
            if now and now == place:
                break
            place = now
            time.sleep(0.15)
        if not place:
            check(f"{name} is on the page", False, sorted(state().get("probes", {})))
            return
        hit(place, button)

    def scroll_changes_to(name):
        """Keep the entire row inside the changes list before clicking."""
        for _ in range(60):
            s = state()
            place = s["probes"].get(name)
            # The fixed footer starts a border and 12 px of padding above
            # the summary. The pull button is below both and can hide a row.
            bottom = s["probes"]["codeGoesIn"][1] - 13
            if place and place[1] + place[3] <= bottom:
                return
            x, y, w, h = s["probes"]["codeChanges"]
            corner = wt.POINT(int(x + w / 2), int(y + h / 2))
            user32.ClientToScreen(main_window(), ctypes.byref(corner))
            user32.PostMessageW(main_window(), 0x020A, (-360 & 0xFFFF) << 16, (corner.y & 0xFFFF) << 16 | (corner.x & 0xFFFF))
            time.sleep(0.15)
        check(f"the wheel brings {name} to the page", False, state()["probes"])

    def gone(*names):
        return lambda s: not any(n in s["probes"] for n in names)

    def commands_done():
        """Two states written after the last command."""
        path = os.path.join(auto, "state.json")
        for _ in range(2):
            before, end = os.stat(path).st_mtime_ns, time.time() + 5
            while os.stat(path).st_mtime_ns == before and time.time() < end:
                time.sleep(0.02)

    try:
        # ================= a workspace, a project with two repositories, the tickets
        start()
        cmd("add-workspace org acme alice")
        wait(lambda s: any(w["name"] == "acme" for w in s["workspaces"]))
        cmd("page projects", "add-project Platform")
        wait(lambda s: s["projects"])
        cmd("board-repository " + BOARD, "add-folder " + code, "find-repositories")
        wait(lambda s: s.get("found"))
        cmd("add-found")
        s = expect("the two repositories are in the project", lambda s: {r["name"] for r in s["projects"][0]["repositories"]} == {"api", "web"} and all(r["ready"] for r in s["projects"][0]["repositories"]))
        check("no terminal: Quit does not ask", s["code"]["tabs"] == [] and s["code"]["quit"] is None)
        cmd("quit")
        check("... it ends at once, as before", kernel32.WaitForSingleObject(pi.hProcess, 10000) == 0)

        projects = json.load(open(os.path.join(data, "projects.json"), encoding="utf8"))
        project = (projects["projects"] if isinstance(projects, dict) else projects)[0]
        repositories = [{"repositoryId": r["id"], "purpose": "change"} for r in project["repositories"]]
        for n, title, approved in [(1, "Fix the date filter", False), (2, "Add an export", True), (3, "Speed up search", True), (4, "Taken by bob", True), (5, "Press the buttons", False), (6, "Press them on GitHub", True)]:
            json.dump({"id": uuid(n), "number": n, "title": title, "description": "Text", "acceptance": ["Works"], "questions": [], "excerpt": f"EXCERPT-{n}", "status": "todo", "workspace": project["workspace"],
                       "projectId": project["id"], "repositories": repositories, "meetingId": MEETING, "meetingTitle": "Weekly", "createdAt": 1764234000000, "updatedAt": 1764234000000, "revision": 1,
                       "approval": {"at": 1, "revision": 1} if approved else None}, open(os.path.join(data, "tickets", uuid(n) + ".json"), "w"))

        # ================= the plan
        start()
        cmd("code-choose 1")
        s = expect("a ticket that is not approved shows that problem with its fix", lambda s: s["page"] == "Code" and setup(s).get("phase") == "Failed" and [p["fix"] for p in setup(s)["problems"]] == ["approve"])
        cmd("code-approve-open 1")
        s = expect("approving it opens the plan of both repositories", lambda s: setup(s).get("phase") == "Ready" and setup(s)["canStart"] and {t["name"] for t in setup(s)["trees"]} == {"api", "web"})
        folder = setup(s)["folder"]
        check("nothing is made yet", not os.path.exists(folder) and s["code"]["sessions"] == [] and status(s, 1) == "TODO" and git(os.path.join(code, "api"), "branch", "--list") == "* main", folder)
        check("the fakes are the only programs it knows", [c["path"] for c in s["code"]["clis"]] == [os.path.join(programs, n + ".exe") for n in ("claude", "codex")] and setup(s)["cli"] == "claude" and setup(s)["shell"] == "cmd", (s["code"]["clis"], setup(s)))

        # ================= a cancel in the middle
        hook, mark = os.path.join(code, "api", ".git", "hooks", "post-checkout"), os.path.join(work, "middle")
        open(hook, "w", newline="\n").write(f"#!/bin/sh\necho x > '{mark.replace(chr(92), '/')}'\nsleep 2\n")
        cmd("code-start")
        end = time.time() + 20
        while not os.path.exists(mark) and time.time() < end:
            time.sleep(0.02)
        cmd("code-cancel")
        s = expect("a cancel in the first repository stops before the second one", lambda s: setup(s).get("phase") == "Failed" and setup(s)["error"] == "The start was cancelled." and setup(s)["left"] == [])
        check("... and leaves no folder, no session, no terminal and the ticket in TODO", not os.path.exists(folder) and s["code"]["sessions"] == [] and tabs(s) == [] and status(s, 1) == "TODO" and cli_starts() == [], s["code"])
        os.remove(hook)

        # ================= the start
        cmd("code-recheck")
        wait(lambda s: setup(s).get("phase") == "Ready")
        cmd("code-excerpt on", "code-start", "code-start", "code-start plan")
        s = expect("the session opens and its ticket moves to IN PROGRESS", lambda s: session_of(s, 1) and status(s, 1) == "IN PROGRESS" and len(tabs(s)) == 1 and not tabs(s)[0]["starting"], 40)
        session = session_of(s, 1)
        check("three starts at once made one session and one terminal", len(s["code"]["sessions"]) == 1 and len(tabs(s)) == 1, s["code"]["sessions"])
        check("both worktrees are there, and TICKET.md with the excerpt the person ticked", all(os.path.exists(os.path.join(t["path"], ".git")) for t in session["trees"]) and len(session["trees"]) == 2 and "EXCERPT-1" in open(os.path.join(session["folder"], "TICKET.md"), encoding="utf8").read())
        end = time.time() + 20
        while not cli_starts() and time.time() < end:
            time.sleep(0.05)
        first = (cli_starts() or [{}])[0]
        check("Claude Code (the fake) runs in the session folder, in a terminal", os.path.normcase(first.get("cwd", "")) == os.path.normcase(session["folder"]) and first.get("cli") == "claude" and first.get("stdin_terminal") and not first.get("refused"), first)
        check("... with its questions on and no text of the ticket in its line", "default" in first.get("args", []) and not any("date filter" in a for a in first.get("args", [])), first.get("args"))
        check("... and no key of the app in its environment", not any(n.upper().startswith(("COMMIT_BIRD_", "AGENT_", "STT_")) for n in first.get("env", [])), first.get("env"))
        s = expect("the CLI is remembered as the author", lambda s: session_of(s, 1)["authorCli"] == "Claude Code")
        cmd("terminal-cursor 1 on")
        expect("with the cursor in its grid the terminal has the keys", lambda s: s["code"]["cursor"] is True)
        cmd("page board")
        expect("... not on another page", lambda s: s["page"] == "Board" and s["code"]["cursor"] is False)
        cmd("page code")
        expect("... and again on this one", lambda s: s["page"] == "Code" and s["code"]["cursor"] is True)

        # ================= the work
        cmd("terminal-text 1 y")
        s = expect("the end of the CLI reads the work: one commit in each repository", lambda s: not tabs(s)[0]["program"] and [t["ahead"] for t in s["code"]["work"]["1"]["trees"]] == [1, 1], 40)
        check("... with the files and their lines", all(t["files"] == [["login.txt", 1, 0]] and t["open"] == [] for t in s["code"]["work"]["1"]["trees"]), s["code"]["work"])
        check("the shell runs on after its CLI", tabs(s)[0]["running"], tabs(s))
        open(os.path.join(session["trees"][0]["path"], "open.txt"), "w").write("x\n")
        cmd("code-refresh 1", "code-no-change 1 web")
        expect("Refresh shows a file that is not committed, and the switch is kept", lambda s: any(t["open"] == ["open.txt"] for t in s["code"]["work"]["1"]["trees"]) and [t["noChange"] for t in session_of(s, 1)["trees"] if t["name"] == "web"] == [True])
        os.remove(os.path.join(session["trees"][0]["path"], "open.txt"))
        cmd("code-no-change 1 web off")

        # ================= more terminals, and a flood
        cmd("code-open-shell 1")
        s = expect("a new terminal is a shell in the same session", lambda s: len(tabs(s)) == 2 and not tabs(s)[1]["starting"] and tabs(s)[1]["kind"] == "Shell" and s["code"]["active"] == 2 and not tabs(s)[1]["program"])
        cmd("terminal-text 2 echo here> here.txt")
        end = time.time() + 15
        while not os.path.exists(os.path.join(session["folder"], "here.txt")) and time.time() < end:
            time.sleep(0.05)
        check("... it works in the session folder", os.path.exists(os.path.join(session["folder"], "here.txt")))
        # The view the page shows, made from the store.
        cmd("trial tab")
        seen = lambda s: "".join(s["trial"]["grids"][0]["rows"])
        expect("the view of the open terminal shows its screen", lambda s: s["trial"]["grids"][0]["shown"] and "here.txt" in seen(s))
        cmd("terminal-text 2 echo drawn-by-output")
        expect("output draws it", lambda s: seen(s).count("drawn-by-output") == 2)
        cmd("trial focus 0")
        expect("it tells the store that it has the keyboard", lambda s: s["code"]["cursor"] is True)
        open(os.path.join(work, "none.json"), "w").write("[]")
        cmd("trial grids " + os.path.join(work, "none.json"))
        expect("... and that it has not when it is gone", lambda s: s["trial"]["grids"] == [] and s["code"]["cursor"] is False)
        cmd("code-next-tab")
        expect("the next tab goes round", lambda s: s["code"]["active"] == 1)
        cmd("code-cli codex", "code-open-cli 1 plan")
        s = expect("Codex opens as a third terminal, and both are the authors", lambda s: len(tabs(s)) == 3 and not tabs(s)[2]["starting"] and session_of(s, 1)["authorCli"] == "Claude Code, Codex" and len(cli_starts()) == 2, 30)
        check("... to plan it may only read", "read-only" in cli_starts()[1]["args"], cli_starts()[1]["args"])
        # Waits until titles, reads and the look at the processes are done.
        quiet = None
        for _ in range(40):
            before = state()["code"]["storeNotified"]
            time.sleep(1.5)
            quiet = state()["code"]
            if quiet["storeNotified"] == before:
                break
        cmd("terminal-text 3 y")
        s = wait(lambda s: tabs(s)[2]["generation"] > quiet["tabs"][2]["generation"] + 30, 30)
        middle = s["code"]
        time.sleep(3)
        after = state()["code"]
        check("a flood draws its terminal again and again", middle["tabs"][2]["generation"] > quiet["tabs"][2]["generation"] + 30 and after["outputs"] > quiet["outputs"] + 30, (quiet["outputs"], after["outputs"]))
        check("... and not one notification of the store", after["storeNotified"] == quiet["storeNotified"], (quiet["storeNotified"], middle["storeNotified"], after["storeNotified"]))

        # ================= closing a tab
        cmd("code-close-tab 3")
        s = expect("closing a tab with a program asks first", lambda s: s["code"]["closeTab"] == 3 and "is still running" in s["code"]["closeTabText"])
        cmd("code-dismiss")
        expect("Keep open keeps it", lambda s: s["code"]["closeTab"] is None and len(tabs(s)) == 3 and tabs(s)[2]["running"])
        before = open_handles(descendants(pi.dwProcessId))
        codex = open_handles([e["pid"] for e in cli_starts()[1:]])
        cmd("code-close-tab 3", "code-close-tab 3 confirmed")
        expect("closing it for sure takes it away", lambda s: len(tabs(s)) == 2)
        check("... and its CLI ends", still_running(codex, 10) == [], codex)
        check("the other terminals run on", len(still_running(before, 0.2)) >= 2 and all(t["running"] for t in tabs(state())))
        cmd("code-close-tab 2")
        s = expect("a shell without a program closes without a question", lambda s: len(tabs(s)) == 1 and s["code"]["closeTab"] is None)
        wait(settled)

        # ================= Meeting focus
        cmd("code-open-cli 1", "code-open-shell 1")
        s = expect("a CLI and a shell are open again", lambda s: len(tabs(s)) == 3 and all(not t["starting"] for t in tabs(s)) and tabs(s)[1]["program"] and len(cli_starts()) == 3, 30)
        wait(settled)
        cmd("focus")
        s = expect("Meeting focus leaves the Code page", lambda s: s["focusActive"] and s["page"] != "Code" and s["code"]["cursor"] is False)
        shells = len(tabs(s))
        cmd("code-open-shell 1", "code-refresh 1", "code-start")
        expect("nothing starts during it, and that is held", lambda s: len(tabs(s)) == shells and any("Code sessions wait until it ends" in m for m in s["heldMessages"]))
        commands_done()
        reads = state()["code"]["work"]["1"]["at"]
        notified = state()["code"]["storeNotified"]
        # The shell writes a lot, the CLI ends, then the shell ends as well.
        cmd("terminal-text 3 for /l %i in (1,1,3000) do @echo line %i", "terminal-text 2 /exit")
        wait(lambda s: not tabs(s)[1]["program"], 30)
        cmd("terminal-text 3 exit")
        s = expect("the programs go on and end", lambda s: not tabs(s)[2]["running"] and not tabs(s)[1]["program"], 60)
        commands_done()
        s = state()
        check("... without a draw, a read or a message", s["code"]["storeNotified"] == notified and s["code"]["work"]["1"]["at"] == reads and "ended" not in notice(s), (notified, s["code"]["storeNotified"], notice(s)))
        cmd("leave-focus")
        s = expect("after it there is one message with all of it", lambda s: not s["focusActive"] and notice(s).startswith("While Meeting focus was on:") and "2 terminals ended." in notice(s) and s["heldMessages"] == [])
        expect("... and the work is read", lambda s: s["code"]["work"]["1"]["at"] > reads and settled(s))
        cmd("page code", "code-restart-tab 3")
        expect("a shell that ended is started again in its tab", lambda s: len(tabs(s)) == 3 and tabs(s)[2]["running"] and not tabs(s)[2]["starting"] and tabs(s)[2]["exit"] is None)

        # ================= shared tickets
        for n in (2, 3, 4):
            cmd(f"publish {n}")
            wait(lambda s: s["shared"]["publish"] and s["shared"]["publish"]["check"] and not s["github"]["work"])
            cmd("publish-confirm")
            wait(lambda s: any(t["number"] == n for t in s["shared"]["tickets"]) and not s["github"]["work"], 30)
        shared = {t["number"]: t for t in state()["shared"]["tickets"]}
        check("tickets 2 to 4 are shared", sorted(shared) == [2, 3, 4], (notice(state()), shared))

        def issue(n):
            return next(i for i in read_gh()["repos"][BOARD]["issues"] if i["number"] == shared[n]["issue"])

        # Another call runs while the session is made: the move waits for it.
        cmd("code-choose 2")
        expect("ticket 2 has a plan", lambda s: setup(s).get("ticket") == 2 and setup(s)["phase"] == "Ready", 30)
        wait(settled)
        for _ in range(3):
            fault(method="GET", path=f"repos/{BOARD}/issues", phase="before", kind="slow")
        count = len(lines(gh_log))
        cmd("refresh-board")
        wait(lambda s: s["github"]["work"])
        cmd("code-start")
        s = wait(lambda s: s["code"]["moves"].get("2") == "Waiting", 30)
        check("the move of a shared ticket waits for the call that runs", s["code"]["moves"].get("2") == "Waiting" and session_of(s, 2) and s["github"]["work"] == "board" and "Wait for" not in notice(s), (s["code"]["moves"], s["github"]["work"], notice(s)))
        s = expect("... and follows by itself, with its owner", lambda s: status(s, 2) == "IN PROGRESS" and s["code"]["moves"] == {} and next(t for t in s["shared"]["tickets"] if t["number"] == 2)["owner"] == "alice", 60)
        check("GitHub got it once", issue(2)["assignees"] == ["alice"] and "commit-bird: in progress" in issue(2)["labels"] and len(patches(count)) == 1, (issue(2), len(patches(count))))

        content = read_gh()
        content["faults"] = []
        write_gh(content)
        fault(method="PATCH", path=f"repos/{BOARD}/issues/{shared[3]['issue']}", phase="before", kind="http500")
        cmd("code-choose 3")
        wait(lambda s: setup(s).get("ticket") == 3 and setup(s)["phase"] == "Ready", 30)
        cmd("code-start")
        s = expect("a move that fails leaves the session open and says so", lambda s: s["code"]["moves"].get("3", "").startswith("Failed") and session_of(s, 3) and status(s, 3) == "TODO" and notice(s).startswith("The code session of ticket 3 is open, but the ticket did not move."), 60)
        check("... with its terminal", any(t["session"] == session_of(s, 3)["id"] for t in tabs(s)) and os.path.exists(session_of(s, 3)["folder"]), tabs(s))
        check("... and GitHub has the old state", issue(3)["assignees"] == [] and "commit-bird: todo" in issue(3)["labels"], issue(3))
        cmd("code-retry-move 3")
        expect("trying again moves it", lambda s: status(s, 3) == "IN PROGRESS" and s["code"]["moves"] == {}, 30)

        content = read_gh()
        next(i for i in content["repos"][BOARD]["issues"] if i["number"] == shared[4]["issue"])["assignees"] = ["bob"]
        write_gh(content)
        cmd("code-choose 4")
        wait(lambda s: setup(s).get("ticket") == 4 and setup(s)["phase"] == "Ready", 30)
        cmd("code-start")
        s = expect("a ticket that bob has is not taken from him, and the session stays", lambda s: "bob already has this ticket" in s["code"]["moves"].get("4", "") and session_of(s, 4) and s["shared"]["assignedTo"].get("4") == "bob", 60)
        check("... GitHub still says bob", issue(4)["assignees"] == ["bob"], issue(4))

        # ================= closing a session
        wait(settled)
        cmd("code-ask-close 1")
        s = expect("closing shows what stays: the commits are not pushed", lambda s: s["code"]["close"] and not s["code"]["close"]["checking"] and all(t["check"]["state"] == "stays" and "not pushed" in t["check"]["reason"] for t in s["code"]["close"]["trees"]) and not s["code"]["close"]["canClose"])
        cmd("code-close-session 1", "code-dismiss")
        expect("... and nothing is removed", lambda s: session_of(s, 1) and s["code"]["close"] is None and all(os.path.exists(t["path"]) for t in session["trees"]) and any(t["session"] == session["id"] for t in tabs(s)))
        for tree in session["trees"]:
            git(tree["path"], "push", "-q", "origin", "HEAD")
        os.remove(os.path.join(session["folder"], "here.txt"))
        cmd("code-ask-close 1")
        wait(lambda s: s["code"]["close"] and s["code"]["close"]["canClose"])
        cmd("code-close-session 1")
        s = expect("pushed work can go: the folders are removed and the terminals ended", lambda s: not session_of(s, 1) and not os.path.exists(session["folder"]) and not any(t["session"] == session["id"] for t in tabs(s)), 40)
        check("... it says that the branches stay", notice(s) == "The code session of ticket 1 is closed. Its branches stay.", notice(s))
        check("... and they do", all(t["branch"] in git(os.path.join(code, t["name"]), "branch", "--list") for t in session["trees"]))

        # ================= quitting
        s = wait(lambda s: settled(s) and sum(t["program"] for t in tabs(s)) == 3, 20)
        count = sum(t["program"] for t in tabs(s))
        cmd("quit")
        s = expect("Quit asks when programs run", lambda s: s["code"]["quit"] == count and s["code"]["quitLines"][0] == f"{count} terminals are still running.")
        cmd("quit", "quit")
        commands_done()
        s = state()
        check("a second Quit neither ends the app nor asks twice", alive() and s["code"]["quit"] == count, s["code"]["quit"])
        cmd("code-quit no")
        s = expect("Keep open: everything runs on", lambda s: s["code"]["quit"] is None and sum(t["running"] for t in tabs(s)) == len(tabs(s)))
        # With a meeting running the question is the only thing that changes.
        def meeting(s):
            return tuple(s[k] for k in ("status", "overlayVisible", "overlayShown", "overlayRect", "opacity", "listening", "session", "focusActive"))
        cmd("capture")
        s = expect("a meeting starts while programs run in terminals", lambda s: s["listening"] and s["focusActive"] and s["status"] == "Recording")
        # The overlay takes its size for "Listening" a moment after the start: compare from then on.
        running, since = meeting(s), time.time()
        while time.time() - since < 1.5:
            time.sleep(0.1)
            if meeting(state()) != running:
                running, since = meeting(state()), time.time()
        cmd("quit")
        s = expect("Quit during a meeting asks as well and says that the meeting ends", lambda s: s["code"]["quit"] == count and len(s["code"]["quitLines"]) == 3 and s["code"]["quitLines"][2].startswith("The meeting ends too."))
        check("... the overlay and the listening are untouched", meeting(s) == running, (running, meeting(s)))
        cmd("code-quit no")
        s = expect("Keep open: the meeting goes on", lambda s: s["code"]["quit"] is None)
        check("... as it was", meeting(s) == running, (running, meeting(s)))
        cmd("end")
        wait(lambda s: not s["session"] and not s["busy"] and not s["focusActive"], 20)
        s = wait(settled)
        check("after the meeting every terminal still runs", sum(t["running"] for t in tabs(s)) == len(tabs(s)) and sum(t["program"] for t in tabs(s)) == count, tabs(s))
        family = descendants(pi.dwProcessId)
        handles = open_handles(family)
        check("the app has shells, consoles and CLIs", sum(n.lower() == "claude.exe" or n.lower() == "codex.exe" for n in family.values()) == count and any(n.lower() == "cmd.exe" for n in family.values()), family)
        cmd("quit")
        wait(lambda s: s["code"]["quit"])
        cmd("code-quit yes")
        check("Quit ends the app", kernel32.WaitForSingleObject(pi.hProcess, 10000) == 0)
        left = still_running(handles, 5)
        check("no process of the app stays", left == [], [(pid, family[pid]) for pid in left])

        # Restoring tabs must never launch processes or repeat a CLI task. Close
        # the restored placeholders before testing creation from an empty tab list.
        previous = [(t["session"], t["kind"]) for t in tabs(s)]
        s = start()
        check("quit restores tab order and tools without running them",
              previous and [(t["session"], t["kind"]) for t in tabs(s)] == previous
              and all(not t["running"] and not t["starting"] and not t["program"] for t in tabs(s)), tabs(s))
        for i in reversed(range(len(tabs(s)))):
            cmd(f"code-close-tab {i+1}")
        expect("stopped tabs close without any prompt", lambda s: not tabs(s) and "dialog" not in s["probes"])

        # ================= the same with the buttons of the page
        user32.SetWindowPos(main_window(), None, 0, 0, 940, 620, 0x2 | 0x4 | 0x10)
        cmd("code-choose 5")
        wait(lambda s: setup(s).get("phase") == "Failed")
        press("codeFix0")
        s = expect("Approve on the page approves the ticket and opens its plan", lambda s: setup(s).get("ticket") == 5 and setup(s)["phase"] == "Ready" and setup(s)["canStart"], 30)
        s = expect("both ways to start are on the page without scrolling at 940 x 620", lambda s: all(n in s["probes"] for n in ("codeStartPlan", "codeStartWork")))
        check("... inside the window", all(s["probes"][n][1] + s["probes"][n][3] <= 620 and s["probes"][n][0] + s["probes"][n][2] <= 940 for n in ("codeStartPlan", "codeStartWork")), s["probes"])
        check("... and the choices are above that bar", all(s["probes"][n][1] + s["probes"][n][3] < s["probes"]["codeStartWork"][1] - 8 for n in ("codeCli", "codeShell", "codeExcerpt")), s["probes"])
        check("... as high as other buttons", all(30 <= s["probes"][n][3] <= 32 for n in ("codeStartPlan", "codeStartWork")), s["probes"])
        user32.SetWindowPos(main_window(), None, 0, 0, 1280, 800, 0x2 | 0x4 | 0x10)
        expect("the ticket stands in the sidebar before it is started", lambda s: "codeSession5" in s["probes"] and not session_of(s, 5))
        cmd("page board")
        expect("... and not any more when its page is left", lambda s: s["page"] == "Board" and "codeSession5" not in s["probes"] and "codeSession2" in s["probes"])
        cmd("code-choose 5")
        expect("... and again with its page", lambda s: "codeSession5" in s["probes"] and setup(s).get("ticket") == 5 and setup(s)["phase"] == "Ready" and setup(s)["canStart"], 30)

        # ---- Check again
        away = os.path.join(code, "web-away")
        os.rename(os.path.join(code, "web"), away)
        press("codeRecheck")
        expect("Check again finds that a repository is gone", lambda s: setup(s)["phase"] == "Failed" and not setup(s)["canStart"])
        os.rename(away, os.path.join(code, "web"))
        press("codeRecheck")
        expect("... and that it is back", lambda s: setup(s)["phase"] == "Ready" and setup(s)["canStart"], 30)

        # ---- the menu of the shells
        press("codeShell")
        press("menu-powershell")
        expect("the shell is chosen in its menu", lambda s: setup(s)["shell"] == "powershell")
        press("codeShell")
        press("menu-cmd")
        expect("... and changed back", lambda s: setup(s)["shell"] == "cmd")

        # ---- Cancel during the start, a start that fails, and both ways to try again
        folder, count = setup(state())["folder"], len(cli_starts())
        nothing = lambda s: not os.path.exists(folder) and not session_of(s, 5) and tabs(s) == [] and status(s, 5) == "TODO" and len(cli_starts()) == count
        os.remove(mark)
        open(hook, "w", newline="\n").write(f"#!/bin/sh\necho x > '{mark.replace(chr(92), '/')}'\nsleep 10\n")
        press("codeStartWork")
        end = time.time() + 20
        while not os.path.exists(mark) and time.time() < end:
            time.sleep(0.02)
        s = expect("while the folders are made there is only Cancel", lambda s: "codeCancel" in s["probes"] and "codeStartWork" not in s["probes"] and "codeStartPlan" not in s["probes"])
        cmd("page board")
        expect("... the sidebar keeps the ticket on other pages", lambda s: s["page"] == "Board" and "codeSession5" in s["probes"])
        press("codeSession5")
        expect("... and leads back to it", lambda s: s["page"] == "Code" and "codeCancel" in s["probes"])
        press("codeCancel")
        s = expect("Cancel stops the start", lambda s: setup(s).get("phase") == "Failed" and setup(s)["error"] == "The start was cancelled." and setup(s)["left"] == [], 30)
        check("... and leaves nothing behind", nothing(s), s["code"])
        open(hook, "w", newline="\n").write("#!/bin/sh\necho broken hook >&2\nexit 1\n")
        press("codeCheckAgain")
        expect("Check again under the error makes a new plan", lambda s: setup(s)["phase"] == "Ready" and not setup(s)["error"], 30)
        press("codeStartWork")
        s = expect("a start that fails says so on the page", lambda s: setup(s).get("phase") == "Failed" and setup(s)["error"] and "codeCheckAgain" in s["probes"], 30)
        left = setup(s)["left"]
        check("... with the folder that git left, and nothing else was made", left == [os.path.join(folder, "api")] and left[0] in setup(s)["error"] and not session_of(s, 5) and tabs(s) == [] and status(s, 5) == "TODO" and len(cli_starts()) == count, (s["code"], setup(s)))
        os.remove(hook)
        press("codeCheckAgain")
        expect("... trying again asks to delete it first", lambda s: setup(s)["phase"] == "Failed" and [p["fix"] for p in setup(s)["problems"]] == ["none"] and "exists already" in setup(s)["problems"][0]["text"], 30)
        # The person does what the page says. Only the folder of this run.
        shutil.rmtree(folder, onerror=lambda remove, path, _: (os.chmod(path, 0o700), remove(path)))
        press("codeFix0")
        expect("... and then has a plan again", lambda s: setup(s)["phase"] == "Ready" and setup(s)["canStart"], 30)
        press("codeCli")
        press("menu-codex")
        expect("the AI tool is chosen in its menu", lambda s: setup(s)["cli"] == "codex")
        press("codeExcerpt")
        expect("the switch takes the excerpt along", lambda s: setup(s)["excerpt"] is True)
        count = len(cli_starts())
        usual = open(cli_scenario, encoding="utf8").read()
        # This one start prints nothing for a while.
        json.dump({"runs": [{"steps": [{"wait_ms": 5000}, {"print": "Ready\n"}, {"echo_lines": True}]}]}, open(cli_scenario, "w", encoding="utf8"))
        press("codeStartPlan")
        s = expect("Create a plan opens the session with the tool in it", lambda s: session_of(s, 5) and len(tabs(s)) == 1 and not tabs(s)[0]["starting"] and "codeTerminal" in s["probes"], 40)
        session = session_of(s, 5)
        end = time.time() + 20
        while len(cli_starts()) == count and time.time() < end:
            time.sleep(0.05)
        expect("... which says that the tool starts, as long as it printed nothing", lambda s: tabs(s)[0]["name"] == "Codex" and "terminalWaits" in s["probes"], 4)
        open(cli_scenario, "w", encoding="utf8").write(usual)
        check("... for a plan: it may only read", len(cli_starts()) == count + 1 and cli_starts()[-1]["cli"] == "codex" and "read-only" in cli_starts()[-1]["args"], cli_starts()[-1:])
        check("... in the folder of the ticket", os.path.normcase(cli_starts()[-1]["cwd"]) == os.path.normcase(session["folder"]), cli_starts()[-1:])
        expect("... and the ticket is IN PROGRESS", lambda s: status(s, 5) == "IN PROGRESS")
        expect("... the terminal has the keyboard", lambda s: s["code"]["cursor"] is True)
        expect("... and the column with the changes is beside it", lambda s: "codeChanges" in s["probes"])

        press("codeAdd")
        press("menuNewTerminal")
        s = expect("New terminal in the menu opens a shell", lambda s: len(tabs(s)) == 2 and not tabs(s)[1]["starting"] and tabs(s)[1]["kind"] == "Shell" and s["code"]["active"] == 2)
        press("codeTab1")
        expect("a tab is opened with a press", lambda s: s["code"]["active"] == 1)
        wait(lambda s: tabs(s)[0]["program"])
        expect("... and it does not say any more that it starts once it printed", lambda s: "terminalWaits" not in s["probes"] and "codeTerminal" in s["probes"], 15)
        press("codeTab1-close")
        expect("its cross asks while a program runs", lambda s: s["code"]["closeTab"] == 1 and "codeCloseTabNow" in s["probes"])
        press("dialogCancel")
        expect("Keep open keeps it", lambda s: s["code"]["closeTab"] is None and len(tabs(s)) == 2 and gone("codeCloseTabNow")(s))
        press("codeTab2")
        expect("the second tab is open", lambda s: s["code"]["active"] == 2)

        # Output in two tabs, the one on the page and the one behind it.
        press("codeAdd")
        press("menuNewTerminal")
        expect("a third terminal", lambda s: len(tabs(s)) == 3 and not tabs(s)[2]["starting"])
        wait(settled)
        writer, stop = os.path.join(work, "writer.py"), os.path.join(work, "stop")
        open(writer, "w").write("import itertools, os, sys\nfor n in itertools.count():\n    print(sys.argv[1], n, 'x' * (n % 60))\n    if n % 500 == 0 and os.path.exists(sys.argv[2]):\n        break\n")
        cmd(*(f'terminal-text {n} "{sys.executable}" "{writer}" {n} "{stop}"' for n in (2, 3)))
        wait(lambda s: all(t["program"] and t["generation"] > 100 for t in tabs(s)[1:]), 20)
        # The titles of the tabs change once, when the program starts, and a message on the page
        # fades after nine seconds. The count begins when nothing was built for ten.
        a, still, end = state(), 0, time.time() + 60
        while still < 20 and time.time() < end:
            time.sleep(0.5)
            b = state()
            still = still + 1 if b["renders"]["workspace"] == a["renders"]["workspace"] else 0
            a = b
        time.sleep(10)
        b = state()
        open(stop, "w").close()
        drawn = [y["generation"] - x["generation"] for x, y in zip(tabs(a), tabs(b))]
        built = {k: b["renders"][k] - a["renders"][k] for k in a["renders"]}
        print(f"ten seconds of output in two tabs: builds {built}, pictures of the terminals {drawn}", flush=True)
        check("ten seconds of output in two tabs", min(drawn[1:]) > 100 and b["code"]["outputs"] > a["code"]["outputs"] + 100 and "codeTerminal" in b["probes"], (drawn, a["code"]["outputs"], b["code"]["outputs"]))
        check("... build the workspace 0 times and the sidebar 0 times", built["workspace"] == 0 and built["shell"] == 0, (built, b["code"]["storeNotified"] - a["code"]["storeNotified"], [t["title"] for t in tabs(a) + tabs(b)]))
        check("... while the terminal is drawn", built["terminal"] > 30, built)
        wait(lambda s: not any(t["program"] for t in tabs(s)[1:]), 20)
        # Title updates must not displace the next terminal or either close button.
        places = []
        for title in ("x", "a much longer title than the tab has room for"):
            # Windows may prepend its own privilege indicator to a shell title.
            # Keep checking the full title and never remove the indicator in the app.
            expected = {title}
            if ctypes.windll.shell32.IsUserAnAdmin():
                expected.add("Administrator: " + title)
            cmd(f"terminal-text 2 title {title}")
            wait(lambda s: tabs(s)[1]["title"] in expected)
            time.sleep(0.6)
            s = state()
            places.append([s["probes"][name] for name in ("codeTab2", "codeTab2-close", "codeTab3", "codeTab3-close", "codeAdd")])
            actual = tabs(s)[1]["title"]
            prefix = " (elevated shell)" if actual == "Administrator: " + title else ""
            check(f"the second tab has the title {title[:6]}{prefix}", actual in expected, actual)
        check("title changes keep tabs, close targets and Add in place", places[0] == places[1], places)
        for tab, button in (places[0][:2], places[0][2:4]):
            check("close stays at the right edge", tab[2] == 196 and 0 <= tab[0] + tab[2] - button[0] - button[2] <= 5, (tab, button))
        # A loop of cmd gives its window a new title with every line. Tabs follow twice a second.
        cmd("terminal-text 2 for /l %i in (1,1,9000000) do @title %i")
        wait(lambda s: tabs(s)[1]["title"].split()[-1].isdigit())
        a = state()["renders"]["workspace"]
        time.sleep(4)
        built = state()["renders"]["workspace"] - a
        check("a title that changes all the time builds the page at most twice a second", 1 <= built <= 9, built)
        press("codeTab3-close")
        press("codeTab2", 2)
        expect("a cross and a middle click close shells without a program at once", lambda s: len(tabs(s)) == 1 and s["code"]["closeTab"] is None)

        # ---- what the work changed
        tree = session["trees"][0]
        s = expect("without work every repository has the switch", lambda s: "codeNoChange0" in s["probes"] and "codeNoChange1" in s["probes"])
        bottom = {n: s["probes"][n][1] + s["probes"][n][3] for n in ("codeTerminal", "codeCreatePull", "userPanel")}
        # The sidebar toolbar is flush with the bottom of the window. The
        # Code page reserves the 8 px content inset plus a 1 px divider.
        check("the terminal and Create pull request end on one edge",
              abs(bottom["codeTerminal"] - bottom["codeCreatePull"]) <= 1, bottom)
        check("the Code page keeps its bottom inset above the docked toolbar edge",
              abs(bottom["userPanel"] - bottom["codeTerminal"] - 9) <= 1, bottom)
        press("codeCreatePull")
        time.sleep(0.5)
        check("without commits Create pull request is off", state()["pulls"]["create"] is None and "dialog" not in state()["probes"], state()["pulls"]["create"])
        open(os.path.join(tree["path"], "a.txt"), "w").write("one\ntwo\n")
        git(tree["path"], "commit", "-q", "-am", "Second line")
        open(os.path.join(tree["path"], "open.txt"), "w").write("x\n")
        press("codeRefresh")
        expect("Refresh reads the commit and the open file", lambda s: s["code"]["work"]["5"]["trees"][0]["files"] == [["a.txt", 1, 0]] and s["code"]["work"]["5"]["trees"][0]["open"] == ["open.txt"])
        expect("... and takes the switch of this repository away", lambda s: "codeNoChange0" not in s["probes"] and "codeNoChange1" in s["probes"])
        # The closed tabs read the work again when their programs are gone, whenever that is. From
        # here on such a read finds what is on the page, so that no row moves away from a press.
        os.remove(os.path.join(tree["path"], "open.txt"))
        press("codeRefresh")
        expect("Refresh also sees that a file is gone", lambda s: s["code"]["work"]["5"]["trees"][0]["open"] == [])
        press("codeFile0-0")
        expect("a file shows its changes in a dialog", lambda s: "codeDiff" in s["probes"])
        press("dialogCancel")
        expect("... that closes", gone("codeDiff", "dialog"))
        press("codeNoChange1")
        expect("the switch says that a repository needs no change", lambda s: session_of(s, 5)["trees"][1]["noChange"] is True)
        unneeded = lambda s: session_of(s, 5)["trees"][1]["noChange"]
        kept = 0
        for n in range(5):
            press("codeFile0-0")
            wait(lambda s: "codeDiff" in s["probes"])
            press("dialogCancel")
            while "codeDiff" in state()["probes"]:
                time.sleep(0.005)
            hit(state()["probes"]["codeNoChange1"])
            kept += unneeded(wait(lambda s: unneeded(s) is (n % 2 == 1), 3)) is (n % 2 == 1)
        check("a press in the first moment without a dialog counts", kept == 5, kept)
        above = state()["probes"]["codeNoChange1"][1]
        open(os.path.join(tree["path"], "open.txt"), "w").write("x\n")
        press("codeRefresh")
        place = wait(lambda s: s["probes"]["codeNoChange1"][1] > above)["probes"]["codeNoChange1"]

        def read_meanwhile():
            os.remove(os.path.join(tree["path"], "open.txt"))
            cmd("code-refresh 5")
            wait(lambda s: s["code"]["work"]["5"]["trees"][0]["open"] == [])
        hit(place, between=read_meanwhile)
        s = expect("a read that ends during a press does not take it away", lambda s: unneeded(s) is True)
        expect("... and the list follows after it", lambda s: above == s["probes"]["codeNoChange1"][1] < place[1])
        later = os.path.join(session["trees"][1]["path"], "later.txt")
        open(later, "w").write("x\n")
        press("codeRefresh")
        expect("a change that comes later is kept out and the page says so", lambda s: "codeNeedsChange1" in s["probes"] and "codeNoChange1" not in s["probes"] and session_of(s, 5)["trees"][1]["noChange"] is True)
        press("codeNeedsChange1")
        expect("... until Undo takes the repository in again", lambda s: session_of(s, 5)["trees"][1]["noChange"] is False and gone("codeNeedsChange1", "codeNoChange1")(s))
        os.remove(later)
        press("codeRefresh")
        wait(lambda s: "codeNoChange1" in s["probes"])
        press("codeNoChange1")
        wait(lambda s: session_of(s, 5)["trees"][1]["noChange"] is True)
        press("codeCreatePull")
        expect("with a commit Create pull request opens its dialog", lambda s: s["pulls"]["create"] and "dialog" in s["probes"])
        press("dialogCancel")
        expect("... that closes as well", lambda s: s["pulls"]["create"] is None and gone("dialog")(s))
        # ---- more files than the list shows
        for n in range(35):
            open(os.path.join(tree["path"], f"file-{n:02}.txt"), "w").write("x\n")
        git(tree["path"], "add", ".")
        git(tree["path"], "commit", "-q", "-m", "Many files")
        press("codeRefresh")
        expect("a long list shows its first 30 files", lambda s: len(s["code"]["work"]["5"]["trees"][0]["files"]) == 36 and "codeFile0-29" in s["probes"] and "codeFile0-30" not in s["probes"] and "codeAllFiles0" in s["probes"])
        rows = state()["probes"]
        check("... one under the other every 30 px", rows["codeFile0-0"][3] == 30 and rows["codeFile0-1"][1] - rows["codeFile0-0"][1] == 30, rows)
        scroll_changes_to("codeAllFiles0")
        press("codeAllFiles0")
        expect("Show more shows the rest", lambda s: "codeFile0-35" in s["probes"] and "codeAllFiles0" not in s["probes"])
        scroll_changes_to("codeFile0-35")
        press("codeFile0-35")
        expect("... and the last one opens", lambda s: "codeDiff" in s["probes"])
        press("dialogCancel")
        expect("... and closes", gone("codeDiff", "dialog"))
        for _ in range(12):
            x, y, w, h = state()["probes"]["codeChanges"]
            corner = wt.POINT(int(x + w / 2), int(y + h / 2))
            user32.ClientToScreen(main_window(), ctypes.byref(corner))
            user32.PostMessageW(main_window(), 0x020A, 1200 << 16, (corner.y & 0xFFFF) << 16 | (corner.x & 0xFFFF))
        press("codeCopyBranch0")
        expect("the branch is copied", lambda s: "ranch" in notice(s))
        user32.SetWindowPos(main_window(), None, 0, 0, 940, 620, 0x2 | 0x4 | 0x10)
        expect("a narrow window has no room for the column", gone("codeChanges"))
        press("codeShowChanges")
        expect("... its button shows it in place of the terminal", lambda s: "codeChanges" in s["probes"] and "codeTerminal" not in s["probes"])
        press("codeShowChanges")
        expect("... and back", lambda s: "codeTerminal" in s["probes"] and "codeChanges" not in s["probes"])
        user32.SetWindowPos(main_window(), None, 0, 0, 1280, 800, 0x2 | 0x4 | 0x10)

        # ---- a shell that ends by itself
        press("codeAdd")
        press("menuNewTerminal")
        wait(lambda s: len(tabs(s)) == 2 and not tabs(s)[1]["starting"])
        cmd("terminal-text 2 exit")
        expect("a shell that ended says so on the page", lambda s: not tabs(s)[1]["running"] and "codeRestart" in s["probes"])
        press("codeRestart")
        s = expect("Start again starts it in its tab", lambda s: tabs(s)[1]["running"] and not tabs(s)[1]["starting"] and "codeTerminal" in s["probes"] and "codeRestart" not in s["probes"])
        cmd("terminal-text 2 exit")
        wait(lambda s: not tabs(s)[1]["running"])
        press("codeEndedClose")
        expect("... and Close takes it away", lambda s: len(tabs(s)) == 1)

        # ---- a tool and a plan from the menu of the tabs, and the shell of the next terminals
        count = len(cli_starts())
        press("codeAdd")
        press("menuOpen-claude")
        expect("a tool row starts that tool in a new tab", lambda s: len(tabs(s)) == 2 and tabs(s)[1]["kind"].startswith("Cli(Claude") and not tabs(s)[1]["starting"] and len(cli_starts()) == count + 1, 30)
        first = cli_starts()[-1]
        check("... Claude Code to work, in the folder of the ticket", first["cli"] == "claude" and "default" in first["args"] and os.path.normcase(first["cwd"]) == os.path.normcase(session["folder"]), first)
        press("codeAdd")
        check("every installed tool has its own row for a plan", {"menuOpenPlan-claude", "menuOpenPlan-codex"} <= set(wait(lambda s: "menuOpenPlan-codex" in s["probes"])["probes"]), sorted(state()["probes"]))
        press("menuOpenPlan-codex")
        expect("the plan row starts one for a plan", lambda s: len(tabs(s)) == 3 and not tabs(s)[2]["starting"] and len(cli_starts()) == count + 2, 30)
        check("... Codex, which can only read then", cli_starts()[-1]["cli"] == "codex" and "read-only" in cli_starts()[-1]["args"] and "workspace-write" not in cli_starts()[-1]["args"], cli_starts()[-1])
        press("codeAdd")
        press("menuShell-powershell")
        expect("the shell of new terminals is chosen in that menu", lambda s: session_of(s, 5)["shell"] == "powershell" and len(tabs(s)) == 3)
        press("codeAdd")
        press("menuShell-cmd")
        expect("... and changed back", lambda s: session_of(s, 5)["shell"] == "cmd")
        for n in (3, 2):
            wait(lambda s: tabs(s)[n - 1]["program"])
            press(f"codeTab{n}-close")
            press("codeCloseTabNow")
            expect(f"Close terminal ends tab {n} with its program", lambda s: len(tabs(s)) == n - 1 and gone("dialog")(s))
        press("codeSessionMenu")
        press("menuCopyFolder")
        expect("the folder is copied", lambda s: "older" in notice(s) and "copied" in notice(s))

        # ---- closing the session
        press("codeSessionMenu")
        press("menuCloseSession")
        s = expect("Close session shows what stays", lambda s: s["code"]["close"] and not s["code"]["close"]["checking"] and s["code"]["close"]["trees"][0]["check"]["state"] == "stays" and "codeCloseSessionNow" in s["probes"])
        check("... and that a program runs", s["code"]["close"]["running"] == 1, s["code"]["close"])
        press("dialogCancel")
        expect("... Keep open changes nothing", lambda s: s["code"]["close"] is None and session_of(s, 5) and len(tabs(s)) == 1)
        git(tree["path"], "push", "-q", "origin", "HEAD")
        press("codeSessionMenu")
        press("menuCloseSession")
        wait(lambda s: s["code"]["close"] and s["code"]["close"]["canClose"])
        press("codeCloseSessionNow")
        expect("pushed work is closed with the button", lambda s: not session_of(s, 5) and tabs(s) == [] and not os.path.exists(session["folder"]) and gone("dialog")(s), 40)

        # ---- Start working on a shared ticket, with a GitHub that does not answer the move
        cmd("publish 6")
        wait(lambda s: s["shared"]["publish"] and s["shared"]["publish"]["check"] and not s["github"]["work"])
        cmd("publish-confirm")
        s = wait(lambda s: any(t["number"] == 6 for t in s["shared"]["tickets"]) and not s["github"]["work"], 30)
        shared[6] = next(t for t in s["shared"]["tickets"] if t["number"] == 6)
        fault(method="PATCH", path=f"repos/{BOARD}/issues/{shared[6]['issue']}", phase="before", kind="http500")
        cmd("code-choose 6")
        wait(lambda s: setup(s).get("ticket") == 6 and setup(s)["phase"] == "Ready", 30)
        press("codeCli")
        press("menu-claude")
        wait(lambda s: setup(s)["cli"] == "claude")
        count = len(cli_starts())
        press("codeStartWork")
        s = expect("Start working opens the session with the tool in it", lambda s: session_of(s, 6) and len(tabs(s)) == 1 and not tabs(s)[0]["starting"] and len(cli_starts()) == count + 1, 40)
        session, first = session_of(s, 6), cli_starts()[-1]
        check("... Claude Code to work, in the folder of the ticket", first["cli"] == "claude" and "default" in first["args"] and "plan" not in first["args"] and os.path.normcase(first["cwd"]) == os.path.normcase(session["folder"]), first)
        expect("the page says that the ticket did not move", lambda s: s["code"]["moves"].get("6", "").startswith("Failed") and status(s, 6) == "TODO" and "codeRetryMove" in s["probes"], 60)
        press("codeRetryMove")
        expect("Try again moves it to IN PROGRESS", lambda s: status(s, 6) == "IN PROGRESS" and s["code"]["moves"] == {} and "codeRetryMove" not in s["probes"], 30)
        check("... on GitHub too", issue(6)["assignees"] == ["alice"] and "commit-bird: in progress" in issue(6)["labels"], issue(6))
        press("codeSessionMenu")
        press("menuCloseSession")
        wait(lambda s: s["code"]["close"] and s["code"]["close"]["canClose"])
        press("codeCloseSessionNow")
        expect("its session is closed again", lambda s: not session_of(s, 6) and tabs(s) == [] and gone("dialog")(s), 40)

        # ---- the sidebar, a session without a terminal, and Quit
        s = state()
        owner, original = s["activeWorkspace"], session_of(s, 2)["id"]
        before = len(cli_starts())
        cmd("workspace personal")
        expect("a saved session stays reachable from another board", lambda s:
               s["activeWorkspace"] == "personal" and "codeSession2" in s["probes"]
               and not s["code"]["ticket"] and not tabs(s))
        press("codeSession2")
        s = expect("the sidebar restores the original account and ticket session", lambda s:
                   s["activeWorkspace"] == owner and s["code"]["ticket"] == 2 and "codeOpenShell" in s["probes"])
        check("revisiting the ticket does not launch a CLI or terminal",
              session_of(s, 2)["id"] == original and not tabs(s) and len(cli_starts()) == before)
        press("codeOpenCli")
        expect("... which offers to start the AI tool", lambda s: len(tabs(s)) == 1 and tabs(s)[0]["program"] and not tabs(s)[0]["starting"], 30)
        cmd("page board", "quit")
        expect("Quit asks on every page", lambda s: s["page"] == "Board" and s["code"]["quit"] == 1 and "codeQuitNow" in s["probes"])
        press("dialogCancel")
        expect("... Keep open goes on", lambda s: s["code"]["quit"] is None and tabs(s)[0]["running"])
        handles = open_handles(descendants(pi.dwProcessId))
        cmd("quit")
        press("codeQuitNow")
        check("... and Quit ends the app", kernel32.WaitForSingleObject(pi.hProcess, 10000) == 0)
        check("... with all its processes", still_running(handles, 5) == [])

        # ================= after a restart, and a Windows shutdown
        s = start()
        check("the sessions and last stopped tab are there again", {x["ticket"] for x in s["code"]["sessions"] if not x["closed"]} == {2, 3, 4}
              and len(tabs(s)) == 1 and not tabs(s)[0]["running"] and tabs(s)[0]["session"] == session_of(s, 2)["id"], s["code"]["sessions"])
        cmd("code-choose 2")
        expect("a ticket with a session opens it instead of a plan", lambda s: s["code"]["ticket"] == 2 and s["code"]["setup"] is None and s["page"] == "Code")
        cmd("code-restart-tab 1")
        expect("a terminal opens in it", lambda s: len(tabs(s)) == 1 and tabs(s)[0]["program"] and not tabs(s)[0]["starting"])
        end, starts = time.time() + 20, len(cli_starts())
        while not any(n.lower() in ("claude.exe", "codex.exe") for n in descendants(pi.dwProcessId).values()) and time.time() < end:
            time.sleep(0.05)
        family = descendants(pi.dwProcessId)
        handles = open_handles(family)
        found = windows("Zed::PlatformWindow")
        answer = ctypes.c_size_t(0)
        if found:
            # What Windows sends when the person signs out. Only to the window of this app.
            user32.SendMessageTimeoutW(found[0], 0x0011, 0, 0, 2, 5000, ctypes.byref(answer))
            check("the app lets Windows shut down", answer.value == 1, answer.value)
            user32.SendMessageTimeoutW(found[0], 0x0016, 1, 0, 2, 5000, ctypes.byref(answer))
        check("a Windows shutdown ends the app without a question", bool(found) and kernel32.WaitForSingleObject(pi.hProcess, 10000) == 0 and state()["code"]["quit"] is None, (found, state()["code"]["quit"]))
        left = still_running(handles, 5)
        check("... and no process stays either", any(n.lower() in ("claude.exe", "codex.exe") for n in family.values()) and left == [], [(pid, family[pid]) for pid in left])
        check("no CLI was started with a switched off question", not any(e.get("refused") for e in cli_starts()), cli_starts())
    finally:
        if pi.hProcess and alive():
            kernel32.TerminateProcess(pi.hProcess, 0)
        mock_proc.kill()
        user32.CloseDesktop(desktop)
    failed = results.count(False)
    print(f"\n{results.count(True)} passed, {failed} failed")
    sys.exit(1 if failed else 0)


main()
