"""Runs the app on a hidden Windows desktop and checks the GitHub workspaces of the workbench
(step 2, part B): Connect, two accounts, workspaces, repositories with roles, switching, board
and Ask AI isolation, the cancel of a slow call by Meeting focus, restart, and that no token is
stored anywhere.

The real `gh` is never started: the app is given the fake (commit-bird-fake-gh) through COMMIT_BIRD_GH,
and with COMMIT_BIRD_DATA_DIR set nothing else can be used. Same rules as hidden_desktop.py: nothing
appears on the screen, the real mouse and keyboard are never touched (posted window messages and
the automation file only), and the only network address is the mock server on its own free port.
One check records the system audio for a few seconds (no microphone) and sends it to the mock only.
usage: python hidden_desktop_github.py <app.exe> <mock.exe> <workdir>
(commit-bird-fake-gh.exe must be next to mock.exe)
"""
import ctypes, ctypes.wintypes as wt, json, os, shutil, socket, subprocess, sys, threading, time, urllib.request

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
DESKTOP = f"commit-bird-hidden-github-{os.getpid()}"
MEETINGS = ["22222222-2222-4222-8222-222222222221", "22222222-2222-4222-8222-222222222222", "22222222-2222-4222-8222-222222222223"]
ALICE_TOKEN, BOB_TOKEN = "ghp_alice_fake_token_0001", "ghp_bob_fake_token_0002"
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
    auto, data = (os.path.join(work, n) for n in ("auto", "data"))
    for folder in (auto, data, os.path.join(data, "meetings")):
        os.makedirs(folder)
    fake = os.path.join(os.path.dirname(mock), "commit-bird-fake-gh.exe")
    gh_dirs = {}
    for name in ("standard", "workbench", "not_signed_in", "restricted", "slow"):
        folder = os.path.join(work, "gh-" + name)
        os.makedirs(folder)
        shutil.copy(fake, os.path.join(folder, "gh.exe"))
        scenario = subprocess.run([fake, "--dump-scenario", name], capture_output=True, text=True, check=True).stdout
        open(os.path.join(folder, "fake-gh-scenario.json"), "w", encoding="utf8").write(scenario)
        gh_dirs[name] = folder
    names = ["HOTKEY", "SCREENSHOT_HOTKEY", "FULL_SCREENSHOT_HOTKEY", "STEALTH_HOTKEY", "SCREEN_ASSIST_HOTKEY", "IMPROVE_SOLUTION_HOTKEY", "CLEAR_CHAT_HOTKEY", "SETTINGS_HOTKEY"]
    names += ["OVERLAY_%s_HOTKEY" % n for n in ("TOGGLE", "LEFT", "RIGHT", "UP", "DOWN", "SCROLL_UP", "SCROLL_DOWN", "OPACITY_DOWN", "OPACITY_UP", "RESET")]
    settings = {n: "" for n in names}
    settings["shortcutVersion"] = "2"
    # Another key than the other scripts: a shortcut belongs to one program at a time.
    settings["STEALTH_HOTKEY"] = "Ctrl+Alt+Shift+F19"
    settings_file = os.path.join(data, "settings.json")
    workbench_file = os.path.join(data, "workbench-settings.json")
    json.dump(settings, open(settings_file, "w"))
    # An old file: no active workspace in it. The Meeting focus shortcut is off.
    json.dump({"focusHotkey": "", "repoFolders": []}, open(workbench_file, "w"))
    meetings = [(MEETINGS[0], "Acme planning", 1764234000000, "Acme roadmap and the launch."),
                (MEETINGS[1], "Personal review", 1764230400000, "My own goals for the quarter."),
                (MEETINGS[2], "Weekly sync", 1764226800000, "We finished the Stripe migration on Android. iOS is a week behind.")]
    for mid, title, started, text in meetings:
        json.dump({"id": mid, "title": title, "startedAt": started, "endedAt": started + 1800000, "transcript": text, "notes": ""},
                  open(os.path.join(data, "meetings", mid + ".json"), "w"))

    # A clone of acme/api on this PC, as files only: git is never started.
    code = os.path.join(work, "code")
    git = os.path.join(code, "api", ".git")
    os.makedirs(git)
    open(os.path.join(git, "HEAD"), "w").write("ref: refs/heads/main" + chr(10))
    open(os.path.join(git, "config"), "w").write('[remote "origin"]' + chr(10) + chr(9) + "url = https://github.com/acme/api.git" + chr(10))

    desktop = user32.CreateDesktopW(DESKTOP, None, None, 0, 0x10000000, None)
    if not desktop or not user32.SetThreadDesktop(desktop):
        sys.exit(f"cannot create the hidden desktop: {ctypes.get_last_error()}")
    port = free_port()
    mock_proc = subprocess.Popen([mock], env=dict(os.environ, HOST="127.0.0.1", PORT=str(port), MOCK_DELAY_MS="50"), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    pi = PROCESS_INFORMATION()

    def requests(clear=False):
        r = urllib.request.Request(f"http://127.0.0.1:{port}/__requests", method="DELETE" if clear else "GET")
        body = urllib.request.urlopen(r, timeout=5).read()
        return [] if clear else json.loads(body)

    def start(gh_name, with_gh=True):
        env = dict(os.environ, COMMIT_BIRD_AUTOMATION=auto, COMMIT_BIRD_DATA_DIR=data, AGENT_PROVIDER="openai", AGENT_API_KEY="mock",
                   STT_PROVIDER="openai", STT_PROVIDER_API_KEY="mock", COMMIT_BIRD_OPENAI_BASE_URL=f"http://127.0.0.1:{port}/v1", COMMIT_BIRD_GROQ_BASE_URL=f"http://127.0.0.1:{port}/openai/v1")
        env.pop("COMMIT_BIRD_GH", None)
        if with_gh:
            env["COMMIT_BIRD_GH"] = os.path.join(gh_dirs[gh_name], "gh.exe")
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
        check("the app runs on the hidden desktop", bool(s.get("overlayRect")) and workspace(), s)

    def stop():
        cmd("quit")
        if kernel32.WaitForSingleObject(wt.HANDLE(pi.hProcess), 8000) != 0:
            kernel32.TerminateProcess(wt.HANDLE(pi.hProcess), 0)

    def gh_log(name):
        path = os.path.join(gh_dirs[name], "fake-gh-log.jsonl")
        try:
            return [json.loads(line) for line in open(path, encoding="utf8") if line.strip()]
        except OSError:
            return []

    def api_paths(name, since=0):
        """(path, account whose token the call used) of each api call, in order."""
        return [(c["args"][-1].split("?")[0], c["token_account"]) for c in gh_log(name)[since:] if c["args"][0] == "api"]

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


    assistant = ("status", "overlayText", "overlayVisible", "overlayShown", "opacity", "latestReply", "busy", "listening", "session", "chatActive")
    untouched = []

    def snapshot(s):
        return {k: s[k] for k in assistant}

    def step(line, pred=None, timeout=8):
        """A command. The assistant (and its busy flag) must look the same before and after."""
        before = snapshot(state())
        cmd(line)
        s = wait(pred, timeout) if pred else (time.sleep(0.5), state())[1]
        if before != snapshot(s):
            untouched.append((line, before, snapshot(s)))
        return s

    def step_check(name, line, pred, timeout=8, detail=lambda s: (s.get("notice"), s.get("github"))):
        s = step(line, pred, timeout)
        try:
            ok = pred(s)
        except Exception:
            ok = False
        check(name, ok, detail(s))
        return s

    def notice(s):
        return (s.get("notice") or {}).get("text", "")

    def gh(s):
        return s["github"]

    def archive_chars(selected):
        """The characters the mock counts in the archive of the chosen meetings, in list order."""
        parts = []
        for mid, title, started, text in meetings:
            if mid in selected:
                date = time.strftime("%Y-%m-%dT%H:%M:%S", time.gmtime(started // 1000)) + f".{started % 1000:03d}Z"
                parts.append('{"title":%s,"date":%s,"transcript":%s,"notes":""}' % (json.dumps(title), json.dumps(date), json.dumps(text)))
        # The archive travels inside a JSON string, so its quotes are escaped once more.
        return len(json.dumps("[" + ",".join(parts) + "]")) - 2

    def ask(question="What did we decide?", command="ask-history"):
        """Ask AI (without a chosen meeting, by default): the summary of the request the mock saw, if any."""
        wait(lambda s: not s["busy"], 30)
        requests(clear=True)
        cmd(command + " " + question)
        end = time.time() + 12
        while time.time() < end:
            sent = [r for r in requests() if "chat" in r["path"]]
            if sent:
                return sent[-1]["summary"]
            if "No matching meetings" in notice(state()) and state()["askName"] is None:
                return None
            time.sleep(0.2)
        return None

    def sent_chars(summary):
        return sum(m["chars"] for m in summary["messages"])

    def probes():
        return state().get("probes", {})

    def middle(name):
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
        time.sleep(0.5)

    def choose_source(login):
        wait(lambda s: not s["busy"])
        cmd("page history")
        s = wait(lambda s: "askSource" in s["probes"] and not s["busy"])
        pos, owner = next((i, x) for i, x in enumerate(s["workspaces"])
                          if (x["login"] or x["id"]).lower() == login)
        reveal("askSource")
        click(*middle("askSource"))
        row = f"askSource{pos}"
        wait(lambda s: row in s["probes"])
        click(*middle(row))
        result = wait(lambda s: s["askScope"] == owner["id"] and row not in s["probes"])
        check(f"the saved meeting source can be set to {login} without moving the board",
              result["askScope"] == owner["id"] and s["activeWorkspace"] == result["activeWorkspace"])

    secrets = (ALICE_TOKEN, BOB_TOKEN)

    try:
        # ---- gh never runs at start, and a person who is not signed in is told what to do
        start("not_signed_in")
        time.sleep(2.5)
        s = state()
        check("gh is found by the fake and not called at start", gh(s)["program"] and gh(s)["connection"] == "unchecked" and gh_log("not_signed_in") == [], (gh(s), gh_log("not_signed_in")))
        check("no workspace but Personal, and Personal is active", [w["name"] for w in s["workspaces"]] == ["Personal"] and s["activeWorkspace"] == "personal" and not s["askScope"], s["workspaces"])
        cmd("page settings")
        wait(lambda s: s["page"] == "Settings")
        check("opening Settings does not call gh either", gh_log("not_signed_in") == [], gh_log("not_signed_in"))
        wait(lambda s: "settings:github" in s.get("probes", {}), 4)
        click(*middle("settings:github"))
        s = wait(lambda s: "ghConnect" in s.get("probes", {}), 4)
        check("the GitHub section has a Connect button", "ghConnect" in s.get("probes", {}), s.get("probes"))
        cmd("page history")
        wait(lambda s: s["page"] == "History" and "historyQuestion" in s["probes"] and len(s["meetings"]) == 3)
        base = ask()
        check("Ask AI (Personal, nothing assigned) sends all three meetings", base is not None and len(base["messages"]) >= 2 and sent_chars(base) > archive_chars(MEETINGS[:3]), base)
        check("... and nobody has a workspace file yet", not os.path.exists(os.path.join(data, "workspaces.json")) and not os.path.exists(os.path.join(data, "meeting-workspaces.json")), os.listdir(data))
        wait(lambda s: not s["busy"], 20)
        cmd("page settings")
        wait(lambda s: "settings:github" in s["probes"])
        if "ghConnect" not in probes():
            click(*middle("settings:github"))
        reveal("ghConnect")
        click(*middle("ghConnect"))
        s = wait(lambda s: gh(s)["connection"] != "unchecked", 8)
        check("a click on Connect asks gh once", gh(s)["connection"] == "notSignedIn" and len(gh_log("not_signed_in")) >= 1 and not state()["busy"], (gh(s), gh_log("not_signed_in")))
        check("not signed in says what to do", gh(s)["statusText"] == "Run gh auth login in a terminal, then choose Refresh." and "gh auth login" in notice(s), (gh(s)["statusText"], notice(s)))
        check("... in Settings, next to the button", gh(s)["errors"].get("settings") and "Run gh auth login" in gh(s)["errors"]["settings"], gh(s)["errors"])
        stop()

        # ---- two accounts
        start("workbench")
        time.sleep(1.5)
        before_calls = len(gh_log("workbench"))
        check("nothing calls gh at start or by timer", before_calls == 0, gh_log("workbench"))
        cmd("page settings")
        s = step_check("Connect lists the two accounts", "gh-connect", lambda s: gh(s)["connection"] == "connected", detail=lambda s: gh(s))
        check("alice is active in gh, both are ready", [(a["login"], a["active"], a["ready"]) for a in gh(s)["accounts"]] == [("alice", True, "Ready"), ("bob", False, "Ready")], gh(s)["accounts"])
        calls = api_paths("workbench")
        check("each account was checked with its own token", sorted(calls) == [("user", "alice"), ("user", "bob")], calls)

        # ---- an account whose sign-in stopped working: the command to repair it, and nothing to add
        wait(lambda s: "settings:github" in s["probes"], 4)
        click(*middle("settings:github"))
        s = wait(lambda s: "connectOwnerFor-bob" in s["probes"], 4)
        check("a ready account can connect a repository owner", {"connectOwnerFor-alice", "connectOwnerFor-bob"} <= set(s["probes"]) and "copyLoginbob" not in s["probes"], sorted(s["probes"]))
        scenario = os.path.join(gh_dirs["workbench"], "fake-gh-scenario.json")
        working = open(scenario, encoding="utf8").read()
        broken = json.loads(working)
        for account in broken["auth"]["accounts"]:
            if account["login"] == "bob":
                account["state"] = "error"
        open(scenario, "w", encoding="utf8").write(json.dumps(broken))
        reveal("ghConnect")
        click(*middle("ghConnect"))
        s = wait(lambda s: "copyLoginbob" in s["probes"], 8)
        check("an expired account can sign in again but cannot connect an owner", "copyLoginbob" in s["probes"] and "connectOwnerFor-bob" not in s["probes"] and "connectOwnerFor-alice" in s["probes"], (gh(s)["accounts"], sorted(s["probes"])))
        reveal("copyLoginbob")
        click(*middle("copyLoginbob"))
        s = wait(lambda s: notice(s) == "Copied.", 4)
        check("its button copies the command and says so", notice(s) == "Copied.", s["notice"])
        open(scenario, "w", encoding="utf8").write(working)
        reveal("ghConnect")
        click(*middle("ghConnect"))
        s = wait(lambda s: "connectOwnerFor-bob" in s["probes"], 8)
        check("Refresh after the sign-in brings the button back", "connectOwnerFor-bob" in s["probes"] and "copyLoginbob" not in s["probes"], (gh(s)["accounts"], sorted(s["probes"])))

        # Use the same Settings controls that a person uses, including when
        # the CLI account changed since Settings last checked the connection.
        def open_owners(account):
            button = "connectOwnerFor-" + account
            reveal(button)
            click(*middle(button))

        def owner_list(account):
            def ready(s):
                panel = gh(s)["addWorkspace"]
                return (panel and panel["account"] == account and not panel["loading"]
                        and panel["organizations"] is not None and "dialogCancel" in s["probes"])
            s = wait(ready, 10)
            check("The owner list opens for " + account, ready(s))
            return gh(s)["addWorkspace"]

        def connect(account, login):
            button = f"connectOwner-{account}-{login}"
            s = wait(lambda s: button in s["probes"] and not gh(s)["work"])
            before = snapshot(s)
            click(*middle(button))
            s = wait(lambda s: gh(s)["addWorkspace"] is None and "dialogCancel" not in s["probes"])
            check(f"Connect {login} as {account} closes the owner list and leaves the assistant alone",
                  gh(s)["addWorkspace"] is None and before == snapshot(s))
            return s

        since = len(gh_log("workbench"))
        open(scenario, "w", encoding="utf8").write(json.dumps(broken))
        open_owners("bob")
        s = wait(lambda s: "addWorkspace" in gh(s)["errors"] and "dialogCancel" in s["probes"])
        panel = gh(s)["addWorkspace"] or {}
        check("A vanished login never loads the default account's owners",
              panel.get("account") == "bob" and not panel.get("loading")
              and panel.get("organizations") is None and panel.get("owners") is None
              and "addWorkspace" in gh(s)["errors"] and not api_paths("workbench", since)
              and not any(k.startswith("connectOwner-") for k in s["probes"])
              and len(s["workspaces"]) == 1)
        click(*middle("dialogCancel"))
        wait(lambda s: gh(s)["addWorkspace"] is None and "dialogCancel" not in s["probes"])
        open(scenario, "w", encoding="utf8").write(working)

        since = len(gh_log("workbench"))
        open_owners("alice")
        panel = owner_list("alice")
        check("organizations come with the role in them", panel["organizations"] == [{"login": "acme", "role": "Owner"}, {"login": "globex", "role": "Member"}] and panel["account"] == "alice" and panel["accounts"] == ["alice", "bob"], panel)
        check("an owner that shared repositories is listed, the own account and organizations are not repeated", panel["owners"] == ["other"], panel)
        check("the calls were made as alice", {a for p, a in api_paths("workbench", since)} == {"alice"} and [p for p, _ in api_paths("workbench", since)] == ["user/memberships/orgs", "user/repos"], api_paths("workbench", since))
        wait(lambda s: "dialogCancel" in s["probes"], 4)
        click(*middle("dialogCancel"))
        s = wait(lambda s: gh(s)["addWorkspace"] is None and "dialogCancel" not in s["probes"], 4)
        check("Done closes the dialog and adds nothing", gh(s)["addWorkspace"] is None and "dialogCancel" not in s["probes"] and len(s["workspaces"]) == 1, (gh(s)["addWorkspace"], s["workspaces"]))
        slowed = json.loads(working)
        late = [r for r in slowed["routes"] if r["path"] == "user/memberships/orgs"]
        for r in late:
            r["delay_ms"] = 1500
        open(scenario, "w", encoding="utf8").write(json.dumps(slowed))
        open_owners("alice")
        s = wait(lambda s: gh(s)["addWorkspace"] and gh(s)["addWorkspace"]["loading"] and "dialogCancel" in s["probes"], 4)
        early = s["probes"].get("dialogCancel")
        check("the dialog shows while its list is read", late and early and gh(s)["addWorkspace"]["loading"], (len(late), early, gh(s)["addWorkspace"]))
        s = wait(lambda s: gh(s)["addWorkspace"] and not gh(s)["addWorkspace"]["loading"] and "connectOwner-alice-globex" in s["probes"], 8)
        check("the list that arrives does not move Done", "connectOwner-alice-globex" in s["probes"] and s["probes"]["dialogCancel"] == early, (early, s["probes"].get("dialogCancel"), s["probes"].get("connectOwner-alice-globex")))
        click(early[0] + early[2] / 2, early[1] + early[3] / 2)
        s = wait(lambda s: gh(s)["addWorkspace"] is None, 4)
        check("a press where Done was before still means Done", gh(s)["addWorkspace"] is None and len(s["workspaces"]) == 1, (gh(s)["addWorkspace"], s["workspaces"]))
        open(scenario, "w", encoding="utf8").write(working)
        open_owners("alice")
        owner_list("alice")
        s = connect("alice", "acme")
        check("The connected organization keeps the selected account",
              s["workspaceLine"] == "Organization acme, as alice" and len(s["workspaces"]) == 2)
        since = len(gh_log("workbench"))
        open_owners("bob")
        panel = owner_list("bob")
        check("Only bob's login reads his own repositories",
              {a for p, a in api_paths("workbench", since)} == {"bob"} and panel["organizations"] == [])
        s = connect("bob", "bob")
        check("A personal GitHub owner keeps the selected login",
              len(s["workspaces"]) == 3 and s["workspaceLine"] == "Owner bob, as bob")
        # Retain the legacy duplicate input to verify the store still refuses it.
        step_check("The same owner cannot be added twice", "add-workspace owner bob bob",
                   lambda s: "already exists" in notice(s) and len(s["workspaces"]) == 3)
        step("page board", lambda s: s["page"] == "Board")
        check("adding never changed the active account of gh", all(c["args"][:2] != ["auth", "switch"] for c in gh_log("workbench")) and not any(c["refused"] for c in gh_log("workbench")), "")

        # ---- choose an owner before it has any project cards
        def project_dialog(login):
            cmd("page projects")
            s = wait(lambda s: "newProject" in s["probes"] and "dialog" not in s["probes"] and not gh(s)["work"])
            previous = s["activeWorkspace"]
            position, owner = next((i, w) for i, w in enumerate(s["workspaces"]) if w["login"] == login)
            click(*middle("newProject"))
            wait(lambda s: "projectOwner" in s["probes"] and "projectGithub" in s["probes"])
            click(*middle("projectOwner"))
            row = f"selectOption{position}"
            wait(lambda s: row in s["probes"])
            click(*middle(row))
            s = wait(lambda s: row not in s["probes"] and "projectOwner" in s["probes"])
            check("Choosing " + login + " leaves the current board in place",
                  previous != owner["id"] and s["activeWorkspace"] == previous)
            return previous, owner["id"]

        def first_project(login, name):
            before = len(gh_log("workbench"))
            _, owner = project_dialog(login)
            click(*middle("projectEmpty"))
            wait(lambda s: "projectName" in s["probes"] and "projectOwner" in s["probes"])
            click(*middle("projectName"))
            type_text(name)
            click(*middle("saveProjectName"))
            s = wait(lambda s: "projectName" not in s["probes"] and s["activeWorkspace"] == owner)
            check(name + " opens under the chosen login without a GitHub request",
                  s["activeWorkspace"] == owner and [(p["name"], p["workspace"]) for p in s["projects"]] == [(name, owner)]
                  and not s["tickets"] and not gh(s)["boardChecks"] and len(gh_log("workbench")) == before)
            return s

        previous, _ = project_dialog("acme")
        click(*middle("projectGithub"))
        type_text("bob/site")
        click(*middle("saveProjectName"))
        s = state()
        check("The link names a different owner so no project is saved",
              "projectGithub" in s["probes"] and s["activeWorkspace"] == previous and not s["allProjects"])
        click(*middle("dialogCancel"))
        s = wait(lambda s: "projectGithub" not in s["probes"])
        check("Cancel keeps the previous board", s["activeWorkspace"] == previous and not s["allProjects"])

        # Change the saved login while the dialog still shows Alice.
        # Restore the synthetic profile so the same valid link can be retried.
        previous, acme = project_dialog("acme")
        click(*middle("projectGithub"))
        type_text("Acme/Checkout")
        connections = os.path.join(data, "workspaces.json")
        with open(connections, "rb") as f:
            original = f.read()
        changed = json.loads(original)
        next(row for row in changed["workspaces"] if row["id"] == acme)["account"] = "bob"
        try:
            with open(connections, "w", encoding="utf8") as f:
                json.dump(changed, f)
            click(*middle("saveProjectName"))
            s = wait(lambda s: "GitHub connection changed" in notice(s))
            check("A changed saved login blocks creation and keeps the typed link",
                  "GitHub connection changed" in notice(s) and "projectGithub" in s["probes"]
                  and s["activeWorkspace"] == previous and not s["allProjects"])
        finally:
            with open(connections, "wb") as f:
                f.write(original)
        click(*middle("saveProjectName"))
        s = wait(lambda s: "projectGithub" not in s["probes"] and s["activeWorkspace"] == acme)
        check("The original account saves the same link once with the full board address",
              s["activeWorkspace"] == acme and len(s["allProjects"]) == 1
              and [(p["workspace"], p["boardRepository"]) for p in s["projects"]] == [(acme, "Acme/Checkout")])
        # The New project button moves from the header to the empty page.
        step("remove-first-project", lambda s: not s["allProjects"] and "dialog" not in s["probes"]
             and not any(key.startswith("projectReady-") for key in s["probes"]))
        step("page board", lambda s: s["page"] == "Board" and "newProject" not in s["probes"])

        # Exercise the older blank-project path from the opposite account.
        s = first_project("bob", "Bob tools")
        check("Bob uses his own connection", s["workspaceLine"] == "Owner bob, as bob")

        def open_card(login):
            cmd("page projects")
            s = wait(lambda s: "newProject" in s["probes"] and not gh(s)["work"])
            owner = next(w["id"] for w in s["workspaces"] if w["login"] == login)
            with open(os.path.join(data, "projects.json"), encoding="utf8") as f:
                stored = json.load(f)
            rows = stored["projects"] if isinstance(stored, dict) else stored
            key, = [p["id"] for p in rows if p["workspace"] == owner]
            ready, switch = "projectReady-" + key, "openProject-" + key
            if s["activeWorkspace"] != owner:
                reveal(switch)
                click(*middle(switch))
            s = wait(lambda s: s["activeWorkspace"] == owner and ready in s["probes"])
            check("The saved project card opens for " + login, ready in s["probes"] and s["activeWorkspace"] == owner)
            return s

        s = first_project("acme", "Acme app")
        check("Acme uses Alice's connection", s["workspaceLine"] == "Organization acme, as alice")
        since = len(gh_log("workbench"))
        s = step_check("Add from GitHub lists the repositories of that owner with roles", "repositories-open", lambda s: gh(s)["repositories"] and not gh(s)["repositories"]["loading"], detail=lambda s: gh(s))
        rows = gh(s)["repositories"]["rows"]
        check("public or private and the role are text, limits are said", [(r["name"], r["visibility"], r["role"], r["limit"]) for r in rows] == [
            ("acme/api", "Private", "Admin", None), ("acme/handbook", "Private", "Triage", "You can move tickets, not push."),
            ("acme/oss-site", "Public", "Read", "Read only: changes need a fork."), ("acme/web", "Private", "Write", None)], rows)
        check("... read as alice, once", api_paths("workbench", since) == [("orgs/acme/repos", "alice")] and not gh(s)["repositories"]["more"], api_paths("workbench", since))
        step_check("a folder to search is saved", f"add-folder {code}", lambda s: s["repoFolders"] == [code])
        step_check("selected repositories are added with owner/name", "add-github acme/api,acme/oss-site,acme/handbook", lambda s: [r["github"] for r in s["projects"][0]["repositories"]] == ["acme/api", "acme/handbook", "acme/oss-site"], detail=lambda s: (s["projects"], s["notice"]))
        s = state()
        check("a clone in the saved folders is tied at once, the others are not on this PC", {r["github"]: r["ready"] for r in s["projects"][0]["repositories"]} == {"acme/api": True, "acme/handbook": False, "acme/oss-site": False}, s["projects"])
        roles = {r["github"]: (r["access"] or {}).get("role") for r in s["projects"][0]["repositories"]}
        check("their role is cached with its time", roles == {"acme/api": "admin", "acme/oss-site": "read", "acme/handbook": "triage"} and all(r["access"]["checkedAt"] > 0 for r in s["projects"][0]["repositories"]), s["projects"])
        check("the list closed after adding", gh(s)["repositories"] is None, gh(s)["repositories"])
        step_check("the same ones are not added twice", "repositories-open", lambda s: gh(s)["repositories"] and not gh(s)["repositories"]["loading"])
        step_check("... (already in the project)", "add-github acme/api", lambda s: "already in this project" in notice(s))
        cmd("repositories-close")
        wait(lambda s: gh(s)["repositories"] is None, 4)
        # The same by mouse: the dialog, a tick, the button with the number, and Remove in the menu of the row.
        cmd("page projects")
        s = wait(lambda s: "toggleAddRepository" in s["probes"], 4)
        check("a local checkout folds the repository form", "addFromGithub" not in s["probes"])
        click(*middle("toggleAddRepository"))
        wait(lambda s: "addFromGithub" in s["probes"], 4)
        click(*middle("addFromGithub"))
        s = wait(lambda s: "tickacme/web" in s["probes"], 10)
        check("a repository that is in the project has nothing to tick", "tickacme/web" in s["probes"] and "tickacme/api" not in s["probes"], sorted(s["probes"]))
        click(*middle("addGithubRepositories"))
        check("without a tick the button adds nothing", gh(state())["repositories"] is not None and len(state()["projects"][0]["repositories"]) == 3, state()["projects"])
        click(*middle("tickacme/web"))
        click(*middle("addGithubRepositories"))
        s = wait(lambda s: len(s["projects"][0]["repositories"]) == 4 and gh(s)["repositories"] is None and "dialog" not in s["probes"], 6)
        check("a tick and the button add it and close the dialog", "acme/web" in [r["github"] for r in s["projects"][0]["repositories"]] and "dialog" not in s["probes"], s["projects"])
        wait(lambda s: "repoMoreweb" in s["probes"], 4)
        click(*middle("repoMoreweb"))
        wait(lambda s: "repoRemove" in s["probes"], 4)
        click(*middle("repoRemove"))
        wait(lambda s: "confirmAction" in s["probes"], 4)
        click(*middle("confirmAction"))
        s = wait(lambda s: len(s["projects"][0]["repositories"]) == 3, 4)
        check("... and the menu of its row takes it out again", [r["github"] for r in s["projects"][0]["repositories"]] == ["acme/api", "acme/handbook", "acme/oss-site"], s["projects"])
        cmd("page board")
        wait(lambda s: s["page"] == "Board", 4)
        step_check("a board repository is set", "board-repository acme/board", lambda s: s["projects"][0]["boardRepository"] == "acme/board")
        since = len(gh_log("workbench"))
        s = step_check("Refresh shows private, as text, for the board repository", "refresh-access", lambda s: gh(s)["boardChecks"] and gh(s)["work"] is None, detail=lambda s: gh(s))
        check("... as alice", gh(s)["boardChecks"] == {"Acme app": "Private. Only people with access can see tickets shared there."} and {a for _, a in api_paths("workbench", since)} == {"alice"}, (gh(s)["boardChecks"], api_paths("workbench", since)))
        step_check("a board repository the account cannot see says so", "board-repository acme/secret", lambda s: s["projects"][0]["boardRepository"] == "acme/secret")
        check("changing the board repository forgets what the last refresh said about the old one", gh(state())["boardChecks"] == {}, gh(state())["boardChecks"])
        s = step_check("... after a refresh", "refresh-access", lambda s: gh(s)["boardChecks"].get("Acme app", "").startswith("Your account cannot see"), detail=lambda s: gh(s))
        step_check("a public one is shown as public", "board-repository acme/oss-site", lambda s: s["projects"][0]["boardRepository"] == "acme/oss-site")
        step_check("... with the warning", "refresh-access", lambda s: gh(s)["boardChecks"].get("Acme app") == "Public. Tickets shared there would be visible to everyone.", detail=lambda s: gh(s))

        # ---- return to the other login through its saved project
        s = open_card("bob")
        check("Bob's project has no stale board checks", not gh(s)["boardChecks"] and s["workspaceLine"] == "Owner bob, as bob")
        since = len(gh_log("workbench"))
        s = step_check("its repositories are read as bob and only bob's", "repositories-open", lambda s: gh(s)["repositories"] and not gh(s)["repositories"]["loading"], detail=lambda s: gh(s))
        check("... bob's token for bob's list", api_paths("workbench", since) == [("user/repos", "bob")] and [r["name"] for r in gh(s)["repositories"]["rows"]] == ["bob/site", "bob/tools"], (api_paths("workbench", since), gh(s)["repositories"]))
        check("the public repository carries its words", [r["visibility"] for r in gh(s)["repositories"]["rows"]] == ["Private", "Public"], gh(s)["repositories"])
        cmd("repositories-close")

        # ---- a list that is longer than what is read leads to the field for an address
        step_check("a workspace with more repositories than are read", "add-workspace org globex alice", lambda s: s["workspaceLine"] == "Organization globex, as alice")
        step_check("... with a project", "add-project Globex app", lambda s: [p["name"] for p in s["projects"]] == ["Globex app"])
        cmd("page projects")
        wait(lambda s: "repositoryAddress" in s["probes"], 4)
        step_check("the list says that there are more", "repositories-open", lambda s: gh(s)["repositories"] and gh(s)["repositories"]["more"] and "addByAddress" in s["probes"], detail=lambda s: gh(s))
        click(*middle("addByAddress"))
        s = wait(lambda s: gh(s)["repositories"] is None and "dialog" not in s["probes"], 4)
        check("its button closes the dialog", gh(s)["repositories"] is None and "dialog" not in s["probes"], sorted(s["probes"]))
        type_text("globex/site")
        click(*middle("addAddress"))
        s = wait(lambda s: s["projects"][0]["repositories"], 4)
        check("... and the cursor is in the field for an address", [r["github"] for r in s["projects"][0]["repositories"]] == ["globex/site"], s["projects"])
        cmd("page board")
        wait(lambda s: s["page"] == "Board", 4)
        step("remove-first-project", lambda s: s["projects"] == [])
        step_check("that workspace leaves again, the other three stay", "remove-workspace globex", lambda s: [w["name"] for w in s["workspaces"]] == ["Personal", "acme", "bob"], detail=lambda s: s["workspaces"])

        # ---- tickets stay in their workspace
        s = open_card("acme")
        check("Acme opens with its original project", [p["name"] for p in s["projects"]] == ["Acme app"])
        cmd("page history")
        wait(lambda s: s["page"] == "History" and s["meetings"])
        step_check("a meeting is given to the organization", "meeting-workspace acme", lambda s: s["meetingWorkspaces"] and notice(s).startswith("New tickets for this meeting go to Organization acme") and "stays on this device" in notice(s), detail=lambda s: (s["meetingWorkspaces"], s["notice"]))
        step("create-tickets project=Acme app", lambda s: s["workbenchWorking"])
        s = wait(lambda s: not s["workbenchWorking"] and s["tickets"], 60)
        check("its tickets are in the organization's board", len(s["tickets"]) == 3 and s["allTicketCount"] == 3 and s["openCount"] == 3 and all(t["workspace"] == s["activeWorkspace"] for t in s["ticketWorkspaces"]), (s["tickets"], s["ticketWorkspaces"]))
        step_check("the Personal board does not show them", "workspace personal", lambda s: s["tickets"] == [] and s["openCount"] == 0 and s["allTicketCount"] == 3 and s["projects"] == [])
        step_check("changing a meeting that has tickets asks first, nothing moves", "meeting-workspace personal", lambda s: "already has 3 tickets" in notice(s) and "stay where they are" in notice(s) and s["notice"]["error"])
        step_check("confirmed, the tickets stay where they are", "meeting-workspace personal;confirmed", lambda s: s["meetingWorkspaces"] == {} and s["allTicketCount"] == 3)
        step("create-tickets again", lambda s: s["workbenchWorking"])
        s = wait(lambda s: not s["workbenchWorking"] and s["tickets"], 60)
        check("new tickets of that meeting are Personal, the others untouched", len(s["tickets"]) == 3 and s["allTicketCount"] == 6 and s["openCount"] == 3 and sum(t["workspace"] == "personal" for t in s["ticketWorkspaces"]) == 3, (s["tickets"], s["ticketWorkspaces"]))
        s = open_card("acme")
        check("the organization still has its own three", len(s["tickets"]) == 3 and s["openCount"] == 3 and all(t["project"] == "Acme app" for t in s["tickets"]))

        # ---- Ask AI uses one explicitly chosen account independently of the board
        step_check("the newest meeting goes to the organization", "meeting-workspace acme;confirmed", lambda s: len(s["meetingWorkspaces"]) == 1)
        cmd("page history")
        s = wait(lambda s: "askSource" in s["probes"] and not s["busy"])
        check("a mixed archive asks for a source before showing a composer",
              not s["askScope"] and "historyQuestion" not in s["probes"])
        requests(clear=True)
        cmd("ask-history What did we decide?")
        s = wait(lambda s: "Choose a meeting source" in notice(s))
        check("an unscoped question never reaches the mock",
              "Choose a meeting source" in notice(s) and not any("chat" in r["path"] for r in requests()))
        choose_source("acme")
        inside = ask()
        check("only Acme terms appear in the organization request",
              inside is not None and "Acme planning" in inside["messages"][-1]["text"]
              and "Personal review" not in inside["messages"][-1]["text"])
        chosen = ask(command="ask-first-meeting")
        check("in the organization only its meeting is sent: exactly the request for that meeting alone", inside is not None and chosen is not None and inside == chosen and sent_chars(inside) < sent_chars(base), (inside and sent_chars(inside), chosen and sent_chars(chosen), sent_chars(base)))
        wait(lambda s: not s["busy"])
        step_check("change the board to Personal", "workspace personal", lambda s: s["activeWorkspace"] == "personal")
        cmd("page history")
        wait(lambda s: "askSource" in s["probes"] and "historyQuestion" in s["probes"])
        check("the same organization selection survives a board change", inside is not None and ask() == inside)
        choose_source("personal")
        outside = ask()
        check("... not the organization's", outside is not None and sent_chars(base) - sent_chars(outside) == archive_chars(MEETINGS[:3]) - archive_chars(MEETINGS[1:3]) and "Personal review" in outside["messages"][-1]["text"] and "Acme planning" not in outside["messages"][-1]["text"], (outside and [m["text"] for m in outside["messages"]], [m["text"] for m in base["messages"]], archive_chars(MEETINGS[:3]), archive_chars(MEETINGS[1:3])))
        chosen_here = ask(command="ask-first-meeting")
        check("a meeting chosen by name is always just that one, in any workspace", chosen_here == chosen, (chosen_here, chosen))
        choose_source("bob")
        none = ask()
        check("... and the request says so without sending anything", none is None and "No matching meetings" in notice(state()), (none, state()["notice"]))
        choose_source("personal")
        step_check("the newest meeting is Personal again", "meeting-workspace personal;confirmed", lambda s: s["meetingWorkspaces"] == {})
        again = ask()
        check("with nothing assigned and Personal active the request is byte for byte the first one", again is not None and again == base, (again, base))

        # ---- errors next to the action
        open_card("acme")
        stop()
        start("restricted")
        since = len(gh_log("restricted"))
        s = step_check("a restriction is shown as plain text next to the list", "repositories-open", lambda s: gh(s)["errors"].get("repositories"), detail=lambda s: gh(s))
        text = gh(s)["errors"]["repositories"]
        check("... GitHub's own words, bounded to 300 characters, and the next step", text.startswith("An organization restricts this sign-in:") and "OAuth App access restrictions" in text and len(text) <= 300 and text.endswith("Ask an owner to approve it, then try again."), text)
        check("... and the notice says the same", notice(s) == text and s["notice"]["error"] and gh(s)["repositories"]["loading"] is False, (notice(s), gh(s)["repositories"]))
        step_check("a refresh says it where the button is", "refresh-access", lambda s: gh(s)["errors"].get("refresh"), detail=lambda s: gh(s))
        stop()

        # ---- a slow call: Meeting focus cancels it and holds the message
        start("slow")
        since = len(gh_log("slow"))
        cmd("repositories-open")
        s = wait(lambda s: gh(s)["work"] == "repositories", 4)
        check("a slow call is running", gh(s)["work"] == "repositories" and not s["busy"], gh(s))
        cmd("focus")
        s = wait(lambda s: gh(s)["work"] is None, 6)
        check("Meeting focus cancels it", s["focusActive"] and gh(s)["work"] is None and gh(s)["errors"] == {}, (s["focusActive"], gh(s)))
        check("... the message waits, nothing is shown", s["heldMessages"] == ["The GitHub request was stopped."] and "stopped" not in notice(s), (s["heldMessages"], s["notice"]))
        calls = len(gh_log("slow"))
        step_check("nothing starts during focus (the message is held)", "gh-connect", lambda s: len(s["heldMessages"]) == 2)
        check("... gh was not called", len(gh_log("slow")) == calls and gh(state())["connection"] == "unchecked", (calls, len(gh_log("slow"))))
        step_check("leaving focus shows one summary", "leave-focus", lambda s: not s["focusActive"] and notice(s).startswith("While Meeting focus was on: The GitHub request was stopped."), detail=lambda s: s["notice"])
        # Listening starts while a slow call runs.
        cmd("repositories-open")
        s = wait(lambda s: gh(s)["work"] == "repositories", 4)
        cmd("capture")
        s = wait(lambda s: s["listening"], 8)
        check("listening starts while a slow call runs", s["listening"] and s["session"] and not s["busy"], (s["listening"], gh(s)))
        s = wait(lambda s: gh(s)["work"] is None, 6)
        check("... which stops the call and holds its message", gh(s)["work"] is None and s["focusActive"] and len(s["heldMessages"]) == 1 and gh(s)["errors"] == {} and s["status"] == "Recording", (gh(s), s["heldMessages"], s["status"]))
        cmd("end")
        s = wait(lambda s: not s["session"] and not s["focusActive"], 12)
        check("ending it shows the held message once", "The GitHub request was stopped." in notice(s) and s["heldMessages"] == [], (s["notice"], s["heldMessages"]))
        wait(lambda s: not s["busy"], 10)
        stop()

        # ---- restart keeps workspaces and the choice, gh stays quiet at start
        start("workbench")
        calls = len(gh_log("workbench"))
        time.sleep(2.0)
        s = state()
        check("workspaces and the choice survive a restart", [w["name"] for w in s["workspaces"]] == ["Personal", "acme", "bob"] and s["workspaceLine"] == "Organization acme, as alice", (s["workspaces"], s["workspaceLine"]))
        check("the project, its roles and the tickets are there", [p["name"] for p in s["projects"]] == ["Acme app"] and {r["github"]: r["access"]["role"] for r in s["projects"][0]["repositories"]} == {"acme/api": "admin", "acme/oss-site": "read", "acme/handbook": "triage"} and s["allTicketCount"] == 6, (s["projects"], s["allTicketCount"]))
        check("gh was not called at start", len(gh_log("workbench")) == calls and gh(s)["connection"] == "unchecked", (calls, len(gh_log("workbench"))))
        saved = json.load(open(workbench_file, encoding="utf8"))
        check("the choice is in the workbench settings, an old file loaded", saved["activeWorkspace"] == s["activeWorkspace"] and saved["focusHotkey"] == "", saved)
        public = s["settings"]
        line = ";".join(f"{k}={v}" for k, v in public.items())
        step_check("saving the settings page keeps the workspace", "save-all-settings " + line + "|", lambda s: s["activeWorkspace"] != "personal" and notice(s).startswith("Settings saved"), detail=lambda s: (s["activeWorkspace"], s["notice"]))
        check("... in the file too", json.load(open(workbench_file, encoding="utf8")).get("activeWorkspace") == s["activeWorkspace"], open(workbench_file).read())

        # ---- removing a workspace
        step_check("a workspace with projects is refused, in the store's words", "remove-workspace acme", lambda s: "still used by 1 project(s) and 3 ticket(s)" in notice(s) and s["notice"]["error"] and len(s["workspaces"]) == 3, detail=lambda s: s["notice"])
        open_card("bob")
        step_check("... also one with only a project", "remove-workspace bob", lambda s: "still used by 1 project(s) and 0 ticket(s)" in notice(s) and len(s["workspaces"]) == 3)
        step_check("the project goes first", "remove-first-project", lambda s: s["projects"] == [])
        step_check("then the workspace, and Personal is shown", "remove-workspace bob", lambda s: len(s["workspaces"]) == 2 and s["activeWorkspace"] == "personal" and notice(s) == "Workspace removed: Owner bob.", detail=lambda s: (s["workspaces"], s["notice"]))
        step_check("Personal cannot be removed", "remove-workspace personal", lambda s: s["notice"]["error"] and len(s["workspaces"]) == 2)

        # ---- nothing secret anywhere, and gh was only ever read from
        found = []
        for folder in (data, auto):
            for root, _, files in os.walk(folder):
                for name in files:
                    text = open(os.path.join(root, name), "rb").read().decode("utf8", "replace")
                    found += [(name, t) for t in secrets if t in text]
        check("no token is in the data folder or in state.json", not found, found)
        everything = [c for name in gh_dirs for c in gh_log(name)]
        check("gh was only asked to read: version, auth status, auth token, api GET", everything and all(not c["refused"] and (c["args"][0] in ("--version", "auth", "api")) for c in everything) and all(c["args"][:2] in (["auth", "status"], ["auth", "token"]) for c in everything if c["args"][0] == "auth") and all("GET" in c["args"] for c in everything if c["args"][0] == "api"), [c["args"] for c in everything if c["refused"]])
        check("every call had no console window and prompts off", all(c["prompt_disabled"] == "1" and not c["console_window"] for c in everything if c["args"][0] == "api"), "")
        check("gh never saw an ambient token", not any(c["github_token_set"] or c["gh_debug_set"] for c in everything), "")
        check("no step touched the overlay, the busy flag or the session", not untouched, untouched[:2])
        stop()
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
