"""Runs the app twice, as two people (alice and bob, each with their own data folder), on a hidden
Windows desktop against one stateful fake GitHub (step 3, shared board through Issues).

Checks: a draft never leaves the PC (no transcript, notes, meeting title, path or excerpt in what the
fake saw), Publish with its confirm panel, bob sees the issues and moves one, alice sees the move and
her approval rules, the merge rules and conflicts both ways, the owner race, Take over, the refusal
of a public repository, Meeting focus (no read, no write, messages held), a write that timed out after
it reached GitHub is not repeated, access removed hides the cache, the periodic read, and that no
token is in any file.

The real `gh` is never started: the app is given the fake (commit-bird-fake-gh) through COMMIT_BIRD_GH, and
with COMMIT_BIRD_DATA_DIR set nothing else can be used. Nothing appears on the screen, the real mouse and
keyboard are never touched (the automation file only), and no network address is used.
usage: python hidden_desktop_shared.py <app.exe> <mock.exe> <workdir>
(commit-bird-fake-gh.exe must be next to mock.exe; the mock itself is not started)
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
DESKTOP = f"commit-bird-hidden-shared-{os.getpid()}"
ALICE_TOKEN, BOB_TOKEN = "ghp_alice_fake_token_0001", "ghp_bob_fake_token_0002"
MEETING = "33333333-3333-4333-8333-333333333331"
# Texts that must never reach GitHub. They sit in the transcript, the notes, the meeting title,
# the excerpts and a folder path of the person who publishes.
TRANSCRIPT, NOTES, MEETING_TITLE, PATHWORD = "TRANSCRIPT-SECRET-7731", "NOTES-SECRET-7731", "MEETING-TITLE-SECRET-7731", "PATHSECRET7731"
EXCERPT = {n: f"EXCERPT-SECRET-{n}-7731" for n in range(1, 12)}
results = []
BOARD = "acme/board"


def check(name, ok, detail=""):
    results.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + (f"  [{detail}]" if not ok else ""), flush=True)


def uuid(n):
    return f"44444444-4444-4444-8444-{n:012d}"


def main():
    shutil.rmtree(work, ignore_errors=True)
    os.makedirs(work)
    fake = os.path.join(os.path.dirname(mock), "commit-bird-fake-gh.exe")
    gh_dir = os.path.join(work, "gh")
    os.makedirs(gh_dir)
    shutil.copy(fake, os.path.join(gh_dir, "gh.exe"))
    scenario = subprocess.run([fake, "--dump-scenario", "workbench"], capture_output=True, text=True, check=True).stdout
    open(os.path.join(gh_dir, "fake-gh-scenario.json"), "w", encoding="utf8").write(scenario)
    state_file, log_file = os.path.join(work, "ghstate.json"), os.path.join(work, "ghlog.jsonl")

    def seed():
        repo = lambda private, perms, branches=("main",): {"private": private, "permissions": perms, "labels": [], "issues": [], "next_number": 1, "seq": 0, "branches": list(branches)}
        write_state({"clock": 0, "faults": [], "hooks": [], "repos": {
            BOARD: repo(True, {"alice": "write", "bob": "write", "carol": "read"}),
            "acme/open": repo(False, {"alice": "write"}),
            "acme/secret": repo(True, {"carol": "write"}),
            "acme/api": repo(True, {"alice": "write", "bob": "write"}, ("main", "ticket-1-speed-up", "ticket-12-other")),
        }})

    def read_state():
        return json.load(open(state_file, encoding="utf8"))

    def write_state(data):
        tmp = state_file + ".tmp"
        json.dump(data, open(tmp, "w", encoding="utf8"))
        os.replace(tmp, state_file)

    def edit_issue(repo, number, **fields):
        """Another person changes an issue on GitHub: the state file is rewritten while no app asks."""
        data = read_state()
        r = data["repos"][repo]
        issue = next(i for i in r["issues"] if i["number"] == number)
        issue.update(fields)
        issue["seq"] += 1
        data["clock"] += 1
        r["seq"] += 1
        issue["updated_at"] = "2026-02-01T00:00:%02dZ" % (data["clock"] % 60)
        write_state(data)

    def issue_of(repo, number):
        return next(i for i in read_state()["repos"][repo]["issues"] if i["number"] == number)

    def gh_log():
        try:
            return [json.loads(line) for line in open(log_file, encoding="utf8") if line.strip()]
        except OSError:
            return []

    def writes(since=0):
        return [c for c in gh_log()[since:] if c["args"][0] == "api" and "GET" not in c["args"]]

    def reads(since=0):
        return [c for c in gh_log()[since:] if c["args"][0] == "api" and "GET" in c["args"]]

    seed()
    desktop = user32.CreateDesktopW(DESKTOP, None, None, 0, 0x10000000, None)
    if not desktop or not user32.SetThreadDesktop(desktop):
        sys.exit(f"cannot create the hidden desktop: {ctypes.get_last_error()}")
    pi = PROCESS_INFORMATION()
    current = {}

    def folders(who):
        return os.path.join(work, "auto-" + who), os.path.join(work, "data-" + who)

    def start(who, poll_ms="3600000"):
        auto, data = folders(who)
        os.makedirs(auto, exist_ok=True)
        os.makedirs(os.path.join(data, "meetings"), exist_ok=True)
        names = ["HOTKEY", "SCREENSHOT_HOTKEY", "FULL_SCREENSHOT_HOTKEY", "STEALTH_HOTKEY", "SCREEN_ASSIST_HOTKEY", "IMPROVE_SOLUTION_HOTKEY", "CLEAR_CHAT_HOTKEY", "SETTINGS_HOTKEY"]
        names += ["OVERLAY_%s_HOTKEY" % n for n in ("TOGGLE", "LEFT", "RIGHT", "UP", "DOWN", "SCROLL_UP", "SCROLL_DOWN", "OPACITY_DOWN", "OPACITY_UP", "RESET")]
        settings = {n: "" for n in names}
        settings["shortcutVersion"] = "2"
        # Another key than the other scripts: a shortcut belongs to one program at a time.
        settings["STEALTH_HOTKEY"] = "Ctrl+Alt+Shift+F18"
        json.dump(settings, open(os.path.join(data, "settings.json"), "w"))
        if not os.path.exists(os.path.join(data, "workbench-settings.json")):
            json.dump({"focusHotkey": "", "repoFolders": []}, open(os.path.join(data, "workbench-settings.json"), "w"))
        env = dict(os.environ, COMMIT_BIRD_AUTOMATION=auto, COMMIT_BIRD_DATA_DIR=data, AGENT_PROVIDER="openai", AGENT_API_KEY="mock", STT_PROVIDER="openai", STT_PROVIDER_API_KEY="mock",
                   COMMIT_BIRD_OPENAI_BASE_URL="http://127.0.0.1:9/v1", COMMIT_BIRD_GROQ_BASE_URL="http://127.0.0.1:9/openai/v1",
                   COMMIT_BIRD_GH=os.path.join(gh_dir, "gh.exe"), FAKE_GH_STATE=state_file, FAKE_GH_LOG=log_file, COMMIT_BIRD_SHARED_POLL_MS=poll_ms)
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
            sys.exit(f"cannot start the app: {ctypes.get_last_error()}")
        current["who"] = who
        s = wait(lambda s: s.get("overlayRect"), 20)
        check(f"the app of {who} runs on the hidden desktop", bool(s.get("overlayRect")), s)
        return s

    def stop():
        cmd("quit")
        if kernel32.WaitForSingleObject(wt.HANDLE(pi.hProcess), 8000) != 0:
            kernel32.TerminateProcess(wt.HANDLE(pi.hProcess), 0)

    def cmd(line):
        with open(os.path.join(folders(current["who"])[0], "commands.txt"), "a", encoding="utf8") as f:
            f.write(line + chr(10))

    def state():
        for _ in range(30):
            try:
                return json.load(open(os.path.join(folders(current["who"])[0], "state.json"), encoding="utf8"))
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

    def main_window():
        """The main window: the visible one that is not always on top."""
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

    def resize(w, h):
        user32.SetWindowPos(main_window(), None, 0, 0, w, h, 0x2 | 0x4 | 0x10)

    def click(x, y):
        for msg, held, pause in ((0x0200, 0, 0.15), (0x0201, 1, 0.1), (0x0202, 0, 0.4)):
            user32.PostMessageW(main_window(), msg, held, (int(y) & 0xFFFF) << 16 | (int(x) & 0xFFFF))
            time.sleep(pause)

    def middle(name):
        x, y, w, h = state()["probes"][name]
        return x + w / 2, y + h / 2

    def reveal_card(name):
        """The wheel over the column of a card until all of it is in the visible part of the page."""
        def in_view(s):
            (_, y, _, h), (_, top, _, height) = s["probes"][name], s["probes"]["page"]
            return y + h <= top + height
        for _ in range(30):
            s = state()
            if in_view(s):
                return True
            x, _ = middle(name)
            at = wt.POINT(int(x), int(s["probes"]["page"][1] + 200))
            user32.PostMessageW(main_window(), 0x0200, 0, at.y << 16 | at.x)
            user32.ClientToScreen(main_window(), ctypes.byref(at))
            user32.PostMessageW(main_window(), 0x020A, ctypes.c_uint32((-120 & 0xFFFF) << 16).value, (at.y & 0xFFFF) << 16 | (at.x & 0xFFFF))
            time.sleep(0.3)
        return False

    def in_one_row(columns):
        """Four columns of one size with the same top, each to the right of the one before."""
        return len(columns) == 4 and len({tuple(c[1:]) for c in columns}) == 1 and all(a[0] + a[2] < b[0] for a, b in zip(columns, columns[1:]))

    def notice(s):
        return (s.get("notice") or {}).get("text", "")

    def tickets(s=None):
        return {t["number"]: t for t in (s or state())["shared"]["tickets"]}

    def loc(issue, s=None):
        """The local number of the ticket for an issue (each PC numbers its tickets itself)."""
        return next(n for n, t in tickets(s).items() if t["issue"] == issue)

    def drafts(s=None):
        return {t["number"]: t for t in (s or state())["shared"]["localDrafts"]}

    def idle(s=None):
        return not (s or state())["github"]["work"]

    def do(line, pred=None, timeout=10):
        """A command, then wait until the predicate holds and no GitHub call runs."""
        cmd(line)
        time.sleep(0.4)
        return wait(lambda s: idle(s) and (pred(s) if pred else True), timeout)

    def ok_if(name, pred, s=None, detail=None):
        s = s or state()
        try:
            good = bool(pred(s))
        except Exception as e:
            good, detail = False, repr(e)
        check(name, good, detail if detail is not None else (notice(s), s.get("shared")))
        return s

    def make_tickets(who, specs, workspace, project, repo_id):
        """Draft tickets as files, like the app writes them (no AI is called)."""
        data = folders(who)[1]
        os.makedirs(os.path.join(data, "tickets"), exist_ok=True)
        for n, title, status, approved in specs:
            t = {"id": uuid(n), "number": n, "title": title, "description": f"Description of {title}. Mention @someone and see #12, fixes #3.", "acceptance": [f"{title} works"], "questions": ["Which browsers?"],
                 "excerpt": EXCERPT[n], "status": status, "workspace": workspace, "projectId": project, "repositories": [{"repositoryId": repo_id, "purpose": "change"}], "meetingId": MEETING,
                 "meetingTitle": MEETING_TITLE, "createdAt": 1764234000000, "updatedAt": 1764234000000, "revision": 1, "approval": {"at": 1, "revision": 1} if approved else None}
            json.dump(t, open(os.path.join(data, "tickets", t["id"] + ".json"), "w"))

    def stored(who, name):
        path = os.path.join(folders(who)[1], name)
        data = json.load(open(path, encoding="utf8"))
        return data.get(name.split(".")[0], data) if isinstance(data, dict) else data

    def setup(who, with_folder):
        """A GitHub workspace, a project with the board repository and acme/api."""
        start(who)
        cmd("add-workspace org acme " + who)
        wait(lambda s: any(w["name"] == "acme" for w in s["workspaces"]))
        cmd("page projects")
        cmd("add-project Platform")
        wait(lambda s: any(p["name"] == "Platform" for p in s["projects"]))
        cmd("board-repository " + BOARD)
        if with_folder:
            os.makedirs(os.path.join(work, "code", PATHWORD, "api", ".git"), exist_ok=True)
            open(os.path.join(work, "code", PATHWORD, "api", ".git", "HEAD"), "w").write("ref: refs/heads/main" + chr(10))
            open(os.path.join(work, "code", PATHWORD, "api", ".git", "config"), "w").write('[remote "origin"]' + chr(10) + chr(9) + "url = https://github.com/acme/api.git" + chr(10))
            cmd("add-folder " + os.path.join(work, "code", PATHWORD))
            cmd("find-repositories")
            wait(lambda s: s.get("found"), 10)
            cmd("add-found")
        else:
            cmd("add-repository acme/api")
        wait(lambda s: s["projects"] and s["projects"][0]["repositories"] and s["projects"][0]["boardRepository"] == BOARD)
        stop()

    def ids_of(who):
        workspaces = json.load(open(os.path.join(folders(who)[1], "workspaces.json"), encoding="utf8"))
        workspaces = workspaces.get("workspaces", workspaces) if isinstance(workspaces, dict) else workspaces
        projects = json.load(open(os.path.join(folders(who)[1], "projects.json"), encoding="utf8"))
        projects = projects.get("projects", projects) if isinstance(projects, dict) else projects
        return workspaces[0]["id"], projects[0]["id"], projects[0]["repositories"][0]["id"]

    def scan(markers):
        """Where the markers are: in the state file or the log of the fake."""
        blob = open(state_file, encoding="utf8").read() + (open(log_file, encoding="utf8").read() if os.path.exists(log_file) else "")
        return [m for m in markers if m in blob]

    try:
        # ---- set up two people with their own data folders
        for who, folder in (("alice", True), ("bob", False)):
            setup(who, folder)
        for who in ("alice", "bob"):
            workspace, project, repo_id = ids_of(who)
            ids = (workspace, project, repo_id)
            if who == "alice":
                make_tickets("alice", [(1, "Fix login", "todo", True), (2, "Add export", "todo", True), (3, "Speed up search", "todo", True), (4, "Public one", "todo", True), (5, "Public refused", "todo", True), (6, "No access", "todo", True),
                                       (7, "Timeout case", "todo", True), (8, "Race case", "todo", True), (9, "Taken case", "todo", True)], *ids)
                json.dump({"id": MEETING, "title": MEETING_TITLE, "startedAt": 1764234000000, "endedAt": 1764235000000, "transcript": TRANSCRIPT, "notes": NOTES},
                          open(os.path.join(folders("alice")[1], "meetings", MEETING + ".json"), "w"))
                # The legacy meeting belongs to the same organization as its drafts.
                with open(os.path.join(folders("alice")[1], "meeting-workspaces.json"), "w") as stream:
                    json.dump({"meetings": {MEETING: workspace}}, stream)
        secrets_all = (TRANSCRIPT, NOTES, MEETING_TITLE, PATHWORD)
        marks = secrets_all + tuple(EXCERPT[n] for n in range(1, 12))

        # ================= alice: drafts never leave the PC
        s = start("alice")
        time.sleep(1.5)
        check("nothing calls gh at start", gh_log() == [], gh_log())
        cmd("page board")
        s = wait(lambda s: s["page"] == "Board")
        ok_if("a draft says it is only on this PC", lambda s: all(d["where"] == "Only on this PC" for d in drafts(s).values()) and len(drafts(s)) == 9, s)
        ok_if("nothing was written or read just by opening the Board", lambda s: gh_log() == [], s)
        check("no marker text is in the fake's state or log", scan(marks) == [], scan(marks))

        # A check from the panel is never enough to send tickets after a change.
        before = len(gh_log())
        do("publish 1,1", lambda s: "selected drafts changed" in notice(s))
        check("the same draft cannot be published twice in one batch",
              not state()["shared"]["publish"] and not writes(before))
        s = do("publish 1,2", lambda s: s["shared"]["publish"]["check"] == "Private"
               and "publishBody0" in s["probes"])
        ok_if("the panel shows the issue text before sending",
              lambda s: "publishBody0" in s["probes"] and not s["shared"]["publish"]["excerpt"], s)
        data = read_state()
        data["repos"][BOARD]["private"] = False
        write_state(data)
        s = do("publish-confirm", lambda s: not s["shared"]["publish"] and "visibility" in notice(s))
        ok_if("a private board that became public gets no labels or issues",
              lambda s: "visibility" in notice(s) and not writes(before) and len(drafts(s)) == 9, s)
        data = read_state()
        data["repos"][BOARD]["private"] = True
        write_state(data)

        # ---- Publish: confirm panel that names the destination, the account, the count
        before = len(gh_log())
        s = do("publish 1,2", lambda s: s["shared"]["publish"] and s["shared"]["publish"]["check"], 10)
        d = s["shared"]["publish"]
        ok_if("the panel names owner/name, the account, the count and says private", lambda s: d["repo"] == BOARD and d["account"] == "alice" and d["tickets"] == [1, 2] and d["check"] == "Private", s, d)
        check("opening it only read the repository", len(writes(before)) == 0 and any(c["args"][-1] == "repos/" + BOARD for c in reads(before)), gh_log()[before:])
        s = do("publish-confirm", lambda s: not s["shared"]["publish"] and 1 in tickets(s) and 2 in tickets(s), 15)
        t = tickets(s)
        ok_if("both tickets are shared issues 1 and 2 of the board, alice owns nothing yet", lambda s: (t[1]["issue"], t[2]["issue"], t[1]["repository"]) == (1, 2, BOARD) and t[1]["owner"] is None, s, t)
        ok_if("Shared marks show the number and owner as text", lambda s: t[1]["where"] == "Shared #1 · no owner yet", s, t[1]["where"])
        w = writes(before)
        shapes = sorted((c["args"][2], c["args"][-1]) for c in w)
        check("the writes are 5 labels and 2 issues, through stdin, nothing else", shapes == sorted([("POST", f"repos/{BOARD}/labels")] * 5 + [("POST", f"repos/{BOARD}/issues")] * 2) and all("--input" in c["args"] and not c.get("refused") for c in w), shapes)
        check("nothing private reached the fake: no transcript, notes, meeting title, path or excerpt", scan(marks) == [], scan(marks))
        body = issue_of(BOARD, 1)["body"]
        check("the issue holds the marker and neutralised text", "<!-- commit-bird:v1" in body and "@someone" not in body and "fixes #3" not in body and "Fixes" not in body, body[:300])
        check("labels are commit-bird and exactly one status", sorted(issue_of(BOARD, 1)["labels"]) == ["commit-bird", "commit-bird: todo"], issue_of(BOARD, 1)["labels"])
        n = len(gh_log())
        time.sleep(3)
        check("no write or read happens by itself afterwards", len(gh_log()) == n, gh_log()[n:])

        # ---- the excerpt only when asked
        s = do("publish 3", lambda s: s["shared"]["publish"] and s["shared"]["publish"]["check"])
        do("publish-excerpt 3")
        do("publish-confirm", lambda s: 3 in tickets(s), 15)
        check("with the box ticked the excerpt of that ticket (only) goes along", EXCERPT[3] in issue_of(BOARD, 3)["body"] and not scan([EXCERPT[n] for n in (1, 2, 4, 5, 6, 7, 8, 9)] + list(secrets_all)), scan(marks))
        stop()

        # ================= bob sees it and moves it
        s = start("bob")
        cmd("page board")
        wait(lambda s: s["page"] == "Board")
        before = len(gh_log())
        s = do("refresh-board", lambda s: len(tickets(s)) == 3, 15)
        t = tickets(s)
        ok_if("bob sees the three shared tickets, numbered on his PC, owner as text", lambda s: sorted(x["issue"] for x in t.values()) == [1, 2, 3] and all(x["where"].startswith("Shared #") for x in t.values()), s, t)
        ok_if("they come without approval and under the project, with the change repository", lambda s: all(not x["approved"] for x in t.values()) and all(len(tk["repositories"]) == 1 for tk in s["tickets"]) and {tk["project"] for tk in s["tickets"]} == {"Platform"}, s)
        check("the read made no write", len(writes(before)) == 0, writes(before))
        one = loc(1)
        s = do(f"move-ticket {one} IN PROGRESS")
        ok_if("moving an unapproved ticket is refused here, before GitHub", lambda s: "Approve the ticket" in notice(s) and tickets(s)[one]["status"] == "TODO", s)
        n = len(gh_log())
        do(f"approve {one}")
        data = read_state()
        data["repos"][BOARD]["permissions"]["bob"] = "read"
        write_state(data)
        s = do(f"move-ticket {one} IN PROGRESS", lambda s: "triage access" in notice(s))
        ok_if("a previous write role cannot authorize a move after demotion",
              lambda s: "triage access" in notice(s) and tickets(s)[one]["status"] == "TODO"
              and not writes(n), s)
        data = read_state()
        data["repos"][BOARD]["permissions"]["bob"] = "write"
        write_state(data)
        s = do(f"move-ticket {one} IN PROGRESS", lambda s: tickets(s)[one]["status"] == "IN PROGRESS", 15)
        ok_if("bob starts it: column, owner bob, and the branch warning (ticket-1-speed-up exists in acme/api, ticket-12 is another ticket)", lambda s: tickets(s)[one]["owner"] == "bob" and "The branch ticket-1-speed-up already exists in acme/api." in notice(s) and "ticket-12" not in notice(s), s)
        issue = issue_of(BOARD, 1)
        check("on GitHub: assignee bob, one status label, still open", issue["assignees"] == ["bob"] and "commit-bird: in progress" in issue["labels"] and "commit-bird: todo" not in issue["labels"] and issue["state"] == "open", issue)
        w = writes(n)
        check("one PATCH of that issue, body through stdin", [(c["args"][2], c["args"][-1]) for c in w] == [("PATCH", f"repos/{BOARD}/issues/1")], w)

        # ---- who has what, beside the Board: from the start only where the four columns fit too
        def board(people, width, act):
            """The Board after something was done, once it was laid out for this width with the people or without."""
            act()
            def right(s):
                x, _, w, _ = s["probes"]["boardOwners" if people else "page"]
                return abs(x + w - width) <= 1
            return wait(lambda s: in_one_row(s["boardLayout"]["columns"]) and ("boardOwners" in s["probes"]) == people and right(s), 4)

        def is_board(people, fits):
            return lambda s: ("boardOwners" in s["probes"]) == people and in_one_row(s["boardLayout"]["columns"]) and (s["boardLayout"]["overflow"] == 0) == fits

        place = lambda s: (s["boardLayout"], s["probes"].get("boardOwners"))
        press = lambda: click(*middle("boardPeople"))
        s = board(True, 1500, lambda: resize(1500, 800))
        ok_if("in a wide window the people are beside the four columns", is_board(True, True), s, place(s))
        s = board(False, 1280, lambda: resize(1280, 800))
        ok_if("at 1280 they are not, and the four columns are in one row", is_board(False, True), s, place(s))
        s = board(True, 1280, press)
        ok_if("the button opens them: still one row, which scrolls sideways", lambda s: is_board(True, False)(s) and s["boardLayout"]["columns"][0][2] >= 208, s, place(s))
        s = board(True, 940, lambda: resize(940, 620))
        ok_if("they stay open in a narrow window", lambda s: is_board(True, False)(s) and s["probes"]["boardOwners"][0] + s["probes"]["boardOwners"][2] <= 941, s, place(s))
        s = board(False, 940, press)
        ok_if("the button closes them there", is_board(False, False), s, place(s))
        s = board(False, 1500, lambda: resize(1500, 800))
        ok_if("... and what was chosen stays in a wide window", is_board(False, True), s, place(s))
        stop()

        # ================= alice sees the move, and her approval rules
        start("alice")
        cmd("page board")
        wait(lambda s: s["page"] == "Board")
        before = len(gh_log())
        s = do("refresh-board", lambda s: tickets(s)[1]["status"] == "IN PROGRESS", 15)
        ok_if("alice sees ticket 1 in progress with owner bob", lambda s: tickets(s)[1]["owner"] == "bob" and "owner bob" in tickets(s)[1]["where"], s)
        ok_if("a change from GitHub is a new revision and drops her approval", lambda s: not tickets(s)[1]["approved"] and tickets(s)[1]["revision"] == 2 and tickets(s)[2]["approved"], s, tickets(s)[1])
        check("the read made no write", len(writes(before)) == 0, writes(before))
        n = len(gh_log())
        s = do("refresh-board")
        again = gh_log()[n:]
        check("a second Refresh is conditional (If-None-Match) and costs nothing", any("If-None-Match" in " ".join(c["args"]) for c in again) and "Nothing changed" in notice(s), again)

        # ---- merge rules
        s = do("edit 2|Add export v2", lambda s: tickets(s)[2]["changedHere"])
        s = do("refresh-board")
        ok_if("local changed, remote unchanged: no conflict, a Save is offered", lambda s: tickets(s)[2]["changedHere"] and not tickets(s)[2]["conflict"] and tickets(s)[2]["title"] == "Add export v2", s)
        s = do("save-shared 2", lambda s: not tickets(s)[2]["changedHere"], 15)
        check("Save to GitHub wrote the title", issue_of(BOARD, 2)["title"].startswith("Add export v2"), issue_of(BOARD, 2)["title"])
        edit_issue(BOARD, 2, title="Edited on GitHub")
        s = do("refresh-board", lambda s: tickets(s)[2]["title"] == "Edited on GitHub", 15)
        ok_if("remote changed, local unchanged: take theirs, approval dropped", lambda s: not tickets(s)[2]["approved"] and not tickets(s)[2]["changedHere"], s)
        do("approve 2")
        do("edit 2|Mine", lambda s: tickets(s)[2]["title"] == "Mine")
        edit_issue(BOARD, 2, title="Theirs")
        s = do("refresh-board", lambda s: tickets(s)[2]["conflict"], 15)
        ok_if("both changed: a conflict, field by field", lambda s: tickets(s)[2]["conflict"] == ["Title"] and "Conflict" in tickets(s)[2]["marks"], s)
        n = len(gh_log())
        do("save-shared 2")
        do("move-ticket 2 REVIEW")
        ok_if("nothing is saved or moved silently while the conflict stands", lambda s: len(writes(n)) == 0 and issue_of(BOARD, 2)["title"] == "Theirs", s)
        s = do("resolve 2 mine", lambda s: not tickets(s)[2]["conflict"])
        ok_if("keep mine: my title is offered as a save", lambda s: tickets(s)[2]["title"] == "Mine" and tickets(s)[2]["changedHere"], s)
        do("save-shared 2", lambda s: not tickets(s)[2]["changedHere"], 15)
        check("... and then it is on GitHub", issue_of(BOARD, 2)["title"].startswith("Mine"), issue_of(BOARD, 2)["title"])
        do("edit 2|Mine again", lambda s: tickets(s)[2]["title"] == "Mine again")
        edit_issue(BOARD, 2, title="Theirs again")
        do("refresh-board", lambda s: tickets(s)[2]["conflict"], 15)
        # This time by mouse, in the ticket.
        wait(lambda s: "card2" in s["probes"], 4)
        check("the wheel brings the card into view", reveal_card("card2"), state()["probes"].get("card2"))
        x, y = middle("card2")
        for msg, held in [(0x200, 0), (0x204, 2), (0x205, 0)]:
            user32.PostMessageW(main_window(), msg, held, (int(y) << 16) | int(x))
            time.sleep(0.15)
        s = wait(lambda s: "cardDelete" in s["probes"], 4)
        ok_if("shared card offers local deletion", lambda s: "cardDelete" in s["probes"] and not s["boardLayout"]["openTicket"], s)
        click(*middle("cardDelete"))
        wait(lambda s: "dialogCancel" in s["probes"], 4)
        click(*middle("dialogCancel"))
        s = wait(lambda s: "dialogCancel" not in s["probes"], 4)
        ok_if("cancel leaves the shared ticket and conflict intact", lambda s: tickets(s)[2]["conflict"], s)
        click(*middle("card2"))
        s = wait(lambda s: "conflictTheirs" in s["probes"], 4)
        ok_if("the ticket shows both versions with a button for each", lambda s: {"conflictKeep", "conflictTheirs"} <= set(s["probes"]) and "ticketNext" not in s["probes"], s, sorted(s["probes"]))
        ok_if("... and the menu of the ticket is there without the bar", lambda s: "ticketMore" in s["probes"], s, sorted(s["probes"]))
        click(*middle("ticketMore"))
        s = wait(lambda s: "ticketDelete" in s["probes"], 4)
        ok_if("... with everything in it", lambda s: "ticketDelete" in s["probes"], s, sorted(s["probes"]))
        click(*middle("ticketMore"))
        wait(lambda s: "ticketDelete" not in s["probes"], 4)
        click(*middle("conflictTheirs"))
        s = wait(lambda s: not tickets(s)[2]["conflict"] and "conflictTheirs" not in s["probes"], 4)
        click(*middle("ticketBack"))
        wait(lambda s: not s["boardLayout"]["openTicket"], 4)
        ok_if("take theirs: GitHub's title, approval dropped", lambda s: tickets(s)[2]["title"] == "Theirs again" and not tickets(s)[2]["approved"], s)

        # ---- owner race: bob wins between alice's write and her re-read
        do("publish 8", lambda s: s["shared"]["publish"] and s["shared"]["publish"]["check"])
        do("publish-confirm", lambda s: 8 in tickets(s), 15)
        number = tickets()[8]["issue"]
        data = read_state()
        data["hooks"].append({"method": "PATCH", "path": f"repos/{BOARD}/issues/{number}", "nth": 1, "mutate": {"repo": BOARD, "number": number, "set": {"assignees": ["bob"]}}})
        write_state(data)
        s = do("move-ticket 8 IN PROGRESS", lambda s: "took this ticket first" in notice(s), 15)
        ok_if("someone else won the race: alice gives way and says so", lambda s: tickets(s)[8]["owner"] == "bob" and "bob took this ticket first" in notice(s), s)

        # ---- owner refused, then taken over
        do("publish 9", lambda s: s["shared"]["publish"] and s["shared"]["publish"]["check"])
        do("publish-confirm", lambda s: 9 in tickets(s), 15)
        number = tickets()[9]["issue"]
        edit_issue(BOARD, number, assignees=["bob"])
        n = len(gh_log())
        s = do("move-ticket 9 IN PROGRESS", lambda s: s["shared"]["assignedTo"].get("9") == "bob", 15)
        ok_if("assigned to someone else: refused, naming the login, no write", lambda s: "bob already has this ticket" in notice(s) and len(writes(n)) == 0 and tickets(s)[9]["status"] == "TODO", s)
        s = do("take-over 9", lambda s: tickets(s)[9]["status"] == "IN PROGRESS", 15)
        ok_if("Take over is a separate action: owner is alice now", lambda s: tickets(s)[9]["owner"] == "alice" and issue_of(BOARD, number)["assignees"] == ["alice"], s)

        # ---- stop sharing and Open on GitHub
        clipboard = user32.GetClipboardSequenceNumber()
        s = do("copy-link 9")
        check("an automated run leaves the clipboard of the person alone", user32.GetClipboardSequenceNumber() == clipboard)
        ok_if("Open on GitHub copies the link, no browser", lambda s: s["shared"]["copied"] == f"https://github.com/{BOARD}/issues/{number}", s)
        do("stop-sharing 9", lambda s: 9 not in tickets(s))
        s = do("refresh-board")
        ok_if("a stopped ticket is not brought back, and the issue stays", lambda s: 9 not in tickets(s) and 9 in drafts(s) and issue_of(BOARD, number)["state"] == "open", s)

        # ---- public refusal, no access
        do("board-repository acme/open")
        s = do("publish 5", lambda s: s["shared"]["publish"] and s["shared"]["publish"]["check"])
        ok_if("a public repository says so", lambda s: s["shared"]["publish"]["check"] == "Public", s)
        n = len(gh_log())
        s = do("publish-confirm")
        ok_if("public refuses without the tick, nothing written", lambda s: "is public" in notice(s) and len(writes(n)) == 0 and s["shared"]["publish"], s)
        do("publish-understood on")
        s = do("publish-excerpt 5", lambda s: s["shared"]["publish"]["excerpt"] == [5])
        ok_if("adding speech to a public issue resets consent",
              lambda s: not s["shared"]["publish"]["understood"] and not writes(n), s)
        do("publish-confirm", lambda s: "is public" in notice(s))
        check("the earlier consent cannot send a changed public issue", not writes(n))
        do("publish-excerpt 5", lambda s: not s["shared"]["publish"]["excerpt"])
        do("publish-understood on")
        do("publish-confirm", lambda s: not s["shared"]["publish"] and 5 in tickets(s), 15)
        check("with the tick it is published, to acme/open only", [i["title"] for i in read_state()["repos"]["acme/open"]["issues"]] == ["Public refused"], read_state()["repos"]["acme/open"]["issues"])
        do("board-repository acme/secret")
        s = do("publish 6", lambda s: s["shared"]["publish"] and s["shared"]["publish"]["check"])
        n = len(gh_log())
        s = do("publish-confirm")
        ok_if("no access refuses, nothing written", lambda s: s["shared"]["publish"]["check"] == "NoAccess" and len(writes(n)) == 0, s)
        do("publish-cancel", lambda s: not s["shared"]["publish"])
        do("board-repository " + BOARD)

        # ---- Meeting focus: no read, no write, messages held
        do("focus", lambda s: s["focusActive"])
        n = len(gh_log())
        for line in ("refresh-board", "publish 6", "save-shared 2", "move-ticket 1 REVIEW", "take-over 8"):
            do(line)
        s = state()
        ok_if("during focus nothing was read or written", lambda s: len(gh_log()) == n and not s["shared"]["publish"], s, gh_log()[n:])
        ok_if("... and the messages are held", lambda s: len(s["heldMessages"]) >= 1, s)
        s = do("leave-focus", lambda s: not s["focusActive"])
        ok_if("leaving focus shows one summary of what was held", lambda s: s["heldMessages"] == [] and "While Meeting focus was on" in notice(s), s)

        # ---- a write that timed out after it reached GitHub is not repeated
        do("page board")
        data = read_state()
        data["faults"].append({"method": "POST", "path": f"repos/{BOARD}/issues", "phase": "after", "kind": "unreachable", "times": 1})
        write_state(data)
        count = len(read_state()["repos"][BOARD]["issues"])
        n = len(gh_log())
        do("publish 7", lambda s: s["shared"]["publish"] and s["shared"]["publish"]["check"])
        s = do("publish-confirm", lambda s: "may have reached GitHub" in notice(s), 15)
        time.sleep(3)
        posts = [c for c in writes(n) if c["args"][-1] == f"repos/{BOARD}/issues"]
        ok_if("the failure is shown and the issue exists on GitHub", lambda s: "may have reached GitHub" in notice(s) and len(read_state()["repos"][BOARD]["issues"]) == count + 1 and 7 not in tickets(s), s)
        check("it was sent once: nothing retried by itself", len(posts) == 1, posts)
        # Push the issue beyond the normal three pages. A partial result must
        # not be mistaken for proof that the earlier POST failed.
        data = read_state()
        filler = [dict(number=2000 + i, title="Other", body="", state="open",
                       labels=["commit-bird"], updated_at="2099-01-01T00:00:00Z")
                  for i in range(1000)]
        data["repos"][BOARD]["issues"].extend(filler)
        write_state(data)
        retry = len(gh_log())
        do("publish 7", lambda s: s["shared"]["publish"] and s["shared"]["publish"]["check"])
        s = do("publish-confirm", lambda s: "incomplete issue list" in notice(s), 20)
        ok_if("an incomplete search cannot create a second issue",
              lambda s: "incomplete issue list" in notice(s) and 7 not in tickets(s) and not writes(retry), s)
        data = read_state()
        data["repos"][BOARD]["issues"] = data["repos"][BOARD]["issues"][:count + 1] + filler[:305]
        write_state(data)
        do("publish 7", lambda s: s["shared"]["publish"] and s["shared"]["publish"]["check"])
        s = do("publish-confirm", lambda s: 7 in tickets(s), 15)
        ok_if("the retry links the issue on page four without another write",
              lambda s: 7 in tickets(s) and "already there" in notice(s) and not writes(retry)
              and len(read_state()["repos"][BOARD]["issues"]) == count + 306, s)
        data = read_state()
        data["repos"][BOARD]["issues"] = data["repos"][BOARD]["issues"][:count + 1]
        write_state(data)

        # ---- access removed hides the cache
        stop()
        start("bob")
        cmd("page board")
        do("refresh-board", lambda s: len(tickets(s)) >= 4, 15)
        shown = len(tickets())
        data = read_state()
        data["repos"][BOARD]["permissions"].pop("bob")
        write_state(data)
        s = do("refresh-board", lambda s: s["shared"]["hidden"] > 0, 15)
        ok_if("access ended: its cached tickets are hidden, not deleted", lambda s: s["shared"]["hidden"] == shown and not [t for t in s["tickets"] if t["title"]] and len(tickets(s)) == shown, s, s["shared"]["error"])
        ok_if("... and the Board says so", lambda s: "cannot see" in (s["shared"]["error"] or ""), s)
        s = do("remove-hidden", lambda s: s["shared"]["hidden"] == 0)
        ok_if("a button removes them", lambda s: len(tickets(s)) == 0, s)
        data = read_state()
        data["repos"][BOARD]["permissions"]["bob"] = "write"
        write_state(data)
        s = do("refresh-board", lambda s: len(tickets(s)) >= 4, 15)
        ok_if("when access is back, they are read again", lambda s: len(tickets(s)) >= 4, s)

        # ---- the periodic read: only while the Board is open, after a Refresh, never in focus
        stop()
        start("bob", poll_ms="1500")
        n = len(gh_log())
        cmd("page board")
        time.sleep(4)
        check("no periodic read before Refresh or Publish was pressed", len(gh_log()) == n, gh_log()[n:])
        do("refresh-board")
        n = len(gh_log())
        edit_issue(BOARD, 1, title="Changed while open")
        s = wait(lambda s: any(t["title"] == "Changed while open" for t in tickets(s).values()), 8)
        ok_if("while the Board is open it reads again by itself, and writes nothing", lambda s: any(t["title"] == "Changed while open" for t in tickets(s).values()) and len(writes(n)) == 0, s)
        do("page settings", lambda s: s["page"] == "Settings")
        n = len(gh_log())
        time.sleep(4)
        check("with another page open it does not read", len(gh_log()) == n, gh_log()[n:])
        do("page board", lambda s: s["page"] == "Board")
        do("focus", lambda s: s["focusActive"])
        n = len(gh_log())
        time.sleep(4)
        check("in Meeting focus it does not read", len(gh_log()) == n, gh_log()[n:])
        do("leave-focus", lambda s: not s["focusActive"])
        stop()

        # ---- safety of the whole run
        calls = gh_log()
        shapes = set()
        for c in calls:
            a = c["args"]
            if a[0] == "api" and "GET" not in a:
                shapes.add((a[2], "/".join(a[-1].split("/")[:3] + ["N" if p.isdigit() else p for p in a[-1].split("/")[3:]])))
        check("every write is one of the three allowed shapes", shapes <= {("POST", f"repos/acme/board/issues"), ("POST", "repos/acme/board/labels"), ("PATCH", "repos/acme/board/issues/N"), ("POST", "repos/acme/open/issues"), ("POST", "repos/acme/open/labels")}, shapes)
        check("the fake refused nothing", not [c for c in calls if c.get("refused")], [c for c in calls if c.get("refused")])
        tokens_found = []
        for root, _, files in os.walk(work):
            for f in files:
                p = os.path.join(root, f)
                if f.endswith(".exe") or "gh-" in f:
                    continue
                try:
                    text = open(p, encoding="utf8", errors="ignore").read()
                except OSError:
                    continue
                if ALICE_TOKEN in text or BOB_TOKEN in text:
                    if os.path.basename(p) != "fake-gh-scenario.json":
                        tokens_found.append(p)
        check("no token is in any file (data folders, automation state, state or log of the fake)", not tokens_found, tokens_found)
    finally:
        try:
            kernel32.TerminateProcess(wt.HANDLE(pi.hProcess), 0)
        except Exception:
            pass
        user32.CloseDesktop(desktop)
    failed = results.count(False)
    print(f"\n{results.count(True)} passed, {failed} failed")
    sys.exit(1 if failed else 0)


main()
