"""Shared, provider-free archive checks for two launches of the same isolated profile."""
import json
from pathlib import Path


RENAMED = "Renewal planning"
FIRST = "Oldest planning session"


def seed(data):
    root = Path(data) / "meetings"
    root.mkdir(mode=0o700, exist_ok=True)
    records = {}
    for n in range(1, 13):
        ident = f"{n:08d}-1111-4111-8111-111111111111"
        started = 1764230400000 + n * 86_400_000
        record = dict(id=ident, title=FIRST if n == 1 else f"Planning session {n}",
                      startedAt=started, endedAt=started + 1_800_000,
                      transcript=f"Synthetic recording {n}", notes=f"Follow up on item {n}")
        with (root / (ident + ".json")).open("x", encoding="utf-8") as output:
            json.dump(record, output)
        records[ident] = record
    return records


def preserved(data, records):
    root = Path(data) / "meetings"
    expected = {key: dict(value, title=RENAMED) if value["title"] == FIRST else value
                for key, value in records.items()}
    actual = {p.stem: json.loads(p.read_text(encoding="utf-8")) for p in root.glob("*.json")
              if len(p.stem) == 36}
    return expected == actual


def no_recent(state):
    return not any(name.startswith("recentMeeting") for name in state["probes"])


def arrows(state, back, forward):
    return state.get("navigation") == {"back": back, "forward": forward}


def titles(state):
    return [record["title"] for record in state["meetings"]]


def left_archive(state):
    # The sidebar and the page name can change before the old detail frame is gone.
    probes = state["probes"]
    return (state["page"] == "Meeting" and {"findMeeting", "conversation"} <= probes.keys()
            and "meetingDetail" not in probes and "historySearch" not in probes and no_recent(state))


def reopened_empty_search(state):
    probes = state["probes"]
    return (state["page"] == "History" and {"historySearch", "historySearchFocused"} <= probes.keys()
            and "meetingDetail" not in probes and "conversation" not in probes and not titles(state))


def exercise(command, wait, data, records):
    wait("one sidebar opens without credentials or recent meetings", lambda s:
         not s["hasSttKey"] and not s["hasAgentKey"] and no_recent(s)
         and {"findMeeting", "nav-history", "historyBack", "historyForward"} <= s["probes"].keys())
    command("find-meeting")
    wait("Find a meeting focuses search with all twelve records and archive tools", lambda s:
         s["page"] == "History" and len(titles(s)) == 12 and titles(s)[0] == "Planning session 12"
         and no_recent(s) and {"historySearchFocused", "openSavedAnswers", "importTranscript", "meeting0"} <= s["probes"].keys())
    def archive(target, name, predicate):
        command("archive-input " + target)
        wait(name, lambda s: predicate(s["probes"]))

    archive("archiveGroup0", "collapse hides the cards", lambda p: "archiveGroup0" in p and "meeting0" not in p)
    archive("archiveOrder", "order menu offers both views", lambda p: {"archiveByDate", "archiveByProject"} <= p.keys())
    archive("archiveByDate", "date view returns the whole list", lambda p: "meeting0" in p and "archiveGroup0" not in p)
    archive("archiveMore0", "the keyboard-accessible menu offers all actions",
            lambda p: {"archiveRename", "archiveProject", "archiveNotes", "archiveOpen", "archiveDelete"} <= p.keys())
    archive("archiveDelete", "delete asks first", lambda p: "confirmAction" in p)
    archive("dialogCancel", "cancel keeps the list", lambda p: "dialogCancel" not in p and "meeting0" in p)
    archive("context", "right click keeps the list open", lambda p: "archiveNotes" in p and "meetingDetail" not in p)
    archive("archiveNotes", "edit opens the notes field", lambda p: "meetingNotes" in p)
    archive("back", "mouse back restores the date view", lambda p: "meeting0" in p and "archiveGroup0" not in p)
    archive("archiveOrder", "order menu reopens", lambda p: "archiveByProject" in p)
    archive("archiveByProject", "project view remembers the collapsed group", lambda p: "archiveGroup0" in p and "meeting0" not in p)
    archive("archiveGroup0", "expand restores cards", lambda p: "meeting0" in p)
    command("history-filter oldest")
    wait("the oldest meeting is searchable outside the former eight-item list",
         lambda s: titles(s) == [FIRST] and "meeting0" in s["probes"])
    archive("context", "a search result has the same actions", lambda p: "archiveRename" in p)
    archive("archiveRename", "rename focuses the existing title", lambda p: "archiveTitleFocused" in p)
    wait("opening the old meeting shows its date and duration",
         lambda s: {"meetingDetail", "meetingTime"} <= s["probes"].keys())
    command("history-back")
    wait("Back returns to the same search result",
         lambda s: "historySearch" in s["probes"] and "meetingDetail" not in s["probes"]
         and s.get("archiveView") == {"detail": False, "answers": False, "edited": False}
         and titles(s) == [FIRST] and no_recent(s) and arrows(s, True, True))
    command("archive-input forward")
    wait("Forward restores the meeting detail", lambda s: "meetingDetail" in s["probes"]
         and s.get("archiveView", {}).get("detail") and arrows(s, True, False))
    command("rename-open-meeting " + RENAMED)
    wait("renaming keeps the open date and duration outside the search results", lambda s:
         not titles(s) and {"meetingDetail", "meetingTime"} <= s["probes"].keys() and preserved(data, records))
    command("page meeting")
    wait("leaving the archive draws the meeting and keeps the sidebar clear", left_archive)
    command("find-meeting")
    wait("reopening the archive respects the existing filter", reopened_empty_search)
    command("history-filter")
    wait("clearing the filter restores all records", lambda s:
         len(titles(s)) == 12 and titles(s)[-1] == RENAMED and "meeting0" in s["probes"])
    command("open-first-meeting")
    wait("the newest meeting opens from the full archive",
         lambda s: "meetingDetail" in s["probes"] and no_recent(s))


def after_restart(command, wait, data, records):
    wait("a restart returns to the sidebar with empty navigation history",
         lambda s: "findMeeting" in s["probes"] and no_recent(s) and arrows(s, False, False))
    command("find-meeting")
    wait("all meeting IDs, notes, times and transcripts survive restart", lambda s:
         "historySearch" in s["probes"] and len(titles(s)) == len(records) and preserved(data, records))
    command("history-filter renewal")
    wait("the saved title is searchable after restart", lambda s:
         titles(s) == [RENAMED] and "meeting0" in s["probes"] and no_recent(s))
    command("open-first-meeting")
    wait("the renamed meeting reopens with timing", lambda s:
         {"meetingDetail", "meetingTime"} <= s["probes"].keys() and no_recent(s))
    command("find-meeting")
    wait("a new visit opens the archive from the detail",
         lambda s: "historySearch" in s["probes"] and titles(s) == [RENAMED] and arrows(s, True, False))
    command("history-filter session 12")
    newest = ["Planning session 12"]
    wait("the new visit uses a different search",
         lambda s: titles(s) == newest and "meeting0" in s["probes"] and arrows(s, True, False))
    command("history-back")
    wait("Back restores the detail and its original filter in one step", lambda s:
         "meetingDetail" in s["probes"] and titles(s) == [RENAMED] and arrows(s, True, True))
    command("history-back")
    wait("Back again restores the first search", lambda s:
         "historySearch" in s["probes"] and titles(s) == [RENAMED] and arrows(s, True, True))
    command("history-forward")
    wait("Forward returns to the selected meeting", lambda s:
         "meetingDetail" in s["probes"] and arrows(s, True, True))
    command("history-forward")
    wait("Forward restores the second search and stops at the end", lambda s:
         "historySearch" in s["probes"] and titles(s) == newest and arrows(s, True, False))

    # Simulate losing a record outside the app. Only move the synthetic file in
    # this fixture, and put it back even if a native assertion fails.
    ident = next(key for key, record in records.items() if record["title"] == FIRST)
    original = Path(data, "meetings", ident + ".json")
    held = original.with_suffix(".unavailable")
    if held.exists() or not preserved(data, records):
        raise AssertionError("archive fixture changed before the missing-record check")
    original.rename(held)
    try:
        command("history-back")
        wait("Back skips a missing record, explains why and restores the earlier filter", lambda s:
             "historySearch" in s["probes"] and "meetingDetail" not in s["probes"]
             and not titles(s) and arrows(s, True, True)
             and "no longer available" in (s.get("notice") or {}).get("text", ""))
    finally:
        held.rename(original)
    command("history-forward")
    wait("Forward bypasses the discarded record even after it returns", lambda s:
         titles(s) == newest and "historySearch" in s["probes"] and arrows(s, True, False))
    command("history-back")
    wait("Back reloads current data for the earlier search", lambda s:
         titles(s) == [RENAMED] and "historySearch" in s["probes"] and arrows(s, True, True))
    command("page transcript")
    wait("a new route discards Forward without starting a meeting", lambda s:
         s["page"] == "Transcript" and "transcript" in s["probes"] and arrows(s, True, False)
         and not s["session"] and not s["listening"] and preserved(data, records))


def review(command, wait, data, records):
    command("find-meeting")
    wait("archive returns for local review", lambda s: "meeting0" in s["probes"])
    command("open-first-meeting")
    wait("local review opens from legacy history", lambda s: "reviewMeeting" in s["probes"])
    for control, target in [("reviewMeeting", "reviewAdd"), ("reviewAdd", "reviewName")]:
        command("review-click " + control)
        wait(target + " in meeting review", lambda s: target in s["probes"])
    command("review-click dialogCancel")
    wait("cancel keeps the original roster", lambda s: "reviewName" not in s["probes"] and "reviewSpeaker0" in s["probes"])
    command("review-click reviewSpeaker0")
    wait("unknown speaker is editable", lambda s: "reviewVoice" in s["probes"])
    command("review-click dialogCancel")
    wait("cancel preserves the source", lambda s: "reviewVoice" not in s["probes"])
    for control, target in [("reviewEdit0", "reviewText"), ("reviewPrivate", "privateText")]:
        command("review-click " + control)
        wait(target + " opens in the packaged app", lambda s: target in s["probes"])
        command("review-click dialogCancel")
        wait(target + " closes without writing", lambda s: target not in s["probes"] and "reviewAdd" in s["probes"])
    command("review-click dialogCancel")
    wait("close returns without changing the meeting", lambda s: "reviewAdd" not in s["probes"]
              and "reviewMeeting" in s["probes"] and preserved(data, records))
