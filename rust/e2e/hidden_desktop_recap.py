"""Exercise the native recap with synthetic notes, local tickets and a mock provider."""
import json
import os
import sys
import tempfile
from pathlib import Path

from hidden_app import HiddenApp, check, run


def exercise(a):
    def click(name):
        if not a.click(name):
            raise AssertionError(name)

    def showing(name):
        return name in a.wait(lambda s: name in s["probes"])["probes"]

    def read():
        return json.loads(path.read_text(encoding="utf-8"))

    a.start()
    a.page("meeting")
    a.cmd("hold-meeting We are testing the mobile checkout.")
    ready = a.wait(lambda s: s["page"] == "History" and "recapTask0" in s["probes"], 16)
    check("ending a session opens Briefing with generated tasks",
          {"recapBoard", "recapFollowUp", "recapBriefing", "recapTask0", "draftEmail"} <= set(ready["probes"]),
          (ready["page"], sorted(ready["probes"])))
    path, = Path(a.path("meetings")).glob("*.json")
    initial = read()
    old_id = "12345678-0000-4000-8000-000000000001"
    a.write("meetings/" + old_id + ".json", {
        "id": old_id, "title": "Earlier review", "startedAt": 1700000000000, "endedAt": 1700000600000,
        "notes": "## Summary\nLaunch in May.\n## Decisions\n- Launch in May. [02:10]",
        "transcript": "[02:10] We approved the May launch.",
    })
    click("recapTranscript")
    check("the transcript opens independently", "recapTask0" not in a.probes() and "recapTranscript" in a.probes())
    click("recapTranscript")
    a.reveal("recapTask0")
    click("recapTask0")
    check("completion is an unsaved notes edit", showing("saveMeeting") and read() == initial)
    click("saveMeeting")
    a.wait(lambda s: "saveMeeting" not in s["probes"])
    check("saving changes only the selected Markdown line",
          read() == dict(initial, notes=initial["notes"].replace("- **Marcus", "- [x] **Marcus", 1)))
    a.reveal("recapBoard")
    click("recapBoard")
    click("editAction1")
    click("actionDue")
    a.type("Tuesday")
    click("applyAction")
    click("saveMeeting")
    a.wait(lambda s: "saveMeeting" not in s["probes"])
    edited = read()
    check("the owner and edited date stay in the saved notes", "**Sofia**" in edited["notes"] and "Due: Tuesday" in edited["notes"], edited["notes"])
    a.reveal("linkAction1")
    click("linkAction1")
    check("the supporting passage opens in context", showing("sourceSelect"))
    click("sourceSelect")
    click("sourceSave")
    linked = read()["review"]
    source = linked["proposals"][0]["references"][0]
    check("explicit review links the original passage revision",
          source == {"turn": linked["turns"][0]["id"], "revision": linked["turns"][0]["revision"]})
    click("recapTask2")
    click("recapTask3")
    a.reveal("draftActions")
    click("draftActions")
    check("ticket drafts require local review", showing("confirmTickets") and not list(Path(a.path("tickets")).glob("*.json")))
    click("confirmTickets")
    a.wait(lambda s: "viewOnBoard" in s["probes"])
    tickets = [json.loads(f.read_text(encoding="utf-8")) for f in Path(a.path("tickets")).glob("*.json")]
    tickets = [t for t in tickets if "id" in t]  # The folder also contains the number counter.
    check("only the selected task reaches the local Board",
          len(tickets) == 1 and tickets[0].get("meetingId") == edited["id"] and tickets[0].get("suggestedOwner") == "Sofia"
          and "Tuesday" in tickets[0]["description"], tickets)
    accepted = read()
    check("the reviewed proposal and saved ticket share one identity",
          accepted["review"]["proposals"][0]["ticket"] == tickets[0]["id"] and
          accepted == dict(edited, review=accepted["review"]))
    edited = accepted
    a.reveal("recapFollowUp")
    click("recapFollowUp")
    check("Follow-up has an editable subject and message", {"recapSubject", "recapEmail", "shortenEmail", "copyEmail"} <= set(a.probes()))
    s = a.state()
    left = s["probes"]["recapEmail"][0]
    check("long action labels fit beside the draft",
          all(x + width <= left for name, (x, _, width, _) in s["probes"].items() if name.startswith("recapTask")))
    a.reveal("shortenEmail")
    click("shortenEmail")
    check("the shortened draft keeps the chosen action", a.state()["recap"]["short"] and a.state()["recap"]["selected"] == 1)
    a.reveal("recapEmail")
    click("recapEmail")
    a.type("My personal note")
    a.reveal("recapBriefing")
    click("recapBriefing")
    click("recapFollowUp")
    check("switching views preserves an edited email", a.state()["recap"]["edited"])
    a.page("meeting")
    a.page("history")
    click("meeting1")
    click("linkDecision0")
    check("a suggested time does not link an imported decision", showing("sourceSelect") and
          "review" not in json.loads(path.with_name(old_id + ".json").read_text(encoding="utf8")))
    click("sourceSelect")
    click("sourceSave")
    decision = json.loads(path.with_name(old_id + ".json").read_text(encoding="utf8"))["review"]
    check("untimed decision keeps its explicit link without a fabricated offset",
          decision["turns"][0]["time"] is None and decision["proposals"][0]["references"][0]["turn"] == decision["turns"][0]["id"])
    click("source0")
    check("a real timecode reveals the corresponding source", showing("recapExcerpt"))
    click("recapFollowUp")
    check("another meeting never inherits the draft", not a.state()["recap"]["edited"])
    click("meetingBack")
    click("meeting0")
    click("recapFollowUp")
    check("returning to this meeting restores its edited draft", a.state()["recap"]["edited"])
    a.reveal("shortenEmail")
    click("shortenEmail")
    check("rebuilding an edited draft requires confirmation", showing("replaceEmail"))
    click("replaceEmail")
    check("the draft and ticket operations left the notes intact", not a.state()["recap"]["edited"] and read() == edited)
    a.kill()
    a.start()
    a.page("history")
    click("meeting0")
    check("reopening starts in Briefing with saved tasks", showing("draftEmail") and a.state()["recap"]["selected"] == 3 and read() == edited)

    click("reviewMeeting")
    click("reviewEdit0")
    click("reviewText")
    a.type(" change")
    click("reviewSaveText")
    click("dialogCancel")
    a.reveal("linkAction1")
    click("linkAction1")
    check("editing a linked turn leaves the ticket and old reference intact",
          showing("sourceSelect") and read()["review"]["proposals"][0]["references"] == [source] and
          len([f for f in Path(a.path("tickets")).glob("*.json") if "id" in json.loads(f.read_text(encoding="utf8"))]) == 1)
    click("sourceSelect")
    click("sourceSave")
    reviewed = read()["review"]["proposals"][0]
    check("reviewing the changed passage keeps the accepted ticket",
          reviewed["ticket"] == tickets[0]["id"] and reviewed["references"][0]["revision"] == source["revision"] + 1)


def main():
    app, mock = map(os.path.abspath, sys.argv[1:3])
    with tempfile.TemporaryDirectory(prefix="commit-bird-recap-") as tmp:
        a = HiddenApp("recap", app, mock, os.path.join(tmp, "test"), "Ctrl+Shift+Alt+F18")
        try:
            exercise(a)
        finally:
            a.close()


if __name__ == "__main__":
    run(main)
