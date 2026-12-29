"""Exercise card menus with duplicate titles, mixed links and real local files."""
import json
import os
import sys
from pathlib import Path

from hidden_app import HiddenApp, check, run


def ident(n):
    return f"{n:08d}-1111-4111-8111-111111111111"


def seed(app):
    projects = [dict(id=ident(n), name=name, workspace="personal")
                for n, name in [(20, "Alpha"), (21, "Beta")]]
    app.write("projects.json", {"projects": projects})
    app.write("meeting-projects.json", {ident(1): ident(20), ident(5): ident(99)})
    for n in range(1, 6):
        at = 1764230400000 - n * 60000
        app.write(f"meetings/{ident(n)}.json", dict(id=ident(n), title="Weekly review",
                  startedAt=at, endedAt=at + 30000, transcript=f"Original transcript {n}", notes=f"Notes {n}"))
    Path(app.data, "tickets").mkdir(exist_ok=True)
    for number, (meeting, project) in enumerate([(1, 21), (2, 20), (3, 20), (3, 21)], 1):
        item = ident(30 + number)
        app.write(f"tickets/{item}.json", dict(id=item, number=number, workspace="personal",
                  title=f"Task {number}", status="todo", createdAt=number, updatedAt=number, revision=1,
                  meetingId=ident(meeting), projectId=ident(project)))


def exercise(app):
    def click(name):
        assert app.click(name), name

    def has(*names):
        return all(name in app.probes() for name in names)

    def record(n):
        return json.loads(app.read(f"meetings/{ident(n)}.json") or "{}")

    seed(app)
    app.start()
    app.page("history")
    app.wait(lambda s: "archiveGroup3" in s["probes"])
    check("direct, via ticket, multiple, unassigned and unavailable meetings appear in four groups",
          has("archiveGroup0", "archiveGroup1", "archiveGroup2", "archiveGroup3") and not has("archiveGroup4"),
          sorted(app.probes()))
    click("archiveGroup0")
    check("the primary project contains its own and its ticket-only meeting exactly once",
          not has("meeting0") and not has("meeting1") and has("meeting2", "meeting3", "meeting4"))
    click("archiveGroup0")
    app.right_click("meeting0")
    click("archiveRename")
    app.type("Changed")
    app.side_button()
    check("mouse navigation respects unsaved edits", has("saveMeeting", "meetingDetail"))
    click("saveMeeting")
    app.wait(lambda s: "saveMeeting" not in s["probes"])
    app.side_button()
    check("only the chosen meeting changed", "Changed" in record(1)["title"] and record(2)["title"] == "Weekly review")
    app.right_click("meeting0")
    click("archiveNotes")
    app.type("Memo")
    click("saveMeeting")
    app.wait(lambda s: "saveMeeting" not in s["probes"])
    app.side_button()
    check("note edits affect only the selected record", "Memo" in record(1)["notes"] and record(2)["notes"] == "Notes 2")
    click("archiveMore0")
    click("archiveProject")
    click("linkProject2")
    check("changing the primary project separates the first two meetings",
          json.loads(app.read("meeting-projects.json"))[ident(1)] == ident(21) and has("archiveGroup4"))
    app.cmd("quit")
    assert app.ended(15)
    app.kill()
    app.start()
    app.page("history")
    app.wait(lambda s: "archiveGroup4" in s["probes"])
    check("edited title, notes and groups survive restart",
          "Changed" in record(1)["title"] and "Memo" in record(1)["notes"] and has("archiveGroup4"))
    click("historyProject")
    click("historyProject1")
    app.wait(lambda s: "clearFilters" in s["probes"] and "meeting1" in s["probes"] and "meeting2" not in s["probes"])
    check("project filtering preserves ticket matches", has("meeting0", "meeting1") and not has("meeting2"))
    click("clearFilters")
    app.right_click("meeting0")
    click("archiveDelete")
    click("confirmAction")
    s = app.wait(lambda s: len(s["meetings"]) == 4)
    check("confirmed delete removes the intended record, retains its tickets and clears its project link",
          not record(1) and record(2)["title"] == "Weekly review" and s["allTicketCount"] == 4
          and ident(1) not in json.loads(app.read("meeting-projects.json")))
    app.page("board")
    app.right_click("card4")
    click("cardDelete")
    click("confirmAction")
    s = app.wait(lambda s: s["allTicketCount"] == 3)
    check("a confirmed card delete leaves the other tickets in place", s["allTicketCount"] == 3
          and not app.read(f"tickets/{ident(34)}.json") and bool(app.read(f"tickets/{ident(33)}.json")))
    app.cmd("quit")
    check("the desktop exits normally", app.ended(15))


def main():
    app, mock, work = map(os.path.abspath, sys.argv[1:4])
    desktop = HiddenApp("cards", app, mock, work, "Ctrl+Alt+Shift+F17")
    try:
        exercise(desktop)
    finally:
        desktop.close()


if __name__ == "__main__":
    run(main)
