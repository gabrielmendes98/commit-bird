"""Direct project terminals and optional board tracking on a private Windows desktop.

python e2e/hidden_desktop_direct.py <app.exe> <mock.exe>
Uses real terminal shells and the CLI stand-in beside mock.exe. No sign-in or network.
"""
import json
import os
import shutil
import subprocess
import sys
import tempfile
import uuid
from pathlib import Path

from hidden_app import HiddenApp, check, run


def exercise(a, folder, log):
    def click(name):
        if not a.click(name):
            raise AssertionError(name)

    def wait(pred, seconds=12):
        s = a.wait(pred, seconds)
        if not pred(s):
            code = s["code"]
            raise AssertionError((s["page"], a.notice(s), {
                "wait_line": pred.__code__.co_firstlineno,
                "tabs": len(code["tabs"]), "active": code["active"], "starts": len(starts()),
                "running": [tab["running"] for tab in code["tabs"]],
                "personal": s["activeWorkspace"] == "personal", "terminal": "codeTerminal" in s["probes"],
            }))
        return s

    def starts():
        if not log.is_file():
            return []
        return [row for row in map(json.loads, log.read_text(encoding="utf8").splitlines())
                if row["event"] == "start"]

    def add(path):
        a.page("projects")
        click("newProject")
        click("projectFolder")
        a.type(str(path))
        click("saveProjectName")
        return wait(lambda s: "dialog" not in s["probes"] and
                    any(p["name"] == path.name and p["repositories"][0]["readiness"] in ("Ready", "NotGit")
                        for p in s["projects"]))

    def started(count):
        return wait(lambda s: len(starts()) == count and "codeTerminal" in s["probes"]
                    and s["code"]["cursor"] and all(t["running"] for t in s["code"]["tabs"]), 20)

    a.start()
    state = add(folder)
    check("a ready project shows all actions with Add a repository folded",
          {"projectCode", "projectNewTicket", "projectBoard", "toggleAddRepository"} <= set(state["probes"])
          and "addSourceLocal" not in state["probes"])
    click("toggleAddRepository")
    click("addSourceGithub")
    check("the disclosure still offers the GitHub input", "repositoryAddress" in a.probes())
    click("toggleAddRepository")
    check("collapsing hides both inputs", "repositoryAddress" not in a.probes())
    click("projectBoard")
    s = wait(lambda s: s["page"] == "Board" and s["boardProject"] == folder.name)
    check("View board scopes even an empty board", not s["tickets"] and "projectNewTicket" in s["probes"])
    check("an empty project board can launch Code directly", "projectCode" in s["probes"])
    click("projectCode")
    s = wait(lambda s: s["page"] == "Code" and len(s["code"]["clis"]) == 2)
    check("the launcher offers both tools and a shell before any ticket",
          {"projectStart-codex", "projectStart-claude", "codeOpenShell"} <= set(s["probes"])
          and not starts() and not s["tickets"])
    click("projectStart-codex")
    s = started(1)
    first, = starts()
    check("Codex opens directly in the checkout without an initial task",
          first["cli"] == "codex" and first["stdin_terminal"] and Path(first["cwd"]) == folder
          and first["args"] == ["--sandbox", "workspace-write", "--ask-for-approval", "on-request"])
    click("codeAdd")
    check("direct terminals never offer ticket plan prompts", "menuOpenPlan-codex" not in a.probes())
    click("menuOpen-claude")
    s = started(2)
    second = starts()[1]
    check("Claude opens a second interactive tab with normal approvals",
          second["cli"] == "claude" and second["stdin_terminal"] and Path(second["cwd"]) == folder
          and second["args"] == ["--permission-mode", "default"])
    check("direct work leaves the board, meeting list and worktree store empty",
          not s["allTicketCount"] and not s["meetings"] and not s["code"]["sessions"]
          and not s["code"]["ticket"] and not s["code"]["setup"] and not (folder / "TICKET.md").exists())
    click("codeProjects")
    click("projectCode")
    s = wait(lambda s: s["page"] == "Code" and "codeTerminal" in s["probes"])
    check("reopening the project restores its active tab", s["code"]["active"] == 2 and len(starts()) == 2)

    plain = folder.parent / "Design files"
    plain.mkdir()
    add(plain)
    click("projectCode")
    click("projectStart-claude")
    s = started(3)
    check("a non-Git folder can launch Claude without initializing Git",
          Path(starts()[2]["cwd"]) == plain and not (plain / ".git").exists())
    click("codeProject" + folder.name)
    s = wait(lambda s: s["code"]["active"] == 2 and "codeTab2" in s["probes"])
    check("the sidebar restores only this project's terminals",
          Path(s["code"]["projectFolder"]) == folder and "codeTab3" not in s["probes"])
    click("codeAdd")
    click("menuNewTerminal")
    s = wait(lambda s: len(s["code"]["tabs"]) == 4 and not s["code"]["tabs"][-1]["starting"])
    check("a shell works alongside both CLIs", s["code"]["tabs"][-1]["kind"] == "Shell" and len(starts()) == 3)
    # Use the existing close path for the test terminals, including program confirmation.
    for count in range(4, 0, -1):
        a.cmd(f"code-close-tab {count} confirmed")
        wait(lambda s: len(s["code"]["tabs"]) == count - 1)
        layout = json.loads(a.read("terminal-layout.json"))
        remaining = {row[0] for row in layout["tabs"]}
        check(f"closing tab {count} updates the saved layout before shutdown",
              len(remaining) == count - 1 and set(layout["last"].values()) <= remaining
              and (layout["active"] is None or layout["active"] in remaining))
    check("closing direct terminals keeps the original checkout and no tracking artifacts",
          (folder / "local.txt").read_text() == "untouched" and (folder / ".git").is_dir()
          and not (folder / "TICKET.md").exists() and not a.state()["allTicketCount"])

    a.page("projects")
    click("projectNewTicket")
    click("createTicket")
    check("an empty title cannot create a ticket", "dialog" in a.probes() and not a.state()["tickets"])
    click("newTicketTitle")
    a.type("x" * 201)
    a.key(13)
    check("an overlong title stays in the form without submitting",
          "dialog" in a.probes() and not a.state()["tickets"] and not (a.state().get("notice") or {}).get("error"))
    a.key(0x1B)
    click("projectNewTicket")
    click("newTicketTitle")
    a.type("Improve project navigation")
    click("newTicketDetails")
    a.type("Keep the active tab")
    click("createTicket")
    s = wait(lambda s: "ticketBack" in s["probes"] and len(s["tickets"]) == 1)
    ticket, = s["tickets"]
    check("manual tickets start unapproved on the correct project's board",
          ticket["title"] == "Improve project navigation" and ticket["status"] == "TODO"
          and ticket["project"] == plain.name and not ticket["approved"] and s["boardProject"] == plain.name)
    click("ticketBack")
    click("projectNewTicket")
    click("newTicketTitle")
    a.type("Discard me")
    a.key(0x1B)
    check("cancelling a ticket keeps the board unchanged", len(a.state()["tickets"]) == 1)
    a.kill()
    a.start()
    a.page("projects")
    click("projectBoard")
    s = wait(lambda s: s["page"] == "Board" and s["boardProject"] == folder.name)
    check("a forced restart leaves closed tabs closed without starting a CLI",
          not s["code"]["tabs"] and not s["code"]["sessions"] and len(starts()) == 3)
    check("other projects' tickets stay off the filtered board", not any(s["columns"]) and len(s["tickets"]) == 1)
    check("the empty project keeps the launcher when another project has tickets", "projectCode" in s["probes"])
    click("projectNewTicket")
    click("newTicketTitle")
    a.type("Fix checkout")
    a.key(13)
    s = wait(lambda s: "ticketBack" in s["probes"] and len(s["tickets"]) == 2)
    check("a ticket created on the filtered board uses its only repository",
          any(t["project"] == folder.name and t["repositories"] == [{"name": folder.name, "purpose": "Change"}]
              for t in s["tickets"]) and not s["code"]["tabs"] and not s["code"]["sessions"])
    records = [json.loads(p.read_text(encoding="utf8")) for p in Path(a.path("tickets")).glob("*.json")]
    check("local tickets persist without a meeting or remote issue",
          any(t.get("description") == "Keep the active tab" for t in records)
          and all(not t.get("meetingId") and not t.get("remote") for t in records))

    # A second checkout gives the same project two distinct working directories.
    a.kill()
    extra = folder.parent / "Library"
    subprocess.run(["git", "init", "-q", str(extra)], check=True)
    data = json.loads(a.read("projects.json"))
    checkout = next(p for p in data["projects"] if p["name"] == folder.name)
    checkout["repositories"].append(dict(checkout["repositories"][0], id=str(uuid.uuid4()),
                                          name=extra.name, path=str(extra)))
    a.write("projects.json", data)
    a.start()
    a.page("projects")
    click("projectCode")
    check("a project with two local folders asks which to open",
          {"codeFolder0", "codeFolder1"} <= set(a.probes()) and len(starts()) == 3)
    click("codeFolder1")
    wait(lambda s: s["page"] == "Code" and len(s["code"]["clis"]) == 2)
    click("projectStart-codex")
    s = started(4)
    check("Codex starts in the chosen folder and leaves existing tickets alone",
          Path(starts()[-1]["cwd"]) == extra and len(s["tickets"]) == 2 and not s["code"]["ticket"])
    # Legacy profiles can have several accounts. Reopen the exact session from
    # a different board without using the old switcher or launching a new CLI.
    session = s["code"]["projectSession"]
    tab = s["code"]["active"]
    a.cmd("add-workspace org acme alice")
    s = wait(lambda s: s["activeWorkspace"] != "personal" and "codeTerminal" not in s["probes"]
             and "subSession-" + session in s["probes"])
    check("another board keeps the session link without showing terminal content",
          not s["code"]["projectFolder"] and not s["code"]["active"] and not s["tickets"])
    click("subSession-" + session)
    s = wait(lambda s: s["activeWorkspace"] == "personal" and "codeTerminal" in s["probes"])
    check("the session row reopens the original checkout and tab without relaunching",
          s["code"]["projectSession"] == session and s["code"]["active"] == tab
          and Path(s["code"]["projectFolder"]) == extra and len(starts()) == 4)
    a.cmd("code-close-tab 1 confirmed")
    wait(lambda s: not s["code"]["tabs"])


def main():
    app, mock = map(os.path.abspath, sys.argv[1:3])
    with tempfile.TemporaryDirectory(prefix="project-code-") as tmp:
        root = Path(tmp)
        folder = root / "Checkout UI"
        subprocess.run(["git", "init", "-q", str(folder)], check=True)
        (folder / "local.txt").write_text("untouched")
        a = HiddenApp("project-code", app, mock, str(root / "profile"), "Ctrl+Shift+F16")
        try:
            for name in ("claude", "codex"):
                exe = root / (name + ".exe")
                shutil.copyfile(Path(mock).with_name("commit-bird-fake-cli.exe"), exe)
                a.env["COMMIT_BIRD_" + name.upper()] = str(exe)
            scenario, log = root / "scenario.json", root / "starts.jsonl"
            scenario.write_text(json.dumps({"runs": [{"steps": [{"print": "Ready\n"}, {"echo_lines": True}]}]}))
            a.env.update(FAKE_CLI_LOG=str(log), FAKE_CLI_SCENARIO=str(scenario), COMMIT_BIRD_TEST_AUDIO="synthetic")
            exercise(a, folder, log)
        finally:
            a.close()


if __name__ == "__main__":
    run(main)
