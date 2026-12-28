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

    a.env["COMMIT_BIRD_TEST_AUDIO"] = "synthetic"
    a.start()
    a.cmd("hold-meeting Check staging before launch.")
    wait("review available on a saved meeting", shown("reviewMeeting"))
    path, = Path(a.path("meetings")).glob("*.json")

    def record():
        return json.loads(path.read_text("utf8"))["review"]

    original = record()["turns"][0]["id"]
    a.cmd("review-click reviewMeeting")
    wait("the packaged review command opens the panel", shown("reviewAdd"))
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
    click("reviewEdit0")
    click("reviewText")
    a.type(" correction")
    click("dialogCancel")
    check("cancel preserves revision", record()["turns"][0]["revision"] == 3)
    click("reviewEdit0")
    click("reviewText")
    a.type(" corrected")
    click("reviewSaveText")
    wait("correction persisted", lambda s: "corrected" in record()["turns"][0]["text"])
    check("plain transcript is updated", "corrected" in json.loads(path.read_text("utf8"))["transcript"])
    click("reviewPrivate")
    click("privateText")
    a.type("unique-canary")
    click("dialogCancel")
    click("reviewPrivate")
    click("savePrivate")
    wait("private draft persists only after confirmation", lambda s: record().get("private_notes") == "unique-canary")
    click("dialogCancel")
    click("dialogCancel")
    check("private note excluded from automation", "unique-canary" not in json.dumps(a.state()))
    a.kill()
    a.start()
    a.page("history")
    click("meeting0")
    click("reviewMeeting")
    wait("participant and passage survive restart", shown("personEdit0"))
    check("original passage identity preserved", record()["turns"][0]["id"] == original)
    check("private notes recover locally", record()["private_notes"] == "unique-canary")
    click("reviewUndo")
    wait("undo after restart restores the original words", lambda s: record()["turns"][0]["text"] == "Check staging before launch.")

    click("dialogCancel")
    a.page("meeting")
    a.cmd("capture")
    wait("recording starts on a synthetic input",lambda s:s["listening"] and "reviewMeeting" in s["probes"])
    a.cmd("hear First sentence.")
    wait("speech appears while listening",lambda s:s["transcript"]=="First sentence.")
    click("reviewMeeting")
    click("reviewPrivate")
    click("privateText")
    a.type("live-private-")
    a.cmd(r"hear First sentence.\n\nSecond sentence.")
    wait("more speech while typing",lambda s:"Second" in s["transcript"])
    a.type("canary")
    click("savePrivate")
    directory=Path(a.data)/"interrupted-captures"
    checkpoint,=directory.glob("*.json")

    def snapshot():
        return json.loads(checkpoint.read_text("utf8"))["review"]

    wait("new speech preserves the draft and caret",lambda s:snapshot()["private_notes"]=="live-private-canary")
    click("dialogCancel")
    click("reviewEdit0")
    click("reviewText")
    a.type(" amended")
    click("reviewSaveText")
    wait("live correction is confirmed",lambda s:"amended" in s["transcript"] and snapshot()["turns"][0]["revision"]==2)
    click("dialogCancel")
    a.cmd("pause")
    wait("pause retains the correction",lambda s:not s["busy"] and s["captureLabel"]=="Paused" and "amended" in s["transcript"])
    a.cmd("capture")
    wait("resume retains the correction",lambda s:s["listening"] and "amended" in s["transcript"])
    a.cmd("pause")
    wait("pause is checkpointed",lambda s:not s["busy"] and s["captureLabel"]=="Paused")
    click("reviewMeeting")
    click("reviewPrivate")
    click("privateText")
    a.type("-saved")
    held=directory.with_name("held-review")
    directory.rename(held)
    try:
        directory.write_text("blocked",encoding="utf8")
        click("savePrivate")
        wait("failed write leaves the draft open for retry",shown("retryPrivate"))
        check("last complete checkpoint survives failed save",
              json.loads((held/checkpoint.name).read_text("utf8"))["review"]["private_notes"]=="live-private-canary")
    finally:
        if directory.is_file():
            directory.unlink()
        held.rename(directory)
    click("savePrivate")
    wait("retry saves the pending note",lambda s:"-saved" in snapshot()["private_notes"])
    final=snapshot()
    baseline=a.ask("/__requests")
    restored=path.with_name(checkpoint.name)
    for n in range(2):
        a.kill()
        a.start()
        wait("recovery keeps words, edits, notes and events " + str(n+1),lambda s:
             restored.exists() and not checkpoint.exists() and not s["listening"] and
             json.loads(restored.read_text("utf8"))["review"]==final)
        check("no provider call or repeated recovery",a.ask("/__requests")==baseline and len(list(path.parent.glob("*.json")))==2)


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
