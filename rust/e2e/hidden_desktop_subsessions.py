"""Native sidebar hit tests and same-project Code sessions on a private Windows desktop."""

import ctypes
import ctypes.wintypes as wt
import json
import os
import shutil
import sys
import tempfile
from pathlib import Path

from hidden_app import HiddenApp, check, run, user32


def exercise(a, folder, log):
    def click(key):
        assert a.click(key), key

    def shown(key, seconds=10):
        return key in a.wait(lambda s: key in s["probes"], seconds)["probes"]

    def right_click(key):
        assert shown(key), key
        x, y, w, h = a.probes()[key]
        at = position(x + w / 2, y + h / 2)
        a.post(0x200, 0, at, 0.15)
        a.post(0x204, 2, at, 0.1)
        a.post(0x205, 0, at, 0.3)

    def rect():
        r = wt.RECT()
        assert user32.GetWindowRect(a.workspace(), ctypes.byref(r))
        return r.left, r.top, r.right, r.bottom

    def position(x, y):
        return (int(y) & 65535) << 16 | (int(x) & 65535)

    def divider(mode):
        assert shown("divider0")
        x, y, w, h = a.probes()["divider0"]
        x, y = int(x + w / 2), int(y + h / 2)
        hwnd = a.workspace()
        initial = rect()
        a.post(0x200, 0, position(x, y), 0.2)
        p = wt.POINT(x, y)
        assert user32.ClientToScreen(hwnd, ctypes.byref(p))
        # Real input asks Windows which part of the window this is before mouse down.
        hit = user32.SendMessageW(hwnd, 0x84, 0, position(p.x, p.y))
        check(f"{mode} divider is a client control", hit == 1, hit)
        width = a.probes()["sidebar"][2]
        a.post(0x201, 1, position(x, y), 0.1)
        dx = 42 if width < 300 else -42
        for step in range(1, 5):
            a.post(0x200, 1, position(x + dx * step / 4, y), 0.13)
        dragged = a.probes()["sidebar"][2]
        check(
            f"{mode} drag changes only sidebar width",
            abs(dragged - width - dx) < 6 and rect() == initial,
            (width, dragged, initial, rect()),
        )
        # Simulate a lost button-up when another window takes capture.
        a.post(0x200, 0, position(x + dx + 80, y), 0.25)
        a.post(0x200, 0, position(x - 80, y), 0.25)
        released = a.probes()["sidebar"][2]
        a.post(0x202, 0, position(x - 80, y), 0.15)
        check(
            f"{mode} missing button up stops resizing on the next unpressed move",
            abs(released - dragged) < 2,
            (released, dragged),
        )
        click("toggleSidebar")
        check(f"{mode} collapsing leaves the window in place", "sidebar" not in a.probes() and rect() == initial)
        click("toggleSidebar")
        check(
            f"{mode} expanding preserves the width",
            shown("sidebar") and abs(a.probes()["sidebar"][2] - dragged) < 2 and rect() == initial,
        )
        click("nav-code")
        check(f"{mode} next click works", a.wait(lambda s: s["page"] == "Code")["page"] == "Code")
        a.page("projects")

    a.start()
    a.page("projects")
    a.post(0x112, 0xF030, 0, 0.55)
    check("Window is maximized", bool(user32.IsZoomed(a.workspace())))
    divider("Maximized")
    a.key(0x7A)
    check("F11 hides the caption", "titleBar" not in a.probes())
    divider("Fullscreen")
    a.key(0x7A)
    a.post(0x112, 0xF120, 0, 0.55)
    a.page("projects")
    click("newProject")
    click("projectFolder")
    a.type(str(folder))
    click("saveProjectName")
    click("projectCode")
    assert shown("newSubSession")

    def sessions():
        return a.state()["code"]["projectSessions"]

    def current():
        return a.state()["code"]["projectSession"]

    def starts():
        if not log.exists():
            return []
        return [r for r in map(json.loads, log.read_text().splitlines()) if r["event"] == "start"]

    def running(count):
        state = a.wait(
            lambda s: (
                len(starts()) == count
                and "codeTerminal" in s["probes"]
                and not any(t["starting"] for t in s["code"]["tabs"])
            ),
            25,
        )
        assert len(starts()) == count, (starts(), a.notice(state))
        return state["code"]

    def ctrl(key):
        from hidden_app import kernel32

        me = kernel32.GetCurrentThreadId()
        tid = user32.GetWindowThreadProcessId(a.workspace(), None)
        assert user32.AttachThreadInput(me, tid, True)
        try:
            keys = (ctypes.c_ubyte * 256)()
            keys[17] = keys[0xA2] = 128
            user32.SetKeyboardState(keys)
            a.key(ord(key))
        finally:
            user32.SetKeyboardState((ctypes.c_ubyte * 256)())
            user32.AttachThreadInput(me, tid, False)

    main = current()
    check(
        "First project opens an unnamed session without a ticket",
        sessions()[0]["name"] == "New session" and not a.state()["allTicketCount"],
    )
    click("projectStart-codex")
    running(1)
    a.type("Could you please fix checkout retries?")
    check("draft text does not name the session", sessions()[0]["name"] == "New session")
    a.key(13)
    check("Codex first request names the project session", sessions()[0]["name"] == "Fix checkout retries", sessions())
    check("Codex tab uses the automatic name", a.state()["code"]["tabs"][0]["label"] == "Fix checkout retries")
    a.type("Now test the result")
    a.key(13)
    check("Later messages preserve the title", sessions()[0]["name"] == "Fix checkout retries")
    click("codeAdd")
    click("menuNewTerminal")
    assert shown("codeTab2")
    click("splitRight")
    assert shown("secondTerminal")
    first_tabs = [t["id"] for t in a.state()["code"]["tabs"]]
    click("newSubSession")
    click("sessionName")
    a.type("fix checkout retries")
    click("saveSession")
    check("Duplicate names are rejected", shown("sessionName") and len(sessions()) == 1)
    ctrl("A")
    a.type("Review")
    a.key(13)
    assert shown("projectStart-claude")
    review = current()
    check(
        "New session has its own empty launcher",
        review != main
        and len(sessions()) == 2
        and sessions()[-1]["name"] == "Review"
        and "codeTab1" not in a.probes()
        and len(starts()) == 1,
        sessions(),
    )
    click("historyBack")
    check("Back restores Main and its running tabs without another launch",
          shown("codeTab2") and current() == main and len(starts()) == 1
          and [tab["id"] for tab in a.state()["code"]["tabs"]] == first_tabs)
    click("historyForward")
    check("Forward returns to the empty session without launching a shell",
          shown("projectStart-claude") and current() == review and "codeTab1" not in a.probes()
          and len(starts()) == 1 and [tab["id"] for tab in a.state()["code"]["tabs"]] == first_tabs)
    click("projectStart-claude")
    code = running(2)
    a.type("Review checkout code")
    a.key(13)
    check("User-provided names are preserved", sessions()[-1]["name"] == "Review")
    check(
        "The two tools run in the same folder in separate sessions",
        [s["cli"] for s in starts()] == ["codex", "claude"]
        and all(Path(s["cwd"]) == folder for s in starts())
        and all(t["running"] for t in code["tabs"])
        and "codeTab2" not in a.probes()
        and code["tabs"][-1]["session"] == review,
    )
    right_click("codeTab1")
    check("Tab menu distinguishes closing a terminal from deleting the session",
          shown("menuCloseTab") and "closeSession" in a.probes())
    click("renameSession")
    assert shown("sessionName")
    a.type("Refactor")
    click("saveSession")
    check(
        "Rename keeps the same session and process",
        sessions()[-1]["name"] == "Refactor" and current() == review and len(starts()) == 2,
    )
    check("Claude tab follows the manual rename", a.state()["code"]["tabs"][-1]["label"] == "Refactor")
    right_click("subSession-" + main)
    click("renameSession")
    assert shown("sessionName")
    a.type("Refactor")
    a.key(13)
    check("The background session cannot take a duplicate name", shown("sessionName") and current() == review)
    ctrl("A")
    a.type("Checkout QA")
    a.key(13)
    check("Right-click targets the background session without switching away",
          current() == review and sessions()[0]["name"] == "Checkout QA"
          and a.state()["code"]["tabs"][0]["label"] == "Checkout QA"
          and a.state()["code"]["tabs"][1]["label"] != "Checkout QA")
    right_click("subSession-" + main)
    click("renameSession")
    assert shown("sessionName")
    a.type("Fix checkout retries")
    a.key(13)
    click("subSession-" + main)
    check(
        "Sidebar restores Main tabs and split",
        shown("secondTerminal")
        and current() == main
        and "codeTab2" in a.probes()
        and a.state()["code"]["active"] == 2
        and [t["id"] for t in a.state()["code"]["tabs"]][:2] == first_tabs,
    )
    # Two CLI conversations and an ordinary shell in one checkout. The saved
    # active pane must survive even if the UI never runs its quit hook.
    click("codeTab1")
    layout = json.loads(a.read("terminal-layout.json"))
    check("Selecting a pane checkpoints all three tabs immediately",
          layout["active"] == first_tabs[0] and len(layout["tabs"]) == 3)
    a.kill()
    a.start()

    def reattached(active):
        s = a.wait(lambda s: "secondTerminal" in s["probes"] and "codeTerminal" in s["probes"]
                   and len(s["code"]["tabs"]) == 3
                   and all(t["running"] and not t["starting"] for t in s["code"]["tabs"]), 25)
        return (s["code"]["projectSession"] == main and s["code"]["active"] == active
                and [t["id"] for t in s["code"]["tabs"]][:2] == first_tabs
                and all(t["running"] and not t["starting"] for t in s["code"]["tabs"])
                and "secondTerminal" in s["probes"] and len(starts()) == 2)

    check("A hard desktop exit preserves both CLIs, the shell and the selected split pane", reattached(1))
    click("codeTab2")
    a.cmd("quit")
    assert shown("codeKeepRunning")
    click("codeKeepRunning")
    assert a.ended()
    a.kill()
    a.start()
    check("Keep terminals running reconnects without launching either CLI again", reattached(2))
    click("focusView")
    click("sessionSwitch")
    click("selectSession-" + review)
    check(
        "Focus view can switch sessions without the sidebar",
        shown("codeTerminal")
        and current() == review
        and "codeTab2" not in a.probes()
        and "secondTerminal" not in a.probes()
        and "sidebar" not in a.probes(),
    )
    click("focusView")
    click("codeProjects")
    click("projectCode")
    check("Reopening the project returns to its last session", shown("sessionSwitch") and current() == review)
    click("sessionSwitch")
    click("closeSession")
    check("Closing a running session requires confirmation", shown("confirmCloseSession") and len(sessions()) == 2)
    a.key(27)
    check("Cancel leaves terminals running", all(t["running"] for t in a.state()["code"]["tabs"]))
    click("addSession-" + main)
    click("saveSession")
    empty = current()
    check(
        "Sidebar can add a third session without starting a program",
        empty not in [main, review] and len(sessions()) == 3 and len(starts()) == 2,
    )
    ctrl("K")
    assert shown("command0")
    a.type("refactor")
    a.key(13)
    state = a.wait(lambda s: s["code"]["projectSession"] == review and s["code"]["cursor"])
    check(
        "Ctrl+K returns from an empty session to the named session and focuses the terminal",
        current() == review and state["code"]["cursor"] and len(starts()) == 2,
    )
    click("subSession-" + empty)
    assert shown("projectStart-codex")
    a.cmd("quit")
    if shown("codeQuitNow", 5):
        click("codeQuitNow")
    assert a.ended()
    a.kill()
    a.start()
    assert shown("newSubSession")
    restored = a.wait(lambda s: len(s["code"]["clis"]) == 2 and bool(s["code"]["shells"]))
    check(
        "Restart rediscovers both project tools and shells without starting a program",
        {cli["cli"] for cli in restored["code"]["clis"] if cli["path"]} == {"codex", "claude"}
        and restored["code"]["shells"]
        and {"projectStart-codex", "projectStart-claude"} <= set(restored["probes"])
        and len(starts()) == 2,
        restored["code"]["clis"],
    )
    check(
        "Restart restores the empty session and stopped tabs",
        current() == empty
        and [f["name"] for f in sessions()] == ["Fix checkout retries", "Refactor", "Session 2"]
        and len(starts()) == 2
        and len(a.state()["code"]["tabs"]) == 3
        and [a.state()["code"]["tabs"][i]["label"] for i in (0, 2)] == ["Fix checkout retries", "Refactor"]
        and not any(t["running"] for t in a.state()["code"]["tabs"]),
        sessions(),
    )
    click("subSession-" + review)
    click("codeRestart")
    running(3)
    click("subSession-" + main)
    click("codeTab1")
    click("codeRestart")
    running(4)
    check(
        "Reopen starts only the chosen tools in their original groups",
        starts()[2]["cli"] == "claude" and starts()[3]["cli"] == "codex" and shown("divider2"),
    )
    right_click("subSession-" + review)
    click("closeSession")
    check("Right-click deletion asks about only the inactive session", shown("confirmCloseSession") and current() == main)
    click("confirmCloseSession")
    state = a.wait(lambda s: len(s["code"]["projectSessions"]) == 2)
    check(
        "Close only ends the chosen session and keeps project files",
        current() == main
        and len(sessions()) == 2
        and all(t["session"] == main for t in state["code"]["tabs"])
        and state["code"]["tabs"][0]["running"]
        and (folder / "readme.txt").read_text() == "original"
        and not (folder / ".git").exists()
        and not state["allTicketCount"],
    )
    click("subSession-" + empty)
    click("projectStart-claude")
    running(5)
    a.type("Fix checkout retries")
    a.key(13)
    check("Claude names an empty shared session and avoids a collision",
          sessions()[-1]["name"] == "Fix checkout retries 2", sessions())
    # End the remaining session normally before deleting the disposable checkout.
    # A hard kill can leave the Windows shell holding its working directory briefly.
    a.cmd("quit")
    if shown("codeQuitNow", 5):
        click("codeQuitNow")
    check("The app quits with the remaining shared terminal open", a.ended(15))


def main():
    app, mock = map(os.path.abspath, sys.argv[1:3])
    with tempfile.TemporaryDirectory(prefix="mc-subsession-") as tmp:
        root = Path(tmp)
        folder = root / "Checkout UI"
        folder.mkdir()
        (folder / "readme.txt").write_text("original")
        a = HiddenApp("sessions", app, mock, str(root / "profile"), "Ctrl+Shift+F18")
        try:
            for name in ("claude", "codex"):
                exe = root / (name + ".exe")
                shutil.copyfile(Path(mock).with_name("commit-bird-fake-cli.exe"), exe)
                a.env["COMMIT_BIRD_" + name.upper()] = str(exe)
            scenario, log = root / "scenario.json", root / "starts.jsonl"
            scenario.write_text(json.dumps({"steps": [{"print": "Ready\n"}, {"echo_lines": True}]}))
            a.env.update(FAKE_CLI_LOG=str(log), FAKE_CLI_SCENARIO=str(scenario))
            exercise(a, folder, log)
        finally:
            a.close()


if __name__ == "__main__":
    run(main)
