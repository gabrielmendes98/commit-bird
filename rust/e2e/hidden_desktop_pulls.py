"""Runs the app on a hidden Windows desktop against a stateful fake GitHub, local bare repositories and
fake coding CLIs (the app side of pull requests and reviews, docs/PULL_REQUESTS.md).

Checks: nothing is written without a press (page open, Refresh, the periodic read, Meeting focus on and
off, a review that says ready), one press makes one draft per Change repository, a second repository
that fails leaves the first one done and Try again does only what is left, no answer is looked for
before anything is sent again, the ticket goes to REVIEW and DONE only when every repository is there,
a shared ticket is only offered DONE, the REVIEW move waits for a running call of the Board, a Board
refresh and a create do not block each other, reviews by the other CLI, cancel, a post as a comment
with exactly the text of the dialog, the accounts, and that no meeting text, folder or token gets out.
Pair programming: off at first, the findings of a review go to a new terminal of the CLI that wrote the
code or are copied for the person, and an open question of that CLI is never answered by the app.

The real `gh`, `claude` and `codex` are never started: the app gets the fakes through COMMIT_BIRD_GH,
COMMIT_BIRD_CLAUDE and COMMIT_BIRD_CODEX, and with COMMIT_BIRD_DATA_DIR set nothing else can be used. git runs
with the settings of a folder in <workdir>. Nothing appears on the screen, the real mouse and keyboard
are never touched (the automation file, and at the end presses that are posted as messages to the window
on the hidden desktop), the clipboard is left alone (it belongs to the person at
this PC), and no network address is used.
usage: python hidden_desktop_pulls.py <app.exe> <commit-bird-fake-gh.exe> <workdir>
(commit-bird-fake-cli.exe must be next to commit-bird-fake-gh.exe)
"""
import ctypes, ctypes.wintypes as wt, json, os, shutil, stat, subprocess, sys, time

app, fake, work = (os.path.abspath(p) for p in sys.argv[1:4])
user32, kernel32 = ctypes.WinDLL("user32", use_last_error=True), ctypes.WinDLL("kernel32", use_last_error=True)
user32.CreateDesktopW.restype = wt.HANDLE
user32.CreateDesktopW.argtypes = [wt.LPCWSTR, wt.LPCWSTR, ctypes.c_void_p, wt.DWORD, wt.DWORD, ctypes.c_void_p]
user32.SetThreadDesktop.argtypes = [wt.HANDLE]
user32.CloseDesktop.argtypes = [wt.HANDLE]
user32.PostMessageW.argtypes = [wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM]
user32.GetWindowLongW.argtypes = [wt.HWND, ctypes.c_int]
user32.IsWindowVisible.argtypes = [wt.HWND]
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


DESKTOP = f"commit-bird-hidden-pulls-{os.getpid()}"
BOARD = "acme/board"
NAMES = ("api", "web")
TOKEN_WORD = "fake_token"  # in both tokens of the standard scenario
# Texts of the meeting and a word in every folder. None of them may get out.
EXCERPT, MEETING_TITLE, QUESTION, PATHWORD = "EXCERPT-SECRET-5512", "MEETING-TITLE-SECRET-5512", "QUESTION-SECRET-5512", "PATHSECRET5512"
MARKS = (EXCERPT, MEETING_TITLE, QUESTION, PATHWORD, TOKEN_WORD)
results = []


def check(name, ok, detail=""):
    results.append(bool(ok))
    print(("PASS " if ok else "FAIL ") + name + (f"  [{str(detail)[:1500]}]" if not ok else ""), flush=True)


def uuid(n):
    return f"55555555-5555-4555-8555-{n:012d}"


def text_hash(text):
    """FNV-1a, 64 bit, as `sessions::text_hash`."""
    value = 0xCBF29CE484222325
    for byte in text.encode("utf8"):
        value = ((value ^ byte) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return f"{value:016x}"


def writable(remove, path, _):
    """git makes its objects read-only, and Windows does not delete such a file."""
    os.chmod(path, stat.S_IWRITE)
    remove(path)


def main():
    if os.path.exists(work):
        shutil.rmtree(work, onerror=writable)
    data, auto, tools, code = (os.path.join(work, name) for name in ("data", "auto", "tools", PATHWORD))
    for folder in (data, auto, code, os.path.join(tools, "gh"), os.path.join(tools, "claude"), os.path.join(tools, "codex")):
        os.makedirs(folder)
    fake_cli = os.path.join(os.path.dirname(fake), "commit-bird-fake-cli.exe")
    gh, claude, codex = (os.path.join(tools, name, name + ".exe") for name in ("gh", "claude", "codex"))
    shutil.copy(fake, gh)
    for program in (claude, codex):
        shutil.copy(fake_cli, program)
    scenario = subprocess.run([fake, "--dump-scenario", "workbench"], capture_output=True, text=True, check=True).stdout
    open(os.path.join(tools, "gh", "fake-gh-scenario.json"), "w", encoding="utf8").write(scenario)
    state_file, log_file = os.path.join(work, "ghstate.json"), os.path.join(work, "ghlog.jsonl")
    pushes = os.path.join(work, "pushes.txt")

    # ---------- git, with a made-up person and the settings of this folder only
    home = os.path.join(work, "home")
    os.makedirs(home)
    open(os.path.join(home, "gitconfig"), "w").write("[user]\n\tname = Test\n\temail = test@example.invalid\n[commit]\n\tgpgsign = false\n")
    git_env = dict(os.environ, HOME=home, USERPROFILE=home, XDG_CONFIG_HOME=home, GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.path.join(home, "gitconfig"))

    def git(folder, *args):
        done = subprocess.run(["git", *args], cwd=folder, env=git_env, capture_output=True, text=True)
        if done.returncode != 0:
            raise RuntimeError(f"git {args}: {done.stderr}")
        return done.stdout.strip()

    def original(name):
        return os.path.join(code, name)

    def bare(name):
        return os.path.join(code, "remotes", name + ".git")

    def branch(n):
        return f"ticket-{n}-repair-the-login"

    def tree(n, name):
        return os.path.join(code, "sessions", f"ticket-{n}", name)

    def commit(n, name, file, text, message):
        open(os.path.join(tree(n, name), file), "w").write(text)
        git(tree(n, name), "add", ".")
        git(tree(n, name), "commit", "--quiet", "-m", message)
        return git(tree(n, name), "rev-parse", "HEAD")

    for name in NAMES:
        os.makedirs(original(name))
        os.makedirs(bare(name))
        git(bare(name), "init", "--quiet", "--bare", "-b", "main")
        git(original(name), "init", "--quiet", "-b", "main")
        open(os.path.join(original(name), "README.md"), "w").write("x\n")
        git(original(name), "add", ".")
        git(original(name), "commit", "--quiet", "-m", "first")
        git(original(name), "remote", "add", "origin", bare(name))
        git(original(name), "push", "--quiet", "-u", "origin", "main")
        git(original(name), "push", "--quiet", "origin", "main:develop")
        # Every push of the app leaves a line here.
        hook = os.path.join(original(name), ".git", "hooks", "pre-push")
        os.makedirs(os.path.dirname(hook), exist_ok=True)
        open(hook, "w", newline="\n").write(f"#!/bin/sh\necho {name} >> '{pushes.replace(os.sep, '/')}'\n")

    def pushed():
        return open(pushes).read().split() if os.path.exists(pushes) else []

    # ---------- the fake GitHub
    def read_state():
        return json.load(open(state_file, encoding="utf8"))

    def write_state(new):
        json.dump(new, open(state_file + ".tmp", "w", encoding="utf8"))
        os.replace(state_file + ".tmp", state_file)

    def github(change):
        new = read_state()
        change(new)
        write_state(new)

    def fault(method, path, phase, kind):
        github(lambda s: s["faults"].append({"method": method, "path": path, "phase": phase, "kind": kind, "times": 1}))

    def pulls_of(name, n):
        return [p for p in read_state()["repos"]["acme/" + name].get("pulls", []) if p["head"] == branch(n)]

    def merge(name, n):
        def change(s):
            for p in s["repos"]["acme/" + name]["pulls"]:
                if p["head"] == branch(n):
                    p["state"], p["merged_at"] = "closed", "2026-01-02T00:00:00Z"
        github(change)

    def repo(private, **more):
        return dict({"private": private, "permissions": {"alice": "write", "bob": "write"}, "labels": [], "issues": [], "next_number": 1, "seq": 0}, **more)

    write_state({"clock": 0, "faults": [], "hooks": [], "repos": {
        BOARD: repo(True), **{"acme/" + name: repo(name == "api", git=bare(name), next_number=4) for name in NAMES}}})

    def gh_log():
        found = [json.loads(line) for line in open(log_file, encoding="utf8") if line.strip()] if os.path.exists(log_file) else []
        for c in found:
            if isinstance(c.get("body"), str):
                c["body"] = json.loads(c["body"])
        return found

    def calls(since=0):
        return [c for c in gh_log()[since:] if c["args"][0] == "api"]

    def writes(since=0):
        return [(c["method"], c["path"]) for c in calls(since) if c["method"] != "GET"]

    def cli_steps(program, *steps):
        json.dump({"steps": list(steps)}, open(os.path.join(os.path.dirname(program), "fake-cli-scenario.json"), "w"))

    def cli_log(program):
        path = os.path.join(os.path.dirname(program), "fake-cli-log.jsonl")
        return [json.loads(line) for line in open(path, encoding="utf8")] if os.path.exists(path) else []

    def starts(program):
        return [e for e in cli_log(program) if e["event"] == "start"]

    # ---------- the app
    desktop = user32.CreateDesktopW(DESKTOP, None, None, 0, 0x10000000, None)
    if not desktop or not user32.SetThreadDesktop(desktop):
        sys.exit(f"cannot create the hidden desktop: {ctypes.get_last_error()}")
    pi = PROCESS_INFORMATION()

    def start(poll_ms="3600000", clis=("claude", "codex")):
        names = ["HOTKEY", "SCREENSHOT_HOTKEY", "FULL_SCREENSHOT_HOTKEY", "STEALTH_HOTKEY", "SCREEN_ASSIST_HOTKEY", "IMPROVE_SOLUTION_HOTKEY", "CLEAR_CHAT_HOTKEY", "SETTINGS_HOTKEY"]
        names += ["OVERLAY_%s_HOTKEY" % n for n in ("TOGGLE", "LEFT", "RIGHT", "UP", "DOWN", "SCROLL_UP", "SCROLL_DOWN", "OPACITY_DOWN", "OPACITY_UP", "RESET")]
        settings = {n: "" for n in names}
        settings["shortcutVersion"] = "2"
        settings["STEALTH_HOTKEY"] = "Ctrl+Alt+F24"
        json.dump(settings, open(os.path.join(data, "settings.json"), "w"))
        if not os.path.exists(os.path.join(data, "workbench-settings.json")):
            json.dump({"focusHotkey": "", "repoFolders": []}, open(os.path.join(data, "workbench-settings.json"), "w"))
        env = dict(os.environ, COMMIT_BIRD_AUTOMATION=auto, COMMIT_BIRD_DATA_DIR=data, AGENT_PROVIDER="openai", AGENT_API_KEY="mock", STT_PROVIDER="openai", STT_PROVIDER_API_KEY="mock",
                   COMMIT_BIRD_OPENAI_BASE_URL="http://127.0.0.1:9/v1", COMMIT_BIRD_GROQ_BASE_URL="http://127.0.0.1:9/openai/v1",
                   COMMIT_BIRD_GH=gh, FAKE_GH_STATE=state_file, FAKE_GH_LOG=log_file, COMMIT_BIRD_SHARED_POLL_MS="3600000", COMMIT_BIRD_PULLS_POLL_MS=poll_ms)
        for name in ("COMMIT_BIRD_CLAUDE", "COMMIT_BIRD_CODEX", "FAKE_CLI_SCENARIO", "FAKE_CLI_LOG"):
            env.pop(name, None)
        env.update({"COMMIT_BIRD_" + name.upper(): program for name, program in (("claude", claude), ("codex", codex)) if name in clis})
        block = ctypes.create_unicode_buffer("\0".join(f"{k}={v}" for k, v in sorted(env.items(), key=lambda kv: kv[0].upper())) + "\0\0")
        for name in ("state.json", "commands.txt"):
            if os.path.exists(os.path.join(auto, name)):
                os.remove(os.path.join(auto, name))
        si = STARTUPINFOW()
        si.cb = ctypes.sizeof(si)
        si.lpDesktop = DESKTOP
        if not kernel32.CreateProcessW(app, None, None, None, False, 0x400 | 0x08000000, block, work, ctypes.byref(si), ctypes.byref(pi)):
            sys.exit(f"cannot start the app: {ctypes.get_last_error()}")
        s = wait(lambda s: s.get("overlayRect"), 20)
        check("the app runs on the hidden desktop", bool(s.get("overlayRect")), s)
        return s

    def end_app():
        """Ends the app this script started, by its handle, if it did not end by itself."""
        if pi.hProcess and kernel32.WaitForSingleObject(wt.HANDLE(pi.hProcess), 8000) != 0:
            kernel32.TerminateProcess(wt.HANDLE(pi.hProcess), 0)
            kernel32.WaitForSingleObject(wt.HANDLE(pi.hProcess), 5000)

    def stop():
        cmd("quit")
        end_app()

    def cmd(*lines):
        with open(os.path.join(auto, "commands.txt"), "a", encoding="utf8") as f:
            f.write("".join(line + "\n" for line in lines))

    def state():
        for _ in range(40):
            try:
                return json.load(open(os.path.join(auto, "state.json"), encoding="utf8"))
            except Exception:
                time.sleep(0.05)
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

    def notice(s=None):
        return ((s or state()).get("notice") or {}).get("text", "")

    def idle(s):
        return not s["github"]["work"] and not s["pulls"]["work"]

    def do(line, pred=None, timeout=20):
        """A command, then wait until the predicate holds and nothing of this part or the Board runs."""
        cmd(line)
        time.sleep(0.4)
        return wait(lambda s: idle(s) and (pred(s) if pred else True), timeout)

    def ok_if(name, pred, s=None, detail=None):
        s = s or state()
        try:
            good = bool(pred(s))
        except Exception as e:
            good, detail = False, repr(e)
        check(name, good, detail if detail is not None else (notice(s), s.get("pulls")))
        return s

    # ---------- presses on the window itself, as messages: no real mouse or keyboard
    def workspace_window():
        found = []

        @ENUM
        def each(h, _):
            owner = wt.DWORD()
            user32.GetWindowThreadProcessId(h, ctypes.byref(owner))
            if owner.value == pi.dwProcessId and user32.IsWindowVisible(h) and not user32.GetWindowLongW(h, -20) & 0x8:
                found.append(h)
            return True
        user32.EnumDesktopWindows(desktop, each, 0)
        return found[0] if found else None

    def post(message, wparam, lparam, pause):
        user32.PostMessageW(workspace_window(), message, wparam, lparam)
        time.sleep(pause)

    def place(name):
        """The middle of an element that the app drew, in client coordinates."""
        s = wait(lambda s: name in s["probes"], 8)
        if name not in s["probes"]:
            raise RuntimeError(f"{name} is not on the page: {sorted(s['probes'])}")
        x, y, w, h = s["probes"][name]
        return x + w / 2, y + h / 2

    def reach(name):
        """Scrolls the page, or the dialog over it, until the element can be pressed."""
        _, y = place(name)
        places = state()["probes"]
        if "dialog" in places:
            for _ in range(60):
                left, top, _, height = state()["probes"]["dialog"]
                _, y = place(name)
                if name in ("dialogCancel", "draftNext", "draftPrevious", "createConfirm", "createShow", "postConfirm", "confirmAction") or top + 110 < y < top + height - 110:
                    return
                corner = wt.POINT(int(left + 8), int(top + height / 2))
                user32.ClientToScreen(workspace_window(), ctypes.byref(corner))
                notch = -120 if y > top + height / 2 else 120
                post(0x020A, ctypes.c_uint32((notch & 0xFFFF) << 16).value, (corner.y & 0xFFFF) << 16 | (corner.x & 0xFFFF), 0.25)
        elif "page" in places:
            _, top, _, height = places["page"]
            if places[name][0] >= places["page"][0] and not top < y < top + height and y > top:
                cmd(f"scroll-main {y - top - height / 2:.0f}")
                time.sleep(0.8)

    def still(name):
        """The place of an element that no longer moves: the state is seen before the frame that shows
        it, and a dialog that has read what it needs is higher than before."""
        first = now = place(name)
        end = time.time() + 5
        while time.time() < end:
            time.sleep(0.12)
            before, now = now, place(name)
            if now == before:
                break
        if now != first:
            print(f"note: {name} moved from {first} to {now} before the press", flush=True)
        return now

    def click(name):
        reach(name)
        x, y = still(name)
        at = (int(y) & 0xFFFF) << 16 | (int(x) & 0xFFFF)
        post(0x0200, 0, at, 0.15)
        post(0x0201, 1, at, 0.1)
        post(0x0202, 0, at, 0.4)

    def choose(name, n):
        """Opens a field that shows a choice and takes one of its rows, which lie over the dialog."""
        click(name)
        x, y = place(f"selectOption{n}")
        at = (int(y) & 0xFFFF) << 16 | (int(x) & 0xFFFF)
        post(0x0200, 0, at, 0.15)
        post(0x0201, 1, at, 0.1)
        post(0x0202, 0, at, 0.4)

    def wheel(name, notches):
        """Turns the wheel over an element, down for more than 0."""
        x, y = place(name)
        spot = wt.POINT(int(x), int(y))
        user32.ClientToScreen(workspace_window(), ctypes.byref(spot))
        notch = -120 if notches > 0 else 120
        for _ in range(abs(notches)):
            post(0x020A, ctypes.c_uint32((notch & 0xFFFF) << 16).value, (spot.y & 0xFFFF) << 16 | (spot.x & 0xFFFF), 0.06)
        time.sleep(0.3)

    def press(name, pred=None, timeout=20):
        """A press on a button, then wait until the predicate holds and nothing of this part or the Board runs."""
        click(name)
        return wait(lambda s: idle(s) and (pred(s) if pred else True), timeout)

    def key(code):
        post(0x0100, code, 1, 0.05)
        post(0x0101, code, 0xC0000001, 0.15)

    def type_text(text):
        for c in text:
            post(0x0102, ord(c), 1, 0.02)
        time.sleep(0.4)

    def steps(s):
        return {p["repository"]: p["step"] for p in (s["pulls"]["create"] or {"parts": []})["parts"]}

    def part(s, name):
        return next(p for p in s["pulls"]["create"]["parts"] if p["repository"] == name)

    def column(s, n):
        shared = {t["number"]: t["status"] for t in s["shared"]["tickets"]}
        return shared.get(n) or next(t["status"] for t in s["tickets"] if t["number"] == n)

    def about(s, n):
        return s["pulls"]["tickets"].get(str(n), {})

    def make_ticket(n, workspace, project, ids):
        os.makedirs(os.path.join(data, "tickets"), exist_ok=True)
        t = {"id": uuid(n), "number": n, "title": "Repair the login", "description": "Users cannot sign in.", "acceptance": ["Sign in works"], "questions": [QUESTION], "excerpt": EXCERPT,
             "status": "inProgress" if workspace == "personal" else "todo", "workspace": workspace, "projectId": project, "repositories": [{"repositoryId": i, "purpose": "change"} for i in ids],
             "meetingId": uuid(900), "meetingTitle": MEETING_TITLE, "createdAt": 1764234000000, "updatedAt": 1764234000000, "revision": 1, "approval": {"at": 1, "revision": 1}}
        json.dump(t, open(os.path.join(data, "tickets", t["id"] + ".json"), "w"))

    def make_session(n, workspace, ids, author="claude"):
        """Worktrees of a ticket and the session file, as the Code page makes them. A unit test of the app
        (`a_session_file_of_the_script_is_read`) reads a file of this shape."""
        os.makedirs(os.path.join(data, "sessions"), exist_ok=True)
        trees = []
        for name, i in zip(NAMES, ids):
            os.makedirs(os.path.dirname(tree(n, name)), exist_ok=True)
            git(original(name), "worktree", "add", "--quiet", "-b", branch(n), tree(n, name), "main")
            trees.append({"repositoryId": i, "name": name, "github": "acme/" + name, "original": original(name), "path": tree(n, name), "branch": branch(n),
                          "baseBranch": "main", "baseCommit": git(original(name), "rev-parse", "main")})
        session = {"version": 1, "id": uuid(100 + n), "ticketId": uuid(n), "ticketNumber": n, "workspace": workspace, "folder": os.path.dirname(tree(n, "api")),
                   "createdAt": 1764234000000 + n, "updatedAt": 1764234000000 + n, "worktrees": trees, "authorCli": author}
        json.dump(session, open(os.path.join(data, "sessions", session["id"] + ".json"), "w"))

    def stored_session(n):
        return json.load(open(os.path.join(data, "sessions", uuid(100 + n) + ".json"), encoding="utf8"))

    def leaks(s=None):
        """The marks in what went to GitHub, in what the fake logged, and in the state of this part."""
        went = json.dumps([r.get("pulls", []) for r in read_state()["repos"].values()])
        # Publish of the Board sends the open questions on purpose, so its issues are left out here.
        logged = json.dumps([[c["path"], c.get("body")] for c in calls() if "/issues" not in c["path"]])
        s = s or state()
        shown = json.dumps([s["pulls"], s["notice"], s["heldMessages"]])
        raw = open(log_file, encoding="utf8").read()
        return [m for m in MARKS if m in went or m in logged or m in shown] + [m for m in (TOKEN_WORD,) if m in raw]

    def open_project(project, back_to_pulls=False):
        # The two projects share both their name and GitHub repositories.
        # Use the saved ID on the actual card, including after restarting.
        key = project["id"]
        ready, switch = "projectReady-" + key, "openProject-" + key
        before = len(writes()), len(pushed())
        s = press("nav-projects", lambda s: s["page"] == "Projects" and (ready in s["probes"] or switch in s["probes"]))
        if switch in s["probes"]:
            s = press(switch, lambda s: ready in s["probes"] and switch not in s["probes"])
        check("the saved project opens its own board connection without writes",
              ready in s["probes"] and len(s["projects"]) == 1
              and s["projects"][0]["boardRepository"] == project.get("boardRepository")
              and before == (len(writes()), len(pushed())), key)
        if back_to_pulls:
            press("nav-pulls", lambda s: s["page"] == "Pulls" and s["pulls"]["readAt"])

    try:
        # ================= legacy account fixture, then project cards for all navigation
        start()
        for line, pred in (
            ("add-project Home", lambda s: s["projects"]),
            ("add-repository acme/api", lambda s: len(s["projects"][0]["repositories"]) == 1),
            ("add-repository acme/web", lambda s: len(s["projects"][0]["repositories"]) == 2),
            ("add-workspace org acme alice", lambda s: any(w["name"] == "acme" for w in s["workspaces"]) and s["activeWorkspace"] != "personal"),
            ("add-project Home", lambda s: s["projects"]),
            ("board-repository " + BOARD, lambda s: s["projects"][0]["boardRepository"] == BOARD),
            ("add-repository acme/api", lambda s: len(s["projects"][0]["repositories"]) == 1),
            ("add-repository acme/web", lambda s: len(s["projects"][0]["repositories"]) == 2),
        ):
            do(line, pred)
        org = state()["activeWorkspace"]
        stop()
        stored = json.load(open(os.path.join(data, "projects.json"), encoding="utf8"))
        projects = {p["workspace"]: p for p in (stored.get("projects", stored) if isinstance(stored, dict) else stored)}
        ids = {w: [r["id"] for r in p["repositories"]] for w, p in projects.items()}
        for n, w in ((1, "personal"), (2, org), (3, "personal"), (4, org), (5, "personal")):
            make_ticket(n, w, projects[w]["id"], ids[w])
        for n, w in ((1, "personal"), (2, org), (4, org), (5, "personal")):  # ticket 3 has none
            make_session(n, w, ids[w])
        for n in (1, 2, 4, 5):
            for name in NAMES:
                commit(n, name, f"login{n}.txt", "fixed\n", "Repair the sign-in form")

        # Simulate the current profile after a hard exit, before any new review.
        interrupted = os.path.join(data, "review-runs", uuid(808))
        marker = interrupted + ".review-v1"
        os.makedirs(os.path.join(interrupted, "diffs"))
        for path, text in [(marker, uuid(808) + "/review"),
                           (os.path.join(interrupted, "REVIEW.md"), EXCERPT),
                           (os.path.join(interrupted, "diffs", "api.patch"), QUESTION)]:
            with open(path, "x", encoding="utf8") as out:
                out.write(text)

        # ================= reading writes nothing
        s = start(poll_ms="1500")
        wait(lambda _: not os.path.exists(marker), 10)
        check("opening the profile reclaims an interrupted review before another run",
              not os.path.exists(interrupted) and not os.path.exists(marker))
        check("nothing calls gh at start", gh_log() == [], gh_log())
        open_project(projects["personal"])
        s = do("page pulls", lambda s: s["pulls"]["readAt"])
        ok_if("the page opens, reads, and has no pull request yet", lambda s: s["pulls"]["list"] == [] and not s["pulls"]["errors"], s)
        ok_if("the reviewer is the other CLI", lambda s: s["pulls"]["reviewer"]["1"]["cli"] == "codex" and s["pulls"]["reviewer"]["1"]["label"] == "Codex", s)
        ok_if("the ticket needs both repositories", lambda s: about(s, 1)["progress"] == "Working" and len(about(s, 1)["notes"]) == 2 and about(s, 1)["offer"] is None, s)
        s = do("pulls-refresh")
        n = len(gh_log())
        s = wait(lambda s: len(calls(n)) >= 4, 10)
        check("with the page open it reads again by itself", len(calls(n)) >= 4, calls(n))
        s = do("focus", lambda s: s["focusActive"])
        ok_if("Meeting focus closes the page", lambda s: s["page"] == "Meeting", s)
        n = len(gh_log())
        for line in ("pulls-refresh", "pull-create 1", "review-start 1"):
            cmd(line)
        s = wait(lambda s: len(s["heldMessages"]) >= 3, 5)
        time.sleep(3.2)  # two periods of the read
        check("in Meeting focus nothing starts and nothing is read", gh_log()[n:] == [] and not state()["pulls"]["create"] and starts(codex) == [], gh_log()[n:])
        do("leave-focus", lambda s: not s["focusActive"])
        n = len(gh_log())
        time.sleep(3.2)
        check("with another page open it does not read", gh_log()[n:] == [], gh_log()[n:])
        check("after all of that nothing was written and nothing was pushed", writes() == [] and pushed() == [], (writes(), pushed()))

        # ================= the first press: the second repository fails
        s = do("pull-create 1", lambda s: s["pulls"]["create"] and not s["pulls"]["create"]["checking"])
        ok_if("the dialog has one part per Change repository, the account and the title", lambda s: steps(s) == {"api": "ready", "web": "ready"} and s["pulls"]["create"]["account"] == "alice" and s["pulls"]["create"]["title"] == "Repair the login", s)
        ok_if("the ticket text is not ticked", lambda s: not s["pulls"]["create"]["ticketText"], s)
        check("opening the dialog writes nothing", writes() == [] and pushed() == [], writes())
        s = do("pull-confirm")
        ok_if("the public repository asks to read its warnings first", lambda s: "web: read the warnings" in s["pulls"]["errors"]["create"] and writes() == [], s)
        do("pull-understood web")
        cmd("pull-body api|What changed\\n\\nMy own words.")
        s = wait(lambda s: part(s, "api")["edited"])
        body = part(s, "api")["body"]
        fault("POST", "repos/acme/web/pulls", "before", "http422")
        s = do("pull-confirm", lambda s: steps(s) == {"api": "done", "web": "failed"})
        ok_if("the first one is done, the second one says that only the create failed", lambda s: steps(s) == {"api": "done", "web": "failed"} and part(s, "web")["failed"]["text"].startswith("The branch was pushed, but the pull request was not created."), s)
        ok_if("the message names what worked and what did not", lambda s: "1 pull request is on GitHub. web failed" in notice(s), s)
        ok_if("the ticket stays in progress", lambda s: column(s, 1) == "IN PROGRESS" and about(s, 1)["offer"] is None, s)
        check("the pull request of api is in the session file already", (stored_session(1)["worktrees"][0].get("pull") or {}).get("number") == 4 and not stored_session(1)["worktrees"][1].get("pull"), stored_session(1))
        sent = next(c["body"] for c in calls() if c["method"] == "POST" and c["path"] == "repos/acme/api/pulls")
        check("a draft was sent with exactly the text of the dialog", sent["draft"] is True and sent["body"] == "What changed\n\nMy own words." and text_hash(sent["body"]) == body["hash"], (sent, body))
        check("one push each", pushed() == ["api", "web"], pushed())

        # A retry still needs the original destination and current access.
        n = len(gh_log())
        github(lambda s: s["repos"]["acme/web"]["permissions"].update(alice="read"))
        s = do("pull-retry web", lambda s: "write access" in (part(s, "web")["failed"] or {}).get("text", "") and not s["pulls"]["create"]["running"])
        check("revoked access blocks the retry without switching accounts", not writes(n) and pushed() == ["api", "web"] and s["pulls"]["create"]["account"] == "alice", writes(n))
        github(lambda s: s["repos"]["acme/web"]["permissions"].update(alice="write"))
        github(lambda s: s["repos"]["acme/web"].update(private=True))
        s = do("pull-retry web", lambda s: "visibility changed" in (part(s, "web")["failed"] or {}).get("text", "") and not s["pulls"]["create"]["running"])
        check("a visibility change blocks a retry before any write", not writes(n) and pushed() == ["api", "web"], writes(n))
        github(lambda s: s["repos"]["acme/web"].update(private=False))

        # ---- Try again does only the create, also when its first answer gets lost
        fault("POST", "repos/acme/web/pulls", "after", "unreachable")
        s = do("pull-retry web", lambda s: (part(s, "web")["failed"] or {}).get("retry") == "ReadFirst")
        ok_if("without an answer it says that it may be there", lambda s: "it may be on GitHub" in part(s, "web")["failed"]["text"], s)
        n = len(gh_log())
        time.sleep(2)
        check("nothing is tried again by itself", writes(n) == [], writes(n))
        s = do("pull-retry web", lambda s: steps(s)["web"] == "done")
        check("the next press finds it: one pull request each, no second push", len(pulls_of("api", 1)) == 1 and len(pulls_of("web", 1)) == 1 and writes(n) == [] and pushed() == ["api", "web"], (writes(), pushed()))
        ok_if("now the local ticket is in REVIEW, with a message", lambda s: column(s, 1) == "REVIEW" and "moved to REVIEW" in notice(s), s)
        check("a local ticket writes nothing for that", writes(n) == [], writes(n))
        check("no meeting text, folder or token is in anything that was sent, logged or shown", leaks() == [], leaks())
        do("pull-close-create", lambda s: not s["pulls"]["create"])

        # ---- the button of the Code page: everything is in a pull request, so it leads there
        def code_page(ahead):
            """The Code page of ticket 1, after a read that finds so many commits in api and in web."""
            do("code-choose 1", lambda s: s["page"] == "Code")
            return do("code-refresh 1", lambda s: [t["ahead"] for t in s["code"]["work"]["1"]["trees"]] == ahead and not s["code"]["work"]["1"]["loading"])

        n = len(gh_log())
        code_page([1, 1])
        s = press("codeCreatePull", lambda s: s["page"] == "Pulls")
        ok_if("with every pull request there, the button of the Code page leads to them", lambda s: s["page"] == "Pulls" and not s["pulls"]["create"], s)
        check("... and writes nothing", writes(n) == [], writes(n))

        # ================= the list, the filter, one pull request
        do("page pulls")
        s = do("pulls-refresh", lambda s: len(s["pulls"]["list"]) == 2 and all(r["checks"] for r in s["pulls"]["list"]))
        ok_if("the list has both drafts with checks, reviews and age", lambda s: {(r["name"], r["pull"]["state"], r["checks"], r["review"]) for r in s["pulls"]["list"]} == {("api", "Draft", "No checks", "No review yet"), ("web", "Draft", "No checks", "No review yet")} and all(r["openedAt"] for r in s["pulls"]["list"]), s)
        s = do("pulls-filter merged", lambda s: s["pulls"]["filter"] == "Merged")
        ok_if("a chip shows its rows and the counts stay", lambda s: s["pulls"]["shown"] == [] and s["pulls"]["counts"] == {"All": 2, "Open": 0, "Draft": 2, "Merged": 0, "Closed": 0}, s)
        do("pulls-filter all")
        number = pulls_of("api", 1)[0]["number"]
        github(lambda s: s["repos"]["acme/api"].update(files={branch(1): [{"filename": "login1.txt", "status": "added", "additions": 1, "deletions": 0, "patch": "@@ -0,0 +1 @@\n+fixed"}]}))
        s = do(f"pull-open acme/api {number}", lambda s: s["pulls"]["details"])
        ok_if("the details have the text that was sent", lambda s: s["pulls"]["details"]["body"]["hash"] == text_hash("What changed\n\nMy own words."), s)
        ok_if("the details have the diff", lambda s: s["pulls"]["details"]["diff"] == {"files": 1, "cut": False} and s["pulls"]["details"]["author"] == "alice", s)
        clipboard = user32.GetClipboardSequenceNumber()
        s = do(f"pull-copy-link acme/api {number}", lambda s: s["pulls"]["copied"])
        check("an automated run leaves the clipboard of the person alone", user32.GetClipboardSequenceNumber() == clipboard)
        ok_if("the link is copied, no browser", lambda s: s["pulls"]["copied"] == f"https://github.com/acme/api/pull/{number}", s)
        do("pull-close", lambda s: not s["pulls"]["open"])
        s = do("pull-changes 1 web", lambda s: (s["pulls"]["changes"] or {}).get("read"))
        ok_if("the changes from git", lambda s: s["pulls"]["changes"]["read"]["diff"]["files"] == 1, s)
        do("pull-close")

        # ================= reviews
        check("until now no CLI was started", starts(claude) == [] and starts(codex) == [], starts(codex))
        cli_steps(codex, {"review": {"verdict": "ready", "summary": "It does what the ticket asks.", "findings": []}})
        n, p = len(gh_log()), len(pushed())
        s = do("review-start 1", lambda s: s["pulls"]["reviews"], 40)
        ok_if("the review is kept with its reviewer, author and verdict", lambda s: [(r["reviewer"], r["author"], r["verdict"], r["stale"]) for r in s["pulls"]["reviews"]] == [("codex", "claude", "Looks ready", False)], s)
        check("a review that says ready writes nothing and moves nothing", writes(n) == [] and len(pushed()) == p and column(state(), 1) == "REVIEW", writes(n))
        run = starts(codex)[-1]
        check("the CLI got its own folder, without a window, and the folder is gone", run["headless"] and not run["console_window"] and "review-runs" in run["cwd"] and not os.path.exists(run["cwd"]), run)
        check("the author is never the reviewer", starts(claude) == [], starts(claude))
        cli_steps(codex, {"answer": "Looks good to me!"})
        s = do("review-start 1", lambda s: "review" in s["pulls"]["errors"], 40)
        ok_if("an answer that is not the agreed JSON is an error, not a review", lambda s: "was not reviewed" in s["pulls"]["errors"]["review"] and len(s["pulls"]["reviews"]) == 1, s)

        # A failed CLI may echo private inputs. Only its local sign-in advice
        # belongs in the review page or notification.
        cli_steps(codex, {"stderr": "Not signed in. " + " ".join(MARKS)}, {"exit": 1})
        s = do("review-start 1", lambda s: "Sign in" in s["pulls"]["errors"].get("review", ""), 40)
        shown = s["pulls"]["errors"].get("review", "") + notice(s)
        check("a sign-in failure protects the ticket and CLI details",
              "Sign in to the reviewing CLI" in shown and not any(m in shown for m in MARKS)
              and len(s["pulls"]["reviews"]) == 1)

        # ---- cancel, with a child that the CLI started
        cli_steps(codex, {"child": "beat.txt"}, {"wait_ms": 60000})
        before = len(starts(codex))
        cmd("review-start 1")
        wait(lambda s: s["pulls"]["reviewRun"] and len(starts(codex)) > before and os.path.exists(os.path.join(starts(codex)[-1]["cwd"], "beat.txt")), 20)
        folder = starts(codex)[-1]["cwd"]
        s = do("focus", lambda s: s["focusActive"] and s["pulls"]["reviewRun"], 3)
        ok_if("a review goes on during Meeting focus", lambda s: s["pulls"]["reviewRun"]["reviewer"] == "codex", s)
        cmd("leave-focus", "review-cancel")
        s = wait(lambda s: not s["pulls"]["reviewRun"] and not s["pulls"]["work"], 15)
        ok_if("cancel stops it and keeps nothing", lambda s: "was stopped" in notice(s) and len(s["pulls"]["reviews"]) == 1, s)
        time.sleep(0.5)
        # The child writes into the folder every 50 ms: Windows keeps the folder of a program that runs.
        check("the CLI and its child ended, and the folder is gone", not os.path.exists(folder), folder)

        # ---- findings, and the comment
        cli_steps(codex, {"review": {"verdict": "needs_changes", "summary": "One case is missing.", "findings": [{"repository": "{repository}", "path": "{path}", "line": 1, "severity": "high", "title": "An empty name is accepted", "detail": "Nothing checks it."}]}})
        do("page pulls")
        s = do("review-start 1", lambda s: len(s["pulls"]["reviews"]) == 2, 40)
        n = len(gh_log())
        s = do("review-post api", lambda s: s["pulls"]["post"])
        ok_if("the dialog names the pull request and the account", lambda s: s["pulls"]["post"]["pull"]["number"] == number and s["pulls"]["post"]["account"] == "alice", s)
        check("opening it sends nothing", writes(n) == [], writes(n))
        s = do("post-close", lambda s: not s["pulls"]["post"])
        ok_if("closing it sends nothing", lambda s: not s["pulls"]["post"] and writes(n) == [], s, writes(n))
        do("review-post api", lambda s: s["pulls"]["post"])
        cmd("post-text An empty name is accepted.\\nSeen in login1.txt.")
        s = wait(lambda s: s["pulls"]["post"]["text"]["hash"] == text_hash("An empty name is accepted.\nSeen in login1.txt."))
        def same_comment_from_bob(state):
            pull = next(p for p in state["repos"]["acme/api"]["pulls"] if p["number"] == number)
            pull.setdefault("reviews", []).append({
                "id": 7500, "user": {"login": "bob"}, "state": "COMMENTED", "commit_id": pull["head_sha"],
                "body": "An empty name is accepted.\nSeen in login1.txt.",
            })
        github(same_comment_from_bob)
        fault("POST", f"repos/acme/api/pulls/{number}/reviews", "after", "unreachable")
        s = do("post-confirm", lambda s: "post" in s["pulls"]["errors"])
        ok_if("without an answer it says that it may be there", lambda s: "it may be on the pull request" in s["pulls"]["errors"]["post"] and s["pulls"]["post"], s)
        s = do("post-confirm", lambda s: not s["pulls"]["post"])
        posts = [c for c in calls(n) if c["method"] == "POST"]
        check("another account's identical review still allows one comment from alice", len(posts) == 1 and posts[0]["account"] == "alice" and posts[0]["body"]["event"] == "COMMENT" and posts[0]["body"]["body"] == "An empty name is accepted.\nSeen in login1.txt.", posts)
        ok_if("the review knows where it was posted", lambda s: s["pulls"]["reviews"][0]["posted"] == [["acme/api", number]], s)
        s = do("review-post api", lambda s: "post" in s["pulls"]["errors"])
        ok_if("it is not posted a second time", lambda s: "already" in s["pulls"]["errors"]["post"] and not s["pulls"]["post"], s)

        # ---- a new commit on GitHub makes it out of date
        commit(1, "api", "more.txt", "more\n", "More")
        code_page([2, 1])
        s = press("codeCreatePull", lambda s: s["pulls"]["create"] and not s["pulls"]["create"]["checking"])
        ok_if("after a new commit the button of the Code page offers to push it, and nothing else", lambda s: steps(s) == {"api": "ready", "web": "done"}, s)
        do("pull-close-create", lambda s: not s["pulls"]["create"])
        do("page pulls")
        git(tree(1, "api"), "push", "--quiet", "--no-verify", "origin", branch(1))
        s = do("pulls-refresh", lambda s: s["pulls"]["reviews"][0]["stale"])
        ok_if("a review gets out of date when the branch moves", lambda s: all(r["stale"] for r in s["pulls"]["reviews"]), s)
        s = do("review-delete", lambda s: len(s["pulls"]["reviews"]) == 1)
        ok_if("a review can be deleted here", lambda s: len(s["pulls"]["reviews"]) == 1, s)

        # ================= merges of a local ticket
        n = len(gh_log())
        merge("api", 1)
        s = do("pulls-refresh", lambda s: any(r["pull"]["state"] == "Merged" for r in s["pulls"]["list"]))
        ok_if("one merge does not finish the ticket", lambda s: column(s, 1) == "REVIEW" and about(s, 1)["offer"] is None, s)
        merge("web", 1)
        s = wait(lambda s: column(s, 1) == "DONE", 15)
        ok_if("the second merge, seen by the periodic read, moves the local ticket to DONE", lambda s: column(s, 1) == "DONE", s)
        check("and nothing was written to GitHub for it", writes(n) == [], writes(n))

        # ================= every choice of the dialog, and an account that is not the active one
        do("page meeting", lambda s: s["page"] == "Meeting")  # no periodic read in between
        s = do("pull-create 3", lambda s: "create" in s["pulls"]["errors"])
        ok_if("a ticket without a code session says so, and no dialog opens", lambda s: "no code session" in s["pulls"]["errors"]["create"] and not s["pulls"]["create"], s)
        s = do("pull-create 5", lambda s: s["pulls"]["create"] and not s["pulls"]["create"]["checking"])
        ok_if("in Personal the accounts of the CLI are there to choose from", lambda s: s["pulls"]["create"]["accounts"] == ["alice", "bob"] and s["pulls"]["create"]["account"] == "alice", s)
        bob_from = len(gh_log())
        s = do("pull-account bob", lambda s: s["pulls"]["create"]["account"] == "bob" and not s["pulls"]["create"]["checking"])
        check("the chosen account reads the repositories, and no other", {c["account"] for c in calls(bob_from)} == {"bob"}, calls(bob_from))
        s = do("pull-base api|no such branch", lambda s: "create" in s["pulls"]["errors"])
        ok_if("a base that is no name of a branch is refused", lambda s: part(s, "api")["base"] == "main" and "not a branch" in s["pulls"]["errors"]["create"], s)
        do("pull-base api|develop", lambda s: part(s, "api")["base"] == "develop" and not s["pulls"]["create"]["checking"])
        do("pull-title A title of my own", lambda s: s["pulls"]["create"]["title"] == "A title of my own")
        do("pull-understood web", lambda s: part(s, "web")["understood"])
        s = do("pull-option ticket-text", lambda s: s["pulls"]["create"]["ticketText"])
        ok_if("a new warning has to be read again", lambda s: not part(s, "web")["understood"] and part(s, "web")["warnings"], s)
        check("all of these choices write nothing", writes(bob_from) == [], writes(bob_from))
        do("pull-understood api")
        do("pull-understood web")
        s = do("pull-confirm", lambda s: steps(s) == {"api": "done", "web": "done"})
        posts = [(c["account"], c["body"]["title"], c["body"]["base"], "Users cannot sign in" in c["body"]["body"]) for c in calls(bob_from) if c["method"] == "POST"]
        check("the drafts are made by the chosen account, with the title, the base and the text of the dialog", posts == [("bob", "A title of my own", "develop", True), ("bob", "A title of my own", "main", True)], (posts, s["pulls"]["create"], s["pulls"]["errors"]))
        do("pull-close-create")
        stop()
        bob_until = len(gh_log())
        chosen = []  # where the presses below choose an account

        # ================= a shared ticket
        start()
        open_project(projects[org])
        do("page board")
        for t in (2, 4):
            do(f"publish {t}", lambda s: s["shared"]["publish"] and s["shared"]["publish"]["check"])
            do("publish-confirm", lambda s: any(x["number"] == t for x in s["shared"]["tickets"]))
            do(f"move-ticket {t} IN PROGRESS", lambda s: column(s, t) == "IN PROGRESS")
        issue = {t["number"]: t["issue"] for t in state()["shared"]["tickets"]}
        do("page pulls", lambda s: s["pulls"]["readAt"])
        s = do("pull-create 2", lambda s: s["pulls"]["create"] and not s["pulls"]["create"]["checking"])
        ok_if("in a workspace only its account is there", lambda s: s["pulls"]["create"]["accounts"] == ["alice"] and s["pulls"]["create"]["boardReference"], s)
        do("pull-understood web")
        # The Board reads for 4 seconds. The pull requests are made meanwhile, and the move to
        # REVIEW waits for the end of that read.
        fault("GET", f"repos/{BOARD}/issues", "before", "slow")
        n = len(gh_log())
        cmd("refresh-board", "pull-confirm")
        s = wait(lambda s: steps(s) == {"api": "done", "web": "done"} and not s["pulls"]["create"]["running"], 20)
        ok_if("a create does not wait for a refresh of the Board", lambda s: s["github"]["work"] and steps(s) == {"api": "done", "web": "done"}, s, (s["github"]["work"], steps(s)))
        ok_if("the move to REVIEW waits and says so", lambda s: about(s, 2)["moving"] and column(s, 2) == "IN PROGRESS", s)
        s = wait(lambda s: column(s, 2) == "REVIEW" and idle(s), 20)
        ok_if("after the read the ticket is in REVIEW", lambda s: column(s, 2) == "REVIEW" and not about(s, 2)["moving"], s)
        check("two drafts and one move, each once", writes(n) == [("POST", "repos/acme/api/pulls"), ("POST", "repos/acme/web/pulls"), ("PATCH", f"repos/{BOARD}/issues/{issue[2]}")], writes(n))
        refs = {c["path"]: "Refs " + BOARD in c["body"]["body"] for c in calls(n) if c["method"] == "POST"}
        check("the private board is named in the private repository only", refs == {"repos/acme/api/pulls": True, "repos/acme/web/pulls": False}, refs)

        # ---- the other way round, and Meeting focus in the middle of the create
        do("pull-close-create")
        do("pull-create 4", lambda s: s["pulls"]["create"] and not s["pulls"]["create"]["checking"])
        do("pull-understood web")
        fault("POST", "repos/acme/api/pulls", "before", "slow")
        n = len(gh_log())
        cmd("pull-confirm")
        wait(lambda s: steps(s)["api"] == "creating", 10)
        cmd("refresh-board")
        wait(lambda s: s["github"]["work"], 3)
        s = wait(lambda s: not s["github"]["work"], 10)
        ok_if("a refresh of the Board does not wait for a create", lambda s: steps(s)["api"] == "creating" and any(c["path"].startswith(f"repos/{BOARD}/issues") for c in calls(n)), s, steps(s))
        s = do("pull-close-create", lambda s: True, 2)
        ok_if("the dialog cannot be closed while it sends", lambda s: s["pulls"]["create"], s)
        cmd("focus")
        s = wait(lambda s: s["focusActive"] and not s["pulls"]["create"]["running"], 15)
        ok_if("Meeting focus lets the running write finish, records it, and starts nothing more", lambda s: steps(s) == {"api": "done", "web": "ready"} and "Meeting focus" in s["pulls"]["errors"]["create"], s)
        check("the pull request is in the session file", (stored_session(4)["worktrees"][0].get("pull") or {}).get("number"), stored_session(4))
        ok_if("its message is held", lambda s: any("Ticket #4" in m for m in s["heldMessages"]), s, s["heldMessages"])
        check("only that one was written", writes(n) == [("POST", "repos/acme/api/pulls")], writes(n))
        do("leave-focus", lambda s: not s["focusActive"])
        time.sleep(1)
        check("the end of Meeting focus writes nothing by itself", writes(n) == [("POST", "repos/acme/api/pulls")], writes(n))
        # A new press sends the rest. Meeting focus starts again while the last one is created.
        move = ("PATCH", f"repos/{BOARD}/issues/{issue[4]}")
        fault("POST", "repos/acme/web/pulls", "before", "slow")
        cmd("pull-confirm")
        wait(lambda s: steps(s)["web"] == "creating", 10)
        cmd("focus")
        s = wait(lambda s: s["focusActive"] and steps(s) == {"api": "done", "web": "done"} and not s["pulls"]["create"]["running"], 15)
        ok_if("the last one is done, and the shared ticket does not move during Meeting focus, which is said", lambda s: steps(s) == {"api": "done", "web": "done"} and column(s, 4) == "IN PROGRESS" and any("was not moved to REVIEW" in m for m in s["heldMessages"]), s, (steps(s), s["heldMessages"]))
        s = do("leave-focus", lambda s: not s["focusActive"])
        time.sleep(2)
        ok_if("the end of Meeting focus does not send the move: it is offered", lambda s: about(s, 4)["offer"] == "REVIEW" and not about(s, 4)["moving"] and move not in writes(n), None, (about(state(), 4), writes(n)))
        # The same for a move that waits for the Board when Meeting focus starts.
        fault("GET", f"repos/{BOARD}/issues", "before", "slow")
        cmd("refresh-board")
        wait(lambda s: s["github"]["work"], 3)
        cmd("pull-accept 4")
        s = wait(lambda s: about(s, 4)["moving"], 3)
        ok_if("a pressed move waits for the call of the Board", lambda s: about(s, 4)["moving"] and move not in writes(n), s, about(s, 4))
        cmd("focus")
        wait(lambda s: s["focusActive"] and not s["github"]["work"], 10)
        do("leave-focus", lambda s: not s["focusActive"])
        time.sleep(2)
        ok_if("a move that still waited when Meeting focus started is offered again and not sent", lambda s: about(s, 4)["offer"] == "REVIEW" and not about(s, 4)["moving"] and move not in writes(n), None, (about(state(), 4), writes(n)))
        s = do("pull-accept 4", lambda s: column(s, 4) == "REVIEW")
        ok_if("a new press moves the ticket, once", lambda s: column(s, 4) == "REVIEW" and writes(n).count(move) == 1 and len(pulls_of("api", 4)) == 1 and len(pulls_of("web", 4)) == 1, s, writes(n))
        do("pull-close-create")

        # ---- Meeting focus cancels a read
        do("page pulls")
        fault("GET", "repos/acme/api/pulls", "before", "slow")
        cmd("pulls-refresh")
        wait(lambda s: "list" in s["pulls"]["work"], 3)
        begin = time.time()
        cmd("focus")
        s = wait(lambda s: s["focusActive"] and not s["pulls"]["work"], 10)
        ok_if("Meeting focus stops a read, without an error", lambda s: time.time() - begin < 3 and "list" not in s["pulls"]["errors"], s, time.time() - begin)
        do("leave-focus", lambda s: not s["focusActive"])

        # ---- merges of a shared ticket are only offered
        merge("api", 2)
        merge("web", 2)
        do("page pulls")
        n = len(gh_log())
        s = do("pulls-refresh", lambda s: about(s, 2)["offer"] == "DONE")
        time.sleep(1)
        ok_if("both merged: DONE is offered, and the shared ticket stays where it is", lambda s: about(s, 2)["progress"] == "Done" and column(s, 2) == "REVIEW" and writes(n) == [], None, writes(n))
        s = do("pull-accept 2", lambda s: column(s, 2) == "DONE")
        ok_if("the press moves it", lambda s: column(s, 2) == "DONE" and writes(n) == [("PATCH", f"repos/{BOARD}/issues/{issue[2]}")], s, writes(n))
        check("no meeting text, folder or token is in anything that was sent, logged or shown", leaks() == [], leaks())
        stop()

        # ================= one CLI only: a sentence and no run
        before = (len(starts(claude)), len(starts(codex)))
        start(clis=("claude",))
        open_project(projects[org])
        s = do("page pulls", lambda s: s["pulls"]["reviewer"])
        ok_if("the page says what is missing", lambda s: "Codex" in s["pulls"]["reviewer"]["4"]["reason"], s)
        s = do("review-start 4", lambda s: "review" in s["pulls"]["errors"])
        check("and no CLI is started, least of all the author", (len(starts(claude)), len(starts(codex))) == before and not state()["pulls"]["reviewRun"], starts(claude))
        stop()

        # ================= the buttons themselves: every step of a ticket with presses on the page
        make_ticket(6, "personal", projects["personal"]["id"], ids["personal"])
        make_session(6, "personal", ids["personal"])
        os.makedirs(os.path.join(tree(6, "api"), "src"))
        open(os.path.join(tree(6, "api"), "src", "more6.txt"), "w").write("draft-line-marker\n")
        commit(6, "api", "src/login6.txt", "fixed\n", "Repair the sign-in form\n\nprivate-body-marker\n\nFixes #7321")
        commit(6, "web", "login6.txt", "fixed\n", "Repair the sign-in form")
        github(lambda s: s["repos"]["acme/api"].setdefault("files", {}).update({branch(6): [{"filename": "src/" + name, "status": "added", "additions": 1, "deletions": 0, "patch": "@@ -0,0 +1 @@\n+fixed"} for name in ("login6.txt", "more6.txt")]}))
        start()
        open_project(projects["personal"])
        s = press("nav-pulls", lambda s: s["page"] == "Pulls" and s["pulls"]["readAt"])
        ok_if("the row of the sidebar opens the page", lambda s: s["page"] == "Pulls" and len(s["pulls"]["list"]) == 4, s)
        s = press("pullsFilterMerged", lambda s: s["pulls"]["filter"] == "Merged")
        ok_if("a press on a chip filters", lambda s: s["pulls"]["filter"] == "Merged" and len(s["pulls"]["shown"]) == 2, s)
        press("pullsFilterClosed", lambda s: s["pulls"]["filter"] == "Closed")
        s = press("pullsShowAll", lambda s: s["pulls"]["filter"] == "All")
        ok_if("a chip without rows has a way back", lambda s: s["pulls"]["filter"] == "All", s)
        n = len(gh_log())
        press("pullsRefresh", lambda s: len(calls(n)) >= 2)
        check("Refresh reads", len(calls(n)) >= 2 and writes(n) == [], calls(n))

        # ---- the changes before there is a pull request
        click("pullsChanges6")
        s = press("pullsChanges-web", lambda s: (s["pulls"]["changes"] or {}).get("read"))
        ok_if("See changes asks which repository and shows its files", lambda s: s["pulls"]["changes"]["repository"] == "web" and "file-login6.txt" in wait(lambda s: "file-login6.txt" in s["probes"], 5)["probes"], s)
        s = press("pullBack", lambda s: not s["pulls"]["changes"])
        ok_if("Back closes them", lambda s: not s["pulls"]["changes"], s)

        # ---- the dialog: typing, the branch, the ticks, a failure and Try again
        n = len(gh_log())
        p = len(pushed())
        s = press("pullsCreateFor6", lambda s: s["pulls"]["create"] and not s["pulls"]["create"]["checking"])
        check("a closing keyword below the subject requires review without exposing the message",
              "A commit message may close an issue." in part(s, "api")["warnings"]
              and all(marker not in json.dumps(s["pulls"]["create"]) for marker in ("private-body-marker", "#7321")), part(s, "api")["warnings"])
        ok_if("the button beside the work opens its dialog, and there is no other", lambda s: "pullsCreate" not in s["probes"] and steps(s) == {"api": "ready", "web": "ready"} and "dialog" in wait(lambda s: "dialog" in s["probes"], 5)["probes"], s)
        s = press("dialogCancel", lambda s: not s["pulls"]["create"])
        ok_if("Cancel closes it", lambda s: not s["pulls"]["create"] and writes(n) == [], s)
        press("pullsCreateFor6", lambda s: s["pulls"]["create"] and not s["pulls"]["create"]["checking"])
        do("focus", lambda s: s["focusActive"])
        ok_if("Meeting focus hides the dialog", lambda s: "dialog" not in s["probes"] and s["pulls"]["create"], wait(lambda s: "dialog" not in s["probes"], 5))
        do("leave-focus", lambda s: not s["focusActive"])
        ok_if("and it is back after it", lambda s: "dialog" in s["probes"], wait(lambda s: "dialog" in s["probes"], 5))
        here = len(gh_log())
        choose("createAccount", 1)
        s = wait(lambda s: idle(s) and s["pulls"]["create"]["account"] == "bob" and not s["pulls"]["create"]["checking"], 20)
        ok_if("a press chooses the other account, which then reads", lambda s: s["pulls"]["create"]["account"] == "bob" and {c["account"] for c in calls(here)} == {"bob"}, s, calls(here))
        choose("createAccount", 0)
        s = wait(lambda s: idle(s) and s["pulls"]["create"]["account"] == "alice" and not s["pulls"]["create"]["checking"], 20)
        ok_if("and the first one again", lambda s: s["pulls"]["create"]["account"] == "alice" and steps(s) == {"api": "ready", "web": "ready"}, s)
        chosen.append((here, len(gh_log())))
        kept = part(state(), "web")["body"]
        do("pull-body web|" + "\\n".join(f"line {i}" for i in range(60)))
        # The edge of the dialog, not the text: its middle comes into view.
        reach("createBody-web")
        there = place("createBody-web")[1]
        wheel("createBody-web", 1)
        check("the wheel over a long text moves the text first", abs(place("createBody-web")[1] - there) <= 1, (there, place("createBody-web")))
        wheel("createBody-web", 30)
        moved = place("createBody-web")[1]
        check("and the dialog when the text is at its end", moved < there - 10, (there, moved))
        wheel("createBody-web", 60)
        check("the same on the way up", place("createBody-web")[1] <= moved + 1, (moved, place("createBody-web")))
        wheel("createBody-web", -60)
        check("until the dialog is at its top", place("createBody-web")[1] > there, (there, place("createBody-web")))
        do("pull-body web|The text.")
        click("createTitle")
        key(0x23)
        type_text(" again")
        ok_if("typing changes the title", lambda s: s["pulls"]["create"]["title"] == "Repair the login again", wait(lambda s: s["pulls"]["create"]["title"].endswith("again"), 5))
        do("pull-title Another title", lambda s: s["pulls"]["create"]["title"] == "Another title")
        key(0x23)
        type_text("!")
        ok_if("the field has what the state has", lambda s: s["pulls"]["create"]["title"] == "Another title!", wait(lambda s: s["pulls"]["create"]["title"].endswith("!"), 5))
        click("createBase-api")
        key(0x23)
        for _ in "main":
            key(0x08)
        before = len(gh_log())
        type_text("develop")
        check("a branch that is being typed is not read yet", part(state(), "api")["base"] == "main" and len(gh_log()) == before, part(state(), "api"))
        key(0x0D)
        s = wait(lambda s: idle(s) and part(s, "api")["base"] == "develop" and not s["pulls"]["create"]["checking"], 20)
        ok_if("Enter reads the other branch", lambda s: part(s, "api")["base"] == "develop", s)
        s = press("createTicketText", lambda s: s["pulls"]["create"]["ticketText"])
        ok_if("a press on the tick includes the ticket text", lambda s: s["pulls"]["create"]["ticketText"], s)
        click("createBody-web")
        type_text("ZZ9 ")
        s = wait(lambda s: part(s, "web")["edited"], 5)
        ok_if("typing changes the text of one repository", lambda s: part(s, "web")["edited"] and not part(s, "api")["edited"], s)
        before = len(gh_log())
        edited = part(s, "web")["body"]
        s = press("createChanges-api", lambda s: "draftShown-0" in s["probes"])
        preview = s["pulls"]["create"]["preview"]
        check("View changes shows the two committed files", preview == {"reading": False, "failed": False, "diff": {"files": 2, "cut": False}}, preview)
        check("the draft preview keeps paths and lines out of its probes", all(t not in json.dumps([preview, s["probes"]]) for t in ("src/login6.txt", "src/more6.txt", "draft-line-marker")), preview)
        s = press("draftNext", lambda s: "draftShown-1" in s["probes"])
        ok_if("Next file shows the second patch", lambda s: "draftShown-1" in s["probes"], s)
        s = press("draftPrevious", lambda s: "draftShown-0" in s["probes"])
        ok_if("Previous file returns to the first patch", lambda s: "draftShown-0" in s["probes"], s)

        def draft_visible(s):
            draft = s["pulls"]["create"]
            return bool(draft and draft["preview"] is None and "draftPrevious" not in s["probes"]
                        and "createConfirm" in s["probes"])

        s = press("dialogCancel", draft_visible)
        check("Back to draft closes the preview with a single press", draft_visible(s))
        if not draft_visible(s):
            raise AssertionError("The file preview still covers the draft")
        ok_if("Back to draft preserves edits and the selected base without GitHub calls or pushes", lambda s: part(s, "api")["base"] == "develop" and part(s, "web")["body"] == edited and s["pulls"]["create"]["title"] == "Another title!" and len(gh_log()) == before and len(pushed()) == p, s)
        s = press("createConfirm", lambda s: "create" in s["pulls"]["errors"])
        ok_if("the button does not send before the warnings are ticked", lambda s: "read the warnings" in s["pulls"]["errors"]["create"] and writes(n) == [] and len(pushed()) == p, s)
        for name in NAMES:
            check("The draft needs separate acknowledgement for " + name,
                  part(s, name)["warnings"] and not part(s, name)["understood"])
            s = press("understood-" + name, lambda s: part(s, name)["understood"])
            check("The warning for " + name + " can be acknowledged without sending",
                  part(s, name)["understood"] and not writes(n) and len(pushed()) == p)
            if name == "api":
                s = press("createConfirm", lambda s: "web: read the warnings" in s["pulls"]["errors"].get("create", ""))
                check("Acknowledging only the first repository still blocks both writes",
                      "web: read the warnings" in s["pulls"]["errors"].get("create", "")
                      and not writes(n) and len(pushed()) == p)
        fault("POST", "repos/acme/web/pulls", "before", "http422")
        body = part(state(), "web")["body"]
        s = press("createConfirm", lambda s: steps(s) == {"api": "done", "web": "failed"})
        ok_if("one is made and one fails", lambda s: steps(s) == {"api": "done", "web": "failed"}, s)
        retry_at = len(gh_log())
        s = press("createRetry-web", lambda s: steps(s) == {"api": "done", "web": "done"})
        check("Retry only creates the missing PR without pushing either branch again",
              writes(retry_at) == [("POST", "repos/acme/web/pulls")]
              and pushed()[p:] == ["api", "web"]
              and all(len(pulls_of(name, 6)) == 1 for name in NAMES))
        sent = {c["path"].split("/")[2]: c["body"] for c in calls(n) if c["method"] == "POST"}
        ok_if("Try again makes the other one", lambda s: steps(s) == {"api": "done", "web": "done"} and column(s, 6) == "REVIEW", s)
        check("commit bodies and closing keywords stay out of the generated draft", all(marker not in sent["api"]["body"] for marker in ("private-body-marker", "7321")), sent["api"]["title"])
        check("what was typed is what was sent, as drafts", sent["api"]["base"] == "develop" and sent["web"]["title"] == "Another title!" and "ZZ9" in sent["web"]["body"] and text_hash(sent["web"]["body"]) == body["hash"] and sent["api"]["draft"] and sent["web"]["draft"], sent)
        s = press("createShow", lambda s: not s["pulls"]["create"] and s["page"] == "Pulls")
        ok_if("from another page the dialog leads to the list", lambda s: not s["pulls"]["create"] and s["page"] == "Pulls", s)

        # ---- the list is where it was after something was opened and closed
        press("pullsRefresh", lambda s: len(s["pulls"]["list"]) == 6)
        cmd("scroll-main 150")
        time.sleep(0.8)
        places = state()["probes"]
        row = max((name for name in places if name.startswith("pull-")), key=lambda name: places[name][1])
        there = places[row][1]
        press(row, lambda s: s["pulls"]["open"])
        press("pullBack", lambda s: not s["pulls"]["open"])
        s = wait(lambda s: row in s["probes"] and abs(s["probes"][row][1] - there) <= 2, 5)
        ok_if("Back returns to the same place of the list", lambda s: abs(s["probes"][row][1] - there) <= 2, s, (row, there, s["probes"].get(row)))
        cmd("scroll-main 0")
        time.sleep(0.5)

        # ---- one pull request: its parts, a review, its findings, the post
        number = pulls_of("api", 6)[0]["number"]
        s = press(f"pull-api-{number}", lambda s: s["pulls"]["details"])
        ok_if("a press on a post opens it", lambda s: s["pulls"]["open"] and s["pulls"]["details"], s)
        click("partFiles")
        ok_if("Files shows its folders", lambda s: "folder-src" in s["probes"] and "file-src/login6.txt" in s["probes"], wait(lambda s: "folder-src" in s["probes"], 5))
        showing = lambda name: wait(lambda s: f"shown-src/{name}" in s["probes"], 5)
        ok_if("the first file is shown", lambda s: "shown-src/login6.txt" in s["probes"], showing("login6.txt"))
        click("fileNext")
        ok_if("a press shows the next file", lambda s: "shown-src/more6.txt" in s["probes"], showing("more6.txt"))
        key(0x50)
        ok_if("P goes back, also when the button just came to its end", lambda s: "shown-src/login6.txt" in s["probes"], showing("login6.txt"))
        key(0x4E)
        ok_if("N goes on", lambda s: "shown-src/more6.txt" in s["probes"], showing("more6.txt"))
        click("fileBefore")
        ok_if("a press shows the one before", lambda s: "shown-src/login6.txt" in s["probes"], showing("login6.txt"))
        key(0x4E)
        ok_if("and N goes on after it", lambda s: "shown-src/more6.txt" in s["probes"], showing("more6.txt"))
        key(0x4E)
        time.sleep(0.3)
        ok_if("after the last file N does nothing", lambda s: "shown-src/more6.txt" in s["probes"], state())
        click("fileBefore")
        ok_if("and the first one is back", lambda s: "shown-src/login6.txt" in s["probes"], showing("login6.txt"))
        there = state()["probes"]["shown-src/login6.txt"]
        click("filesFold")
        s = wait(lambda s: "file-src/login6.txt" not in s["probes"] and s["probes"]["shown-src/login6.txt"][0] < there[0] - 150, 5)
        ok_if("a press folds the list of files away, and the lines get its room", lambda s: "folder-src" not in s["probes"] and s["probes"]["shown-src/login6.txt"][0] < there[0] - 150, s, (there, s["probes"].get("shown-src/login6.txt")))
        key(0x4E)
        ok_if("N goes on without the list, and it stays folded", lambda s: "shown-src/more6.txt" in s["probes"] and "folder-src" not in s["probes"], showing("more6.txt"))
        click("partOverview")
        click("partFiles")
        ok_if("it is still folded after another part of the page", lambda s: "shown-src/more6.txt" in s["probes"] and "folder-src" not in s["probes"], showing("more6.txt"))
        click("fileBefore")
        showing("login6.txt")
        s = press("filesFold", lambda s: "file-src/login6.txt" in s["probes"])
        ok_if("a second press brings the list back", lambda s: "folder-src" in s["probes"] and "file-src/login6.txt" in s["probes"] and s["probes"]["shown-src/login6.txt"] == there, s, (there, s["probes"].get("shown-src/login6.txt")))
        click("folder-src")
        ok_if("a press on a folder closes it", lambda s: "file-src/login6.txt" not in s["probes"], wait(lambda s: "file-src/login6.txt" not in s["probes"], 5))
        clipboard = user32.GetClipboardSequenceNumber()
        s = press("pullLink", lambda s: s["pulls"]["copied"])
        ok_if("Copy link copies, and not in an automated run", lambda s: s["pulls"]["copied"].endswith(f"/acme/api/pull/{number}") and user32.GetClipboardSequenceNumber() == clipboard, s)
        # ---- a review that is stopped, with each of the two buttons
        click("partReview")
        had = len(state()["pulls"]["reviews"])
        cli_steps(codex, {"wait_ms": 60000})
        for first, stops in (("reviewFirst", "reviewStop"), ("reviewStart", "reviewCancel")):
            before = len(starts(codex))
            click(first)
            wait(lambda s: s["pulls"]["reviewRun"] and stops in s["probes"] and len(starts(codex)) > before, 20)
            s = press(stops, lambda s: not s["pulls"]["reviewRun"])
            ok_if(f"{stops} stops the review and keeps nothing", lambda s: len(starts(codex)) == before + 1 and not s["pulls"]["reviewRun"] and "was stopped" in notice(s) and len(s["pulls"]["reviews"]) == had, s)
        cli_steps(codex, {"review": {"verdict": "needs_changes", "summary": "One case is missing.", "findings": [{"repository": "api", "path": "src/login6.txt", "line": 1, "severity": "high", "title": "An empty name is accepted", "detail": "Nothing checks it."}]}})
        click("partReview")
        had = len(state()["pulls"]["reviews"])
        n = len(gh_log())
        s = press("reviewFirst", lambda s: len(s["pulls"]["reviews"]) == had + 1, 40)
        ok_if("the button runs the review", lambda s: s["pulls"]["reviews"][0]["verdict"] == "Needs changes" and "review" not in s["pulls"]["errors"], s)
        check("and nothing is written for it", writes(n) == [], writes(n))
        if state()["pulls"]["reviews"][0]["verdict"] == "Needs changes":
            click("finding0-0")
            ok_if("a press on a finding shows its file, also in a closed folder", lambda s: "file-src/login6.txt" in s["probes"], wait(lambda s: "file-src/login6.txt" in s["probes"], 5))
            click("partReview")
        s = press("reviewPost", lambda s: s["pulls"]["post"])
        ok_if("Post opens the dialog and sends nothing", lambda s: s["pulls"]["post"]["pull"]["number"] == number and writes(n) == [], s)
        s = press("dialogCancel", lambda s: not s["pulls"]["post"])
        ok_if("Cancel closes it and sends nothing", lambda s: not s["pulls"]["post"] and writes(n) == [], s, writes(n))
        press("reviewPost", lambda s: s["pulls"]["post"])
        click("postText")
        type_text("ZZ9 ")
        shown = state()["pulls"]["post"]["text"]["hash"]
        s = press("postConfirm", lambda s: not s["pulls"]["post"])
        posts = [c["body"] for c in calls(n) if c["method"] == "POST"]
        check("exactly the text of the dialog is posted, as a comment", len(posts) == 1 and posts[0]["event"] == "COMMENT" and "ZZ9" in posts[0]["body"] and text_hash(posts[0]["body"]) == shown, (posts, shown))
        s = press("reviewCode", lambda s: s["page"] == "Code")
        ok_if("Open in Code goes to the work of the ticket", lambda s: s["page"] == "Code" and s["code"]["ticket"] == 6, s, (s["page"], s.get("code")))
        s = press("nav-pulls", lambda s: s["page"] == "Pulls")
        if not s["pulls"]["open"]:
            press(f"pull-api-{number}", lambda s: s["pulls"]["details"])
        click("partReview")
        click("reviewDelete")
        ok_if("Delete asks first", lambda s: "confirmAction" in s["probes"] and len(s["pulls"]["reviews"]) == had + 1, wait(lambda s: "confirmAction" in s["probes"], 5))
        s = press("confirmAction", lambda s: len(s["pulls"]["reviews"]) == had)
        ok_if("and then deletes", lambda s: len(s["pulls"]["reviews"]) == had, s)
        n = len(gh_log())
        press("pullRefresh", lambda s: len(calls(n)) >= 2)
        check("Refresh of a pull request reads it", any(c["path"].startswith(f"repos/acme/api/pulls/{number}") for c in calls(n)) and writes(n) == [], calls(n))
        s = press("pullBack", lambda s: not s["pulls"]["open"])
        ok_if("Back goes to the list", lambda s: not s["pulls"]["open"] and f"pull-api-{number}" in wait(lambda s: f"pull-api-{number}" in s["probes"], 5)["probes"], s)

        # ---- the step that is offered for a shared ticket
        open_project(projects[org], back_to_pulls=True)
        merge("api", 4)
        merge("web", 4)
        n = len(gh_log())
        s = press("pullsRefresh", lambda s: about(s, 4)["offer"] == "DONE")
        ok_if("the page offers DONE and moves nothing", lambda s: "pullStep4" in wait(lambda s: "pullStep4" in s["probes"], 5)["probes"] and writes(n) == [], s)
        s = press("pullStep4", lambda s: column(s, 4) == "DONE")
        ok_if("the press on it moves the ticket, once", lambda s: column(s, 4) == "DONE" and writes(n) == [("PATCH", f"repos/{BOARD}/issues/{issue[4]}")], s, writes(n))
        check("no meeting text, folder or token got out with the presses", leaks() == [], leaks())
        stop()

        # ================= pair programming: the findings go back to the CLI that wrote the code
        make_ticket(8, "personal", projects["personal"]["id"], ids["personal"][:1])
        make_session(8, "personal", ids["personal"][:1])
        commit(8, "api", "login8.txt", "fixed\n", "Repair the sign-in form")
        for number, author in ((9, "codex"), (10, None), (11, "claude")):
            make_ticket(number, "personal", projects["personal"]["id"], ids["personal"][:1])
            make_session(number, "personal", ids["personal"][:1], author)
            commit(number, "api", f"login{number}.txt", "fixed\n", "Repair the sign-in form")
        folder = os.path.dirname(tree(8, "api"))
        findings = os.path.join(folder, "FINDINGS.md")
        start()
        open_project(projects["personal"])
        do("code-choose 8", lambda s: s["page"] == "Code" and s["code"]["ticket"] == 8)
        pair = lambda s: s["code"]["pair"] or {"step": None}
        s = wait(lambda s: s["code"]["clis"], 10)
        ok_if("pair programming is off at first, and nothing of it is on the page", lambda s: not s["code"]["pairs"] and s["code"]["pair"] is None and not [p for p in s["probes"] if p.startswith("pair")], s)
        cmd("pair-send 8")
        ok_if("and a command for it only says where it is switched on", lambda s: "Pair programming is off" in notice(s), wait(lambda s: "Pair programming is off" in notice(s), 5))
        do("page settings", lambda s: s["page"] == "Settings")
        click("settings:code")
        wait(lambda s: "pairProgramming" in s["probes"], 5)
        click("pairProgramming")
        s = wait(lambda s: "saveSettings" in s["probes"], 5)
        ok_if("the switch is stored with Save and not before", lambda s: "saveSettings" in s["probes"] and not s["code"]["pairs"], s)
        x, y = place("saveSettings")
        at = (int(y) & 0xFFFF) << 16 | (int(x) & 0xFFFF)
        for message, keys in ((0x0200, 0), (0x0201, 1), (0x0202, 0)):
            post(message, keys, at, 0.15)
        s = wait(lambda s: s["code"]["pairs"], 10)
        ok_if("Save switches it on", lambda s: s["code"]["pairs"] and json.load(open(os.path.join(data, "workbench-settings.json")))["pairProgramming"] is True, s)

        # The CLI that wrote the code waits at a question, the worst moment for text from elsewhere.
        cli_steps(claude, {"ask": "Run the command?", "yes": [{"commit": {"in": "*", "file": "answered.txt", "text": "y\n", "message": "Not agreed"}}]}, {"echo_lines": True})
        before, n, p = len(starts(claude)), len(gh_log()), len(pushed())
        do("code-choose 8", lambda s: s["page"] == "Code")
        cmd("code-open-cli 8")
        s = wait(lambda s: len(starts(claude)) > before and any(t["program"] for t in s["code"]["tabs"]), 30)
        answers = lambda: [e for e in cli_log(claude) if e["event"] == "answer"]
        ok_if("the bar offers the other CLI for the review", lambda s: pair(s)["step"] == "Ask { again: false }" and "Codex can review" in pair(s)["words"][1] and "pairReview" in s["probes"], wait(lambda s: "pairReview" in s["probes"], 5))
        cli_steps(codex, {"review": {"verdict": "needs_changes", "summary": "One case is missing.", "findings": [{"repository": "{repository}", "path": "{path}", "line": 1, "severity": "high", "title": "An empty name is accepted", "detail": "Nothing checks it."}]}})
        s = press("pairReview", lambda s: pair(s)["step"] == "Found", 40)
        ok_if("the review comes to the bar, in its first round", lambda s: pair(s)["step"] == "Found" and pair(s)["author"] == "claude" and "1 finding. Round 1 of 3." == pair(s)["words"][1], s, s["code"]["pair"])
        s = press("pairSend", lambda s: s["code"]["pairAsk"])
        ok_if("with the CLI still open it asks first", lambda s: s["code"]["pairAsk"] == "claude" and not os.path.exists(findings) and len(starts(claude)) == before + 1, s)
        s = press("dialogCancel", lambda s: not s["code"]["pairAsk"])
        ok_if("Cancel does nothing", lambda s: pair(s)["step"] == "Found" and not os.path.exists(findings), s)
        clipboard = user32.GetClipboardSequenceNumber()
        press("pairSend", lambda s: s["code"]["pairAsk"])
        s = press("pairCopy", lambda s: pair(s)["step"] == "Sent")
        text = open(findings, encoding="utf8").read() if os.path.exists(findings) else ""
        ok_if("Copy message writes the file and leaves the terminal alone", lambda s: pair(s)["step"] == "Sent" and len(starts(claude)) == before + 1 and len(s["code"]["tabs"]) == 1 and user32.GetClipboardSequenceNumber() == clipboard, s)
        check("the file has the finding as a quote, with its place", "> An empty name is accepted" in text and "File: api/login8.txt, line 1" in text and not [m for m in MARKS if m in text.replace(folder, "")], text)
        time.sleep(1.5)
        check("the open question got no answer", answers() == [], answers())
        cli_steps(claude, {"commit": {"in": "*", "file": "login8.txt", "text": "fixed again\n", "message": "Check the name"}})
        press("pairSend", lambda s: s["code"]["pairAsk"])
        s = press("pairClose", lambda s: len(starts(claude)) == before + 2 and pair(s)["step"] == "Ask { again: true }", 40)
        ok_if("Close it and send ends the old one, and a new one gets the message", lambda s: len(s["code"]["tabs"]) == 1 and len(starts(claude)) == before + 2 and "FINDINGS.md" in starts(claude)[-1]["args"][-1] and os.path.samefile(starts(claude)[-1]["cwd"], folder), s, (starts(claude)[-1], s["code"]["tabs"]))
        check("it asks before it acts, as always", starts(claude)[-1]["args"][:2] == ["--permission-mode", "default"], starts(claude)[-1]["args"])
        check("the question of the old one was never answered", answers() == [] and not os.path.exists(os.path.join(tree(8, "api"), "answered.txt")), answers())
        ok_if("the commit of the fix is seen, and it counts as one round", lambda s: pair(s)["step"] == "Ask { again: true }" and len(stored_session(8)["pairSent"]) == 1, s, s["code"]["pair"])
        cmd("pair-send 8")
        ok_if("an old review is not sent", lambda s: "The code changed since that review" in notice(s) and len(starts(claude)) == before + 2, wait(lambda s: "changed since that review" in notice(s), 5))
        cli_steps(codex, {"review": {"verdict": "ready", "summary": "It is there now.", "findings": []}})
        s = press("pairReview", lambda s: pair(s)["step"] == "Ready", 40)
        ok_if("the next review ends it", lambda s: pair(s)["step"] == "Ready" and "pairSend" not in s["probes"], s, s["code"]["pair"])
        s = press("pairRead", lambda s: s["page"] == "Pulls" and s["pulls"]["changes"])
        ok_if("Read shows the review on Pull requests", lambda s: s["page"] == "Pulls" and "reviewDelete" in s["probes"], wait(lambda s: "reviewDelete" in s["probes"], 5))
        do("focus", lambda s: s["focusActive"])
        cmd("pair-go-on 8")
        ok_if("Meeting focus holds all of it", lambda s: len(stored_session(8)["pairSent"]) == 1, wait(lambda s: s["heldMessages"], 5))
        do("leave-focus", lambda s: not s["focusActive"])
        # Reverse the roles. Exercise cancellation and failure before the first successful review.
        do("code-choose 9", lambda s: s["code"]["ticket"] == 9 and "pairReview" in s["probes"])
        cli_steps(claude, {"wait_ms": 60000})
        click("pairReview")
        s = wait(lambda s: s["pulls"]["reviewRun"] and "pairCancel" in s["probes"], 20)
        ok_if("Claude reviews the work of Codex", lambda s: s["pulls"]["reviewRun"]["reviewer"] == "claude", s)
        s = press("pairCancel", lambda s: "pairReview" in s["probes"] and not s["pulls"]["reviewRun"])
        ok_if("cancel from Code leaves no findings", lambda s: pair(s)["sent"] == 0 and "pairSend" not in s["probes"], s)
        cli_steps(claude, {"answer": "not review JSON"})
        s = press("pairReview", lambda s: "review" in s["pulls"]["errors"] and "pairReview" in s["probes"], 40)
        ok_if("an invalid answer explains the failure and offers a retry", lambda s: "was not reviewed" in pair(s)["words"][1], s, pair(s))

        needs_fix = {"review": {"verdict": "needs_changes", "summary": "Check the name.", "findings": [
            {"repository": "{repository}", "path": "{path}", "line": 1, "severity": "high", "title": "An empty name", "detail": "Nothing checks it."}]}}
        cli_steps(claude, needs_fix)
        for turn in range(1, 4):
            s = press("pairReview", lambda s: pair(s)["step"] == "Found", 40)
            ok_if(f"round {turn} goes to Codex", lambda s: pair(s)["author"] == "codex" and pair(s)["sent"] == turn - 1, s, pair(s))
            count = len(starts(codex))
            cli_steps(codex, {"commit": {"in": "*", "file": "login9.txt", "text": f"fix {turn}\n", "message": "Check the name"}})
            s = press("pairSend", lambda s: len(starts(codex)) > count and pair(s)["step"] == "Ask { again: true }", 40)
            check("a fresh Codex gets the findings once", len(starts(codex)) == count + 1 and "FINDINGS.md" in starts(codex)[-1]["args"][-1] and len(stored_session(9)["pairSent"]) == turn, pair(s))
        s = press("pairReview", lambda s: "pairGoOn" in s["probes"], 40)
        ok_if("after three rounds the decision stays with the person", lambda s: pair(s)["words"][0] == "3 rounds are done" and "pairSend" not in s["probes"], s)
        s = press("pairGoOn", lambda s: "pairSend" in s["probes"])
        ok_if("Go on makes a new round possible", lambda s: pair(s)["sent"] == 0, s)

        do("code-choose 10", lambda s: s["code"]["ticket"] == 10 and "pairReview" in s["probes"])
        for tool in (claude, codex):
            cli_steps(tool, needs_fix)
        s = press("pairReview", lambda s: pair(s)["step"] == "Found", 40)
        ok_if("no author is guessed", lambda s: pair(s)["author"] is None, s, pair(s))
        cmd("pair-send 10")
        wait(lambda s: "does not say which tool" in notice(s), 5)
        check("without an author Send cannot write findings", not os.path.exists(os.path.join(os.path.dirname(tree(10, "api")), "FINDINGS.md")), pair(s))
        check("pair programming wrote nothing to GitHub and pushed nothing", writes(n) == [] and len(pushed()) == p, writes(n))
        stop()

        # Only the explicit create pushes. A review must read the PR even with newer local commits.
        start()
        open_project(projects["personal"])
        do("page pulls", lambda s: s["page"] == "Pulls")
        do("pull-create 11", lambda s: s["pulls"]["create"] and not s["pulls"]["create"]["checking"])
        do("pull-confirm", lambda s: steps(s) == {"api": "done"}, 40)
        do("pull-close-create")
        stop()
        commit(11, "api", "login11.txt", "local only\n", "Newer change")
        start()
        open_project(projects["personal"])
        do("code-choose 11", lambda s: s["code"]["ticket"] == 11 and "pairReview" in s["probes"])
        s = wait(lambda s: "newest commits" in pair(s)["words"][1], 15)
        ok_if("an open PR warns about the newer local commit", lambda s: "pull request" in pair(s)["words"][1], s)
        cli_steps(codex, needs_fix)
        n, p = len(gh_log()), len(pushed())
        s = press("pairReview", lambda s: pair(s)["step"] == "Found", 40)
        check("the PR is read without pushing the local changes", any("/pulls/" in c["path"] for c in calls(n)) and not writes(n) and len(pushed()) == p, pair(s))
        stop()

        # ================= the whole run
        either = lambda i: any(a <= i < b for a, b in chosen)
        strangers = [c for i, c in enumerate(gh_log()) if c["args"][0] == "api" and not either(i) and c["account"] != ("bob" if bob_from <= i < bob_until else "alice")]
        check("every call to GitHub was made as the account of the workspace, or the one that was chosen", strangers == [], strangers)
        check("the fake refused nothing", not [c for c in gh_log() if c.get("refused")], [c for c in gh_log() if c.get("refused")])
        check("the active account was never switched", not [c for c in gh_log() if "switch" in c["args"]])
        check("no window was opened for gh", not [c for c in gh_log() if c.get("console_window")])
        found = []
        for root, _, files in os.walk(work):
            for f in files:
                path = os.path.join(root, f)
                if f.endswith(".exe") or f == "fake-gh-scenario.json":
                    continue
                text = open(path, encoding="utf8", errors="ignore").read()
                if TOKEN_WORD in text:
                    found.append(path)
        check("no token is in any file", found == [], found)
        check("no folder of a review is left", not os.path.exists(os.path.join(data, "review-runs")), data)
    finally:
        if pi.hProcess and kernel32.WaitForSingleObject(wt.HANDLE(pi.hProcess), 0) != 0:
            kernel32.TerminateProcess(wt.HANDLE(pi.hProcess), 0)
        user32.CloseDesktop(desktop)
    failed = results.count(False)
    print(f"\n{results.count(True)} passed, {failed} failed")
    sys.exit(1 if failed else 0)


main()
