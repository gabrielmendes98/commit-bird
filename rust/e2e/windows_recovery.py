"""Open an edited meeting across two Windows builds, then restore the older profile.

Run with a previous app, a candidate app and commit-bird-mock.exe, in that order.
Only the hidden desktop's temporary profile is touched. No audio or installers.
"""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import tempfile

from hidden_app import HiddenApp, check, run


def exercise(a, candidate):
    data = Path(a.data)
    snapshot = data.with_name("snapshot")
    previous = a.app
    transcript = "Alex will check the rollout on Tuesday."
    edit = "Confirm the release with Alex."

    def click(probe):
        if not a.click(probe):
            raise AssertionError(probe)

    def quit_app():
        a.cmd("quit")
        if not a.ended(15):
            raise AssertionError("Application failed to quit")
        a.kill()

    def reopen(label):
        a.start()
        a.page("history")
        click("meeting0")
        state = a.wait(lambda s: "meetingNotes" in s["probes"] and "recapTranscript" in s["probes"])
        check(label + " opens notes and transcript",
              {"meetingNotes", "recapTranscript"} <= set(state["probes"]))
        quit_app()
        check(label + " preserves the entire meeting", meeting.read_bytes() == original)

    a.start()
    a.page("meeting")
    a.cmd("hold-meeting " + transcript)
    state = a.wait(lambda s: s["page"] == "History" and "meetingNotes" in s["probes"]
                   and s["meetings"] and s["meetings"][0]["hasNotes"]
                   and "recapWriting" not in s["probes"], 20)
    x, y, _, _ = state["probes"]["meetingDetail"]
    a.click_at(x + 38, y + 14)
    a.key(0x24)  # Home
    a.type("Rollout review ")
    click("meetingNotes")
    a.type(edit)
    click("saveMeeting")
    a.wait(lambda s: "saveMeeting" not in s["probes"])
    quit_app()
    meeting, = (data / "meetings").glob("*.json")
    original = meeting.read_bytes()
    saved = json.loads(original)
    check("previous build saved the title, transcript and edited notes",
          "Rollout review" in saved["title"] and transcript in saved["transcript"] and edit in saved["notes"])
    print("Meeting SHA-256", hashlib.sha256(original).hexdigest())
    shutil.copytree(data, snapshot)

    a.app = candidate
    reopen("Candidate")
    check("candidate recognized the current profile format",
          (data / "profile-format").read_text(encoding="ascii") == "1")
    # Preserve the candidate profile separately. Restore only the matching backup.
    data.rename(data.with_name("after-upgrade"))
    snapshot.rename(data)
    a.app = previous
    reopen("Restored build")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("previous", "candidate", "mock"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    if args.previous.samefile(args.candidate):
        parser.error("use two separate builds")
    with tempfile.TemporaryDirectory(prefix="meeting-recovery-") as root:
        app = HiddenApp("recovery", str(args.previous.resolve()), str(args.mock.resolve()),
                        str(Path(root) / "app"), "Ctrl+Alt+Shift+F19")
        try:
            # Pre-rename builds only understand COPILOT_*. Keep both binaries on
            # the same disposable profile and loopback provider, including rollback.
            for key in ("AUTOMATION", "DATA_DIR", "OPENAI_BASE_URL", "GROQ_BASE_URL"):
                app.env["COPILOT_" + key] = app.env["COMMIT_BIRD_" + key]
            exercise(app, str(args.candidate.resolve()))
        finally:
            app.close()


if __name__ == "__main__":
    run(main)
