"""Exercise real Git and two fake CLI processes in a disposable Windows desktop."""

import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from hidden_app import HiddenApp, check, run


def git(folder, *args):
    return subprocess.run(
        ["git", "-C", str(folder), *args],
        check=True,
        capture_output=True,
        text=True,
        env=dict(os.environ, GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1", GIT_TERMINAL_PROMPT="0"),
    ).stdout.strip()


def commit(folder, filename, body):
    (folder / filename).write_text(body)
    git(folder, "add", "--", filename)
    git(folder, "commit", "-qm", "Edit " + filename)


def exercise(a, repo, log):
    def click(key):
        assert a.click(key), (key, a.notice(), a.probes().keys())

    def shown(key, seconds=15):
        state = a.wait(lambda s: key in s["probes"], seconds)
        assert key in state["probes"], (key, a.notice(state), state["probes"].keys())
        return state

    def current():
        c = a.state()["code"]
        return next(f for f in c["projectSessions"] if f["id"] == c["projectSession"])

    def new(name, shared=False):
        click("newSubSession")
        shown("modeIsolated")
        if shared:
            click("modeShared")
        click("sessionName")
        a.type(name)
        click("saveSession")
        state = a.wait(lambda s: s["code"]["projectSessions"][-1]["name"] == name, 20)
        assert current()["name"] == name, (a.notice(state), state["code"]["projectSessions"])
        return current()

    def start(cli, n):
        click("projectStart-" + cli)

        def starts():
            if not log.exists():
                return []
            return [s for s in map(json.loads, log.read_text().splitlines()) if s["event"] == "start"]

        s = a.wait(
            lambda s: (
                len(starts()) == n
                and "codeTerminal" in s["probes"]
                and not any(t["starting"] for t in s["code"]["tabs"])
            ),
            25,
        )
        assert len(starts()) == n, (starts(), a.notice(s))
        return starts()[-1]

    def close():
        click("sessionSwitch")
        click("closeSession")
        click("confirmCloseSession")

    def removed(f):
        state = a.wait(lambda s: all(row["id"] != f["id"] for row in s["code"]["projectSessions"]), 20)
        assert all(row["id"] != f["id"] for row in state["code"]["projectSessions"]), (
            a.notice(state),
            state["code"]["projectSessions"],
        )

    a.start()
    a.page("projects")
    click("newProject")
    click("projectFolder")
    a.type(str(repo))
    click("saveProjectName")
    click("projectCode")
    shown("newSubSession")
    main = current()
    check(
        "Opening an existing project preserves its original folder",
        not main["isolated"] and Path(main["folder"]) == repo,
    )
    (repo / "scratch").write_text("parent work")
    one = new("Design")
    p = Path(one["folder"])
    check(
        "New sessions default to an isolated branch from the committed parent",
        one["isolated"]["parent"] == "main"
        and p != repo
        and not (p / "scratch").exists()
        and (repo / "scratch").read_text() == "parent work",
    )
    (repo / "scratch").unlink()
    first = start("codex", 1)
    two = new("Review")
    q = Path(two["folder"])
    second = start("claude", 2)
    check(
        "Both CLIs run simultaneously in independent worktrees without a ticket",
        p != q
        and Path(first["cwd"]) == p
        and Path(second["cwd"]) == q
        and all(t["running"] and t["program"] for t in a.state()["code"]["tabs"])
        and not a.state()["allTicketCount"]
        and git(p, "branch", "--show-current") != git(q, "branch", "--show-current")
        and two["isolated"]["parent"] == "main",
    )
    a.cmd("terminal-text 1 y")
    s = a.wait(lambda s: "needs attention in Design" in a.notice(s), 8)
    check(
        "An explicit bell identifies the background agent without copying terminal output",
        "needs attention in Design" in a.notice(s)
        and "private" not in a.notice(s)
        and s["code"]["projectSessions"][1]["status"] == "Needs attention",
        a.notice(s),
    )
    a.cmd("terminal-text 2 y")
    shared = new("Shared check", True)
    check(
        "Explicit Shared from an isolated session uses the original checkout",
        not shared["isolated"] and Path(shared["folder"]) == repo and "reviewMerge" not in a.probes(),
    )
    close()
    removed(shared)
    click("subSession-" + one["id"])
    (p / "file.txt").write_text("session 1\n")
    check(
        "Session edits never leak into the other checkout",
        (q / "file.txt").read_text() == "base\n" and (repo / "file.txt").read_text() == "base\n",
    )
    click("reviewMerge")
    state = shown("mergeBlocked")
    check(
        "Uncommitted edits have a diff but cannot be merged",
        "localDiff" in state["probes"] and "confirmMerge" not in state["probes"],
    )
    a.key(27)
    commit(p, "file.txt", "session 1\n")
    commit(q, "file.txt", "session 2\n")
    close()
    state = a.wait(lambda s: "Merge its commits" in a.notice(s), 15)
    check(
        "Closing unmerged work leaves the branch and terminal running",
        "Merge its commits" in a.notice(state) and p.exists() and all(t["running"] for t in state["code"]["tabs"]),
        a.notice(state),
    )
    click("localChanges")
    shown("localDiff")
    check("Committed session diff is available from Changes", "confirmMerge" not in a.probes())
    a.key(27)
    click("reviewMerge")
    shown("confirmMerge")
    commit(repo, "parent.txt", "advanced\n")
    click("confirmMerge")
    state = a.wait(lambda s: "changed" in a.notice(s), 15)
    check(
        "A stale preview cannot overwrite a newer parent",
        "changed" in a.notice(state) and (repo / "file.txt").read_text() == "base\n" and p.exists(),
        a.notice(state),
    )
    click("reviewMerge")
    shown("confirmMerge")
    click("confirmMerge")
    removed(one)
    tabs = a.state()["code"]["tabs"]
    check(
        "Merge updates the parent and cleans up only the selected session",
        not p.exists()
        and q.exists()
        and len(tabs) == 1
        and tabs[0]["running"]
        and tabs[0]["session"] == two["id"]
        and (repo / "file.txt").read_text() == "session 1\n"
        and (repo / "parent.txt").exists()
        and not git(repo, "branch", "--list", "commit-bird/session-" + one["id"]),
    )
    click("subSession-" + two["id"])
    click("reviewMerge")
    state = shown("mergeConflicts")
    check(
        "Conflicts block merge and leave both checked-out files intact",
        "confirmMerge" not in state["probes"]
        and not git(q, "status", "--porcelain")
        and not git(repo, "status", "--porcelain")
        and (q / "file.txt").read_text() == "session 2\n"
        and not any(p.parent.glob("check-*")),
    )
    a.key(27)
    click("subSession-" + main["id"])
    a.cmd("terminal-text 1 /exit")
    s = a.wait(lambda s: "exited in Review" in a.notice(s), 25)
    check(
        "Background CLI exit notifies the user while its shell remains open",
        "exited in Review" in a.notice(s) and s["code"]["tabs"][0]["running"] and not s["code"]["tabs"][0]["program"],
        a.notice(s),
    )
    click("subSession-" + two["id"])
    a.cmd("quit")
    assert a.ended()
    a.kill()
    a.start()
    shown("reviewMerge")
    # Let the checkout verification finish before changing its HEAD. The CLI
    # exited above, so only its original idle shell should come back.
    restored = a.wait(lambda s: "codeTerminal" in s["probes"]
                      and not s["code"]["tabs"][0]["starting"], 25)
    check(
        "Restart reconnects the isolated shell in its original worktree",
        current()["isolated"] == two["isolated"]
        and current()["id"] == two["id"]
        and restored["code"]["tabs"][0]["running"]
        and "codeTerminal" in restored["probes"],
        a.notice(restored),
    )
    git(q, "merge", "--no-edit", "-X", "ours", "main")
    click("reviewMerge")
    shown("confirmMerge")
    click("confirmMerge")
    removed(two)
    check(
        "Resolved session merges and retires its branch without tickets",
        not q.exists()
        and (repo / "file.txt").read_text() == "session 2\n"
        and not git(repo, "branch", "--list", "commit-bird/session-*")
        and not a.state()["allTicketCount"],
    )
    empty = new("Temporary")
    close()
    removed(empty)
    check(
        "Closing an unused isolated session removes its clean worktree",
        not Path(empty["folder"]).exists()
        and git(repo, "worktree", "list").count("[main]") == 1
        and current()["id"] == main["id"],
    )


def main():
    app, mock = map(os.path.abspath, sys.argv[1:3])
    with tempfile.TemporaryDirectory(prefix="isolated parallel ") as temp:
        root = Path(temp)
        repo = root / "Project"
        repo.mkdir()
        git(repo, "init", "-q", "-b", "main")
        git(repo, "config", "user.name", "Test")
        git(repo, "config", "user.email", "test@example.com")
        commit(repo, "file.txt", "base\n")
        a = HiddenApp("isolated", app, mock, str(root / "profile"), "Ctrl+Shift+F19")
        try:
            for name in ("claude", "codex"):
                exe = root / (name + ".exe")
                shutil.copyfile(Path(mock).with_name("commit-bird-fake-cli.exe"), exe)
                a.env["COMMIT_BIRD_" + name.upper()] = str(exe)
            scenario, log = root / "scenario.json", root / "starts.jsonl"
            scenario.write_text(
                json.dumps({"steps": [{"ask": "Ready?", "yes": [{"print": "private\x07\n"}]}, {"echo_lines": True}]})
            )
            a.env.update(FAKE_CLI_LOG=str(log), FAKE_CLI_SCENARIO=str(scenario))
            exercise(a, repo, log)
        finally:
            a.close()


if __name__ == "__main__":
    run(main)
