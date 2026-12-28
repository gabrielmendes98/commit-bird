"""Private desktop regression. Synthetic local data, no user accounts or real audio."""
from pathlib import Path
import json
import os
import sys
import tempfile
from hidden_app import HiddenApp, check, run


def exercise(a):
    def click(key):
        if not a.click(key):
            raise AssertionError(key)

    def wait(name, predicate):
        state = a.wait(predicate, 12)
        check(name, bool(predicate(state)))
        if not predicate(state):
            raise AssertionError(name)
        return state

    def shown(name):
        return lambda s: name in s["probes"]

    a.start()
    a.cmd("hold-meeting Check staging before launch.")
    wait("review available on a saved meeting", shown("reviewMeeting"))
    path, = Path(a.path("meetings")).glob("*.json")

    def record():
        return json.loads(path.read_text("utf8"))["review"]

    original = record()["turns"][0]["id"]
    click("reviewMeeting")
    for i in range(2):
        click("reviewAdd")
        click("reviewName")
        a.type("Casey")
        if i:
            click("reviewRole")
            click("selectOption1")
        click("reviewSavePerson")
        wait("independent guest " + str(i), shown("personEdit" + str(i)))
    people = record()["people"]
    check("matching names stay separate and a listener adds no speech",
          len(people) == 2 and people[0]["id"] != people[1]["id"] and people[1]["listener"] and
          len(record()["turns"]) == 1)
    click("reviewSpeaker0")
    click("reviewWho")
    click("selectOption1")
    click("confirmSpeaker")
    wait("assignment persisted", lambda s: record()["turns"][0]["person"] == people[0]["id"])
    click("reviewUndo")
    wait("undo is a new revision", lambda s: record()["turns"][0]["revision"] == 3)
    check("speaker cleared", record()["turns"][0]["person"] is None)
    click("personRemove1")
    check("confirmation before removal", len(record()["people"]) == 2)
    click("confirmRemovePerson")
    wait("listener removed", lambda s: len(record()["people"]) == 1)
    click("dialogCancel")
    a.kill()
    a.start()
    a.page("history")
    click("meeting0")
    click("reviewMeeting")
    wait("participant and passage survive restart", shown("personEdit0"))
    check("original passage identity preserved", record()["turns"][0]["id"] == original)


def main():
    app, mock = map(os.path.abspath, sys.argv[1:3])
    with tempfile.TemporaryDirectory(prefix="commit-bird-review-") as tmp:
        a = HiddenApp("review", app, mock, os.path.join(tmp, "test"), "Ctrl+Shift+Alt+F18")
        try:
            exercise(a)
        finally:
            a.close()


if __name__ == "__main__":
    run(main)
