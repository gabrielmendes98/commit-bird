"""Check the workspace layout and meeting-to-Code flow on an isolated desktop."""

import ctypes
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from hidden_app import HiddenApp, check, kernel32, run, user32


def exercise(a, folder, starts):
    def click(key):
        if not a.click(key):
            raise AssertionError(key)

    def shown(key, seconds=6):
        return key in a.wait(lambda s: key in s["probes"], seconds)["probes"]

    def events():
        if not starts.exists():
            return []
        return [json.loads(row) for row in starts.read_text().splitlines() if row]

    def launches():
        return [item for item in events() if item["event"] == "start"]

    def count():
        return len(launches())

    def shortcut(key, modifier, left):
        me = kernel32.GetCurrentThreadId()
        tid = user32.GetWindowThreadProcessId(a.workspace(), None)
        assert user32.AttachThreadInput(me, tid, True)
        try:
            keys = (ctypes.c_ubyte * 256)()
            keys[modifier] = keys[left] = 128
            user32.SetKeyboardState(keys)
            a.key(key)
        finally:
            user32.SetKeyboardState((ctypes.c_ubyte * 256)())
            user32.AttachThreadInput(me, tid, False)

    def rect():
        r = ctypes.wintypes.RECT()
        assert user32.GetWindowRect(a.workspace(), ctypes.byref(r))
        return r.left, r.top, r.right - r.left, r.bottom - r.top

    def drag(probe, dx, dy):
        x, y, w, h = a.probes()[probe]

        def point(i):
            return (int(y + h / 2 + dy * i) << 16) | int(x + w / 2 + dx * i)

        a.post(0x200, 0, point(0), 0.1)
        a.post(0x201, 1, point(0), 0.1)
        for step in range(1, 6):
            a.post(0x200, 1, point(step / 5), 0.12)
        a.post(0x202, 0, point(1), 0.4)

    title = "12345678-0000-4000-8000-000000000012"
    a.write(
        "meetings/" + title + ".json",
        {
            "id": title,
            "title": "Ship checkout",
            "startedAt": 1700000000000,
            "endedAt": 1700000060000,
            "transcript": "Check the new form. " * 30 + "See the shipping alert.",
            "notes": "## Summary\nSend the update.\n## Decisions\n- Ship on Friday.\n## Action items\n- [ ] Test checkout\n- [x] Write docs",
        },
    )
    a.start()
    a.page("meeting")
    assert shown("commands")
    destinations = {"nav-meeting", "nav-transcript", "nav-history", "nav-context", "nav-modes",
                    "nav-board", "nav-pulls", "nav-projects", "nav-code"}
    check("All destinations share one sidebar", destinations <= set(a.probes()))
    def position(page, back, forward):
        def there(s):
            return s["page"] == page and s["navigation"] == {"back": back, "forward": forward}
        state = a.wait(there, 6)
        return there(state) and not state["session"] and not state["listening"]

    check("The first page has no history in either direction", position("Meeting", False, False))
    click("nav-meeting")
    check("Reopening Meeting adds no history", position("Meeting", False, False))
    click("nav-transcript")
    check("Transcript is the newest page", position("Transcript", True, False))
    click("nav-projects")
    click("historyBack")
    check("Back restores Transcript", a.wait(lambda s: s["page"] == "Transcript", 4)["page"] == "Transcript")
    click("historyForward")
    check("Forward restores Projects", position("Projects", True, False))
    shortcut(0x25, 18, 0xA4)  # Alt+Left
    check("Alt+Left returns to Transcript", position("Transcript", True, True))
    shortcut(0x27, 18, 0xA4)  # Alt+Right
    check("Alt+Right restores Projects", position("Projects", True, False))
    a.page("settings")
    assert shown("settingsClose")
    click("settings:appearance")
    assert shown("themeLight")
    click("historyBack")
    check("Back returns to the previous Settings section", position("Settings", True, True)
          and "themeLight" not in a.probes())
    click("historyBack")
    check("Back leaves Settings for Projects", position("Projects", True, True))
    click("historyForward")
    check("Forward returns to Settings", position("Settings", True, True) and shown("settingsClose"))
    click("historyForward")
    check("Forward restores Appearance settings", position("Settings", True, False) and shown("themeLight"))
    a.side_button()
    check("mouse back visits exactly one Settings section", position("Settings", True, True) and "themeLight" not in a.probes())
    a.side_button()
    check("mouse back leaves Settings", position("Projects", True, True))
    a.side_button(True)
    check("mouse forward returns to Settings", position("Settings", True, True))
    a.side_button(True)
    a.side_button(True)
    check("mouse forward stops at the latest visit", position("Settings", True, False) and shown("themeLight"))
    click("historyBack")
    click("historyBack")
    assert position("Projects", True, True)
    click("nav-meeting")
    check("A new click clears the forward branch", position("Meeting", True, False))
    a.key(0x7A)
    check("F11 keeps navigation in fullscreen", "titleBar" not in a.probes()
          and {"fullscreen", "historyBack", "historyForward"} <= a.probes().keys()
          and position("Meeting", True, False))
    a.key(0x7A)
    check("F11 restores captions", shown("titleBar"))
    click("toggleSidebar")
    check("Collapse releases navigation width", "findMeeting" not in a.probes() and "sidebar" not in a.probes())
    click("historyBack")
    check("Back still works while collapsed", position("Projects", True, True) and "sidebar" not in a.probes())
    click("historyForward")
    check("Forward keeps the sidebar collapsed", position("Meeting", True, False) and "sidebar" not in a.probes())
    shortcut(0x7A, 16, 0xA0)
    check("Shift+F11 keeps navigation hidden", "sidebar" not in a.probes())
    click("focusView")
    click("toggleSidebar")
    check("Navigation returns", shown("findMeeting"))
    width = a.probes()["sidebar"][2]
    drag("divider0", 44, 0)
    check("Drag adjusts sidebar", a.probes()["sidebar"][2] > width + 20, (width, a.probes()["sidebar"]))
    shortcut(ord("K"), 17, 0xA2)
    check("Ctrl+K opens commands", shown("command0", 2))
    if "command0" not in a.probes():
        click("commands")
    assert shown("command0")
    a.type("saved meetings")
    a.key(13)
    check("Search and Enter opens Saved meetings", a.wait(lambda s: s["page"] == "History", 2)["page"] == "History")
    if "dialog" in a.probes():
        a.key(27)
    a.page("projects")
    check("Code available before first tab", shown("nav-code"))
    click("newProject")
    click("projectFolder")
    a.type(str(folder))
    click("saveProjectName")
    assert shown("projectCode")
    shortcut(ord("K"), 17, 0xA2)
    assert shown("command0")
    a.type("checkout ui")
    a.key(13)
    check("Palette opens local folder without a ticket", shown("projectCopyPath") and count() == 0)
    a.cmd("focus")
    assert a.wait(lambda s: s["focusActive"])["focusActive"]
    a.page("history")
    check("Meeting focus disables both history shortcuts", position("History", False, False))
    check(
        "Meeting focus hides workspace and project filters",
        shown("historyDate") and "historyWorkspace" not in a.probes() and "historyProject" not in a.probes(),
    )
    a.cmd("leave-focus")
    assert a.wait(lambda s: not s["focusActive"])["focusActive"] is False
    a.page("history")
    check("Project filter returns without a workspace filter", shown("historyProject") and "historyWorkspace" not in a.probes())
    click("historyDate")
    click("historyDate1")
    check("Date filter hides old meetings", "meeting0" not in a.probes())
    click("clearFilters")
    click("openActions")
    check("Open actions link back to the original", shown("openActions0"))
    a.right_click("openActions0")
    check("an open-actions row has the same menu", shown("archiveProject") and "meetingDetail" not in a.probes())
    click("archiveProject")
    click("linkProject1")
    check("a project can be assigned without opening the meeting", bool(json.loads(a.read("meeting-projects.json"))[title]))
    click("openActions0")
    click("linkProject")
    click("linkProject1")
    assert json.loads(a.read("meeting-projects.json"))[title]
    click("recapFollowUp")
    a.reveal("recapEmail")
    click("recapEmail")
    a.type("Personal edit")
    time.sleep(0.7)
    check("Edited email saved separately", "Personal edit" in a.read("meetings/" + title + ".followup"))
    a.kill()
    a.start()
    a.page("history")
    click("historyProject")
    click("historyProject1")
    click("meeting0")
    click("recapFollowUp")
    check("Edited email survives restart", a.state()["recap"]["edited"])
    a.reveal("recapBriefing")
    click("recapBriefing")
    a.reveal("implement0")
    click("implement0")
    click("singleActionTicket")
    check("Single action ticket opens a review first", shown("confirmTickets") and not a.state()["allTicketCount"])
    a.key(27)
    click("implement0")
    check(
        "Both providers and ticket path",
        {"implement-codex", "implement-claude", "copyInstructions", "singleActionTicket"} <= set(a.probes()),
    )
    # Another window edits the saved link while these instructions are open.
    links = json.loads(a.read("meeting-projects.json"))
    try:
        a.write("meeting-projects.json", {**links, title: "12345678-0000-4000-8000-000000000099"})
        click("implement-codex")
        blocked = a.wait(lambda s: "meeting or project changed" in a.notice(s), 5)
        check(
            "Changed project keeps instructions available and starts no terminal",
            "meeting or project changed" in a.notice(blocked)
            and "implementationInstructions" in blocked["probes"]
            and blocked["page"] == "History" and count() == 0,
        )
        a.key(27)
        click("implement0")
        check(
            "A stale assignment never selects an unrelated checkout",
            shown("implementationFolder") and "copyInstructions" in a.probes()
            and not {"implement-codex", "implement-claude"}.intersection(a.probes()),
        )
        a.key(27)
    finally:
        a.write("meeting-projects.json", links)
    click("implement0")
    click("implement-codex")
    assert shown("codeTerminal", 15)
    state = a.wait(lambda s: count() >= 1, 25)
    started = launches()
    check(
        "Codex started in chosen folder without a ticket",
        len(started) == 1
        and started[0]["cli"] == "codex"
        and Path(started[0]["cwd"]) == folder
        and not state["allTicketCount"],
        (count(), state["allTicketCount"], a.notice(state)),
    )
    click("pasteAction")
    check("Action instructions require a second confirmation", shown("terminalPasteNow"))
    a.key(27)
    click("localChanges")
    check("Real git diff from an ordinary checkout", shown("localDiff", 25))
    a.key(27)
    a.page("history")
    click("meeting0")
    a.reveal("implement0")
    click("implement0")
    click("implementationInstructions")
    shortcut(ord("A"), 17, 0xA2)
    a.type("Review the edited instructions")
    a.key(13)
    a.type("Test checkout")
    click("implement-claude")
    a.wait(lambda s: count() >= 2, 25)
    started = launches()
    check(
        "Claude Code opens in the same project without a ticket",
        len(started) == 2
        and started[1]["cli"] == "claude"
        and Path(started[1]["cwd"]) == folder
        and not a.state()["allTicketCount"],
    )
    click("pasteAction")
    check("No keystrokes before approval", shown("terminalPasteNow") and len(events()) == 2)
    click("terminalPasteNow")
    a.wait(lambda s: '"answer"' in starts.read_text(), 5)
    replies = [json.loads(row) for row in starts.read_text().splitlines() if '"answer"' in row]
    check(
        "Explicit paste uses the edited instructions",
        len(replies) == 1
        and replies[0]["answer"] == "Review the edited instructions"
        and replies[0]["pid"] == started[1]["pid"],
        replies,
    )
    click("dismissTask")
    click("splitRight")
    assert shown("secondTerminal")
    p = a.probes()
    check("Side by side", p["secondTerminal"][0] < p["codeTerminal"][0])
    drag("divider2", -75, 0)
    check(
        "Independent split resizing",
        a.probes()["codeTerminal"][2] > a.probes()["secondTerminal"][2] + 30,
        a.probes()["codeTerminal"],
    )
    click("splitDown")
    p = a.probes()
    check("Stacked", p["secondTerminal"][1] < p["codeTerminal"][1])
    click("secondTerminal")
    check("Click selects other pane", a.state()["code"]["active"] == 1)
    click("pasteAction")
    assert shown("terminalPasteNow")
    a.cmd("terminal-text 1 y")
    a.wait(lambda s: len(events()) >= 4, 10)
    a.cmd("terminal-text 1 /exit")
    state = a.wait(lambda s: not s["code"]["tabs"][0]["program"] and "terminalPasteNow" not in s["probes"], 15)
    check(
        "If Codex quits during review, its shell cannot receive the instructions",
        state["code"]["tabs"][0]["running"]
        and not state["code"]["tabs"][0]["program"]
        and "terminalPasteNow" not in state["probes"]
        and "pasteAction" not in state["probes"],
    )
    a.key(27)
    click("splitDown")
    check("Single pane", "secondTerminal" not in a.probes())
    click("splitRight")
    click("toggleSidebar")
    user32.SetWindowPos(a.workspace(), None, 26, 24, 1186, 720, 0x4 | 0x10)
    time.sleep(0.65)
    bounds = rect()
    a.cmd("quit")
    if shown("codeQuitNow", 4):
        click("codeQuitNow")
    assert a.ended()
    a.kill()
    a.start()
    a.page("code")
    assert shown("codeRestart")
    check("Restores split orientation", shown("divider2"))
    restored = rect()
    check(
        "Restores window position and size", all(abs(a - b) < 3 for a, b in zip(restored, bounds)), (bounds, restored)
    )
    check(
        "Session and layout restored without starting programs",
        len(a.state()["code"]["tabs"]) == 2
        and count() == 2
        and "codeRestart" in a.probes()
        and "nav-code" not in a.probes(),
    )
    a.kill()
    a.env["FAKE_CLI_NO_PLAN"] = "1"
    a.start()
    a.page("code")
    assert shown("codeRestart")
    click("codeRestart")
    denied = a.wait(lambda s: "personal Codex subscription" in a.notice(s), 20)
    check("a free account cannot dispatch code even when the CLI is installed",
          "personal Codex subscription" in a.notice(denied) and count() == 2, a.notice(denied))
    a.kill()
    del a.env["FAKE_CLI_NO_PLAN"]
    a.start()
    a.page("code")
    assert shown("codeRestart")
    click("codeRestart")
    # The PTY view appears before Windows has finished launching the selected tool.
    state = a.wait(lambda s: "codeTerminal" in s["probes"] and count() >= 3, 25)
    restarted = launches()
    check(
        "Explicit restart opens only the selected tool",
        len(restarted) == 3
        and "codeTerminal" in state["probes"]
        and restarted[-1]["cli"] == "codex"
        and Path(restarted[-1]["cwd"]) == folder,
        ([row["cli"] for row in restarted], state["code"]["tabs"], a.notice(state), sorted(state["probes"])),
    )
    # A hard exit intentionally leaves the PTY alive. Explicitly stop it
    # before the test removes this disposable checkout.
    a.cmd("quit")
    assert shown("codeQuitNow")
    click("codeQuitNow")
    assert a.ended(15)


def main():
    app, mock = map(os.path.abspath, sys.argv[1:3])
    with tempfile.TemporaryDirectory(prefix="commit-bird-layout-") as tmp:
        root = Path(tmp)
        folder = root / "Checkout UI"

        def git(*args):
            subprocess.run(
                [
                    "git",
                    "-c",
                    "user.name=Test",
                    "-c",
                    "user.email=test@example.invalid",
                    "-c",
                    "commit.gpgsign=false",
                    "-C",
                    str(folder),
                    *args,
                ],
                check=True,
            )

        folder.mkdir()
        git("init", "-q")
        (folder / "file.txt").write_text("old\n")
        git("add", "file.txt")
        git("commit", "-qm", "base")
        (folder / "file.txt").write_text("new\n")
        a = HiddenApp("layout", app, mock, str(root / "profile"), "Ctrl+Shift+F17")
        try:
            for name in ("claude", "codex"):
                exe = root / (name + ".exe")
                shutil.copyfile(Path(mock).with_name("commit-bird-fake-cli.exe"), exe)
                a.env["COMMIT_BIRD_" + name.upper()] = str(exe)
            scenario, log = root / "scenario.json", root / "starts.jsonl"
            scenario.write_text(
                json.dumps({"runs": [{"steps": [{"print": "Ready\n"}, {"ask": "Test input"}, {"echo_lines": True}]}]})
            )
            a.env.update(FAKE_CLI_LOG=str(log), FAKE_CLI_SCENARIO=str(scenario))
            exercise(a, folder, log)
        except Exception:
            print(Path(a.log).read_text(errors="replace")[-1400:])
            raise
        finally:
            a.close()


if __name__ == "__main__":
    run(main)
