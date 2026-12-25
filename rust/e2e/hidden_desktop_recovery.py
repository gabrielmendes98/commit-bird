"""Test restart after End and quit, interrupted drafting, and retry on a hidden desktop.

Only synthetic audio, a disposable data folder and the local mock are used.
Run with python e2e/hidden_desktop_recovery.py <app.exe> <mock.exe>.
"""
import json
import os
import sys
import tempfile
import threading
import uuid
from http.client import HTTPConnection
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from hidden_app import HiddenApp, check, run


def exercise(a):
    notes, drafts, reject = (threading.Event() for _ in range(3))
    notes.set()
    answered = threading.Event()
    calls = []

    class Gate(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_POST(self):
            body = self.rfile.read(int(self.headers["Content-Length"]))
            tickets = b"draft tickets for a software team" in body
            calls.append("tickets" if tickets else "notes")
            if not (drafts if tickets else notes).wait(30):
                return
            conn = HTTPConnection("127.0.0.1", int(a.base.rsplit(":", 1)[1]), timeout=8)
            try:
                headers = {"Authorization": "Bearer mock", "Content-Type": "application/json"}
                if tickets and reject.is_set():
                    headers["x-mock-status"] = "400"
                conn.request("POST", self.path, body, headers)
                reply = conn.getresponse()
                output = reply.read()
                self.send_response(reply.status)
                self.send_header("Content-Type", reply.getheader("Content-Type"))
                self.send_header("Content-Length", str(len(output)))
                self.end_headers()
                self.wfile.write(output)
            except ConnectionError:
                pass  # The app exited with a request in flight.
            finally:
                conn.close()
                answered.set()

    def step(command, pred):
        a.cmd(command)
        state = a.wait(pred, 12)
        if not pred(state):
            raise AssertionError((command[:30], a.notice(state), state.get("page")))
        return state

    def read(path):
        return json.loads(path.read_text(encoding="utf8"))

    def click(name):
        if not a.click(name):
            raise AssertionError(name)

    history = Path(a.path("meetings"))
    jobs = Path(a.path("meeting-recovery"))
    words = "Sam will review the release checklist for next week and share the results by Wednesday. " * 9
    a.env.update(COMMIT_BIRD_TEST_AUDIO="synthetic", COMMIT_BIRD_TEST_ACCESS="deny-only")
    with ThreadingHTTPServer(("127.0.0.1", 0), Gate) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        a.env["COMMIT_BIRD_OPENAI_BASE_URL"] = f"http://127.0.0.1:{server.server_port}/v1"
        try:
            if not a.start()["syntheticInputs"]:
                raise AssertionError("This test needs synthetic audio")
            a.page("meeting")
            state = step("add-workspace org acme alice", lambda s: s["activeWorkspace"] != "personal")
            org = state["activeWorkspace"]
            check("Meeting does not require a workspace switcher", "listenWorkspace" not in a.probes())
            step("add-project Checklist", lambda s: s["projects"])
            step("workspace personal", lambda s: s["activeWorkspace"] == "personal")
            a.page("meeting")
            click("autoTickets")
            click("autoTickets1")
            state = a.wait(lambda s: s["listeningWorkspace"] == org and s["autoTickets"])
            check("the destination changes without switching the board",
                  state["activeWorkspace"] == "personal" and state["listeningWorkspace"] == org
                  and state["autoTickets"] == "Checklist")
            state = step("hold-meeting A short team decision.", lambda s: s["meetings"][0]["hasNotes"])
            check("a short meeting goes to the team even with automatic tickets enabled",
                  list(state["meetingWorkspaces"].values()) == [org] and not state["allTicketCount"])
            a.page("meeting")
            step("workspace acme", lambda s: s["activeWorkspace"] == org)
            step("auto-tickets", lambda s: not s["autoTickets"])
            state = step("hold-meeting " + words, lambda s: len(s["meetings"]) == 2 and s["meetings"][0]["hasNotes"])
            check("No tickets keeps the meeting in the team",
                  list(state["meetingWorkspaces"].values()) == [org, org] and not state["allTicketCount"])
            a.page("meeting")
            step("auto-tickets Checklist", lambda s: s["autoTickets"] == "Checklist")
            step("capture", lambda s: s["listening"])
            step("pause", lambda s: not s["listening"] and not s["busy"])
            step("hear " + words, lambda s: len(s["transcript"]) > 400)
            state = step("workspace personal", lambda s: s["activeWorkspace"] == "personal")
            check("changing workspace while paused keeps the original destination",
                  state["session"] and state["listeningWorkspace"] == org)
            # A failed ownership write must not file the call in Personal.
            owners = Path(a.path("meeting-workspaces.json"))
            original = owners.with_suffix(".saved")
            owners.rename(original)
            owners.mkdir()
            before = len(calls)
            try:
                state = step("end", lambda s: "Could not save the meeting account" in a.notice(s))
                check("failed owner write keeps the team recording open and private",
                      state["session"] and len(state["transcript"]) > 400
                      and len(list(history.glob("*.json"))) == 2 and len(calls) == before)
            finally:
                owners.rmdir()
                original.rename(owners)
            notes.clear()
            previous_notes = calls.count("notes")
            a.post(0x10, 0, 0, .3)  # WM_CLOSE
            click("confirmQuit")
            check("End and quit finishes without waiting for the provider", a.ended(8))
            a.kill()
            marker, = jobs.glob("*.json")
            saved = history / marker.name
            work = read(marker)
            check("transcript and both pending steps survive exit",
                  len(read(saved)["transcript"]) > 400 and not read(saved)["notes"]
                  and work["notes"] == work["tickets"] == "pending" and work["project"])
            check("the progress file contains only processing metadata",
                  set(work) == {"provider", "project", "notes", "tickets"} and work["provider"] == "openai")
            check("quitting defers the request until restart", calls.count("notes") == previous_notes)
            a.start()
            a.wait(lambda _: calls.count("notes") > previous_notes)
            check("the new process requests the unfinished recap", calls.count("notes") == previous_notes + 1)
            a.kill()  # Interrupt the actual recap request, then try again.
            notes.set()
            a.start()
            state = a.wait(lambda s: s["workbenchWorking"], 14)
            recap = read(saved)["notes"]
            title = read(saved)["title"]
            check("recovered notes and title are saved together before ticket generation",
                  title == "Weekly product sync: mobile checkout redesign" and "MEETING_TITLE:" not in recap)
            check("restart writes the recap before drafting in the pinned workspace",
                  recap and state["workbenchWorking"] and read(marker)["notes"] == "done"
                  and state["meetingWorkspaces"][marker.stem] == org and not state["allTicketCount"])
            a.kill()  # Interrupt drafting after the recap is already saved.
            pending = marker.read_bytes()
            previous_notes = calls.count("notes")
            drafts.set()
            a.start()
            state = a.wait(lambda s: s["allTicketCount"] == 3 and not s["workbenchWorking"], 14)
            check("a second restart resumes drafts without regenerating notes",
                  calls.count("notes") == previous_notes and read(saved)["notes"] == recap and read(saved)["title"] == title
                  and not marker.exists() and state["allTicketCount"] == 3)
            check("all drafts stay on the team board while Personal is open",
                  state["activeWorkspace"] == "personal" and not state["tickets"]
                  and [t["workspace"] for t in state["ticketWorkspaces"]] == [org] * 3)
            a.kill()
            marker.write_bytes(pending)  # Simulate exit between the last draft write and cleanup.
            before = len(calls)
            a.start()
            state = a.wait(lambda s: s["deviceAccess"]["started"] and not marker.exists())
            check("existing tickets clear stale progress without a second request",
                  not marker.exists() and len(calls) == before and state["allTicketCount"] == 3)
            a.page("meeting")
            step("workspace acme", lambda s: s["activeWorkspace"] == org)
            reject.set()
            state = step("hold-meeting " + words, lambda s: "retryDrafts" in s["probes"])
            check("a failed draft request leaves the recap available", state["meetings"][0]["hasNotes"])
            a.kill()
            reject.clear()
            before = len(calls)
            a.start()
            a.page("history")
            click("meeting0")
            a.reveal("retryDrafts")
            check("failure persists and waits for explicit retry", len(calls) == before)
            click("retryDrafts")
            state = a.wait(lambda s: s["allTicketCount"] == 6 and not s["workbenchWorking"], 14)
            check("Retry tickets only repeats the failed stage",
                  calls[before:] == ["tickets"] and state["allTicketCount"] == 6 and not list(jobs.glob("*.json")))

            # An imported transcript uses the team workspace even without a project.
            a.page("meeting")
            step("auto-tickets", lambda s: not s["autoTickets"])
            a.page("history")
            source = Path(a.work) / "Import.txt"
            source.write_text("Sam will confirm the launch date.", encoding="utf8")
            old = set(history.glob("*.json"))
            before = len(calls)
            owners.rename(original)
            owners.mkdir()
            try:
                state = step("import-transcript " + str(source),
                             lambda s: "could not be imported" in a.notice(s).lower())
                check("a failed owner write leaves no searchable import or provider request",
                      set(history.glob("*.json")) == old and source.exists() and len(calls) == before)
            finally:
                owners.rmdir()
                original.rename(owners)
            state = step("import-transcript " + str(source),
                         lambda s: len(s["meetings"]) == 5 and s["meetings"][0]["hasNotes"])
            imported, = set(history.glob("*.json")) - old
            check("generating notes preserves the imported filename", read(imported)["title"] == "Import")
            check("an imported transcript without tickets uses the selected team",
                  state["meetingWorkspaces"][imported.stem] == org and state["allTicketCount"] == 6)
            a.kill()
            progress = dict(work, project=None, tickets="done")
            progress_path = jobs / imported.name
            progress_path.write_text(json.dumps(progress), encoding="utf8")
            edited = dict(read(imported), notes="My own notes")
            imported.write_text(json.dumps(edited), encoding="utf8")
            missing = jobs / (str(uuid.uuid4()) + ".json")
            missing.write_text(json.dumps(progress), encoding="utf8")
            legacy = dict(edited, id=str(uuid.uuid4()), notes="")
            legacy_path = history / (legacy["id"] + ".json")
            legacy_path.write_text(json.dumps(legacy), encoding="utf8")
            before = len(calls)
            a.start()
            a.page("history")
            check("saved edits take priority and a deleted meeting stays deleted",
                  read(imported) == edited and not (history / missing.name).exists()
                  and not missing.exists() and not progress_path.exists())
            check("old transcript-only meetings never trigger background requests",
                  len(calls) == before and read(legacy_path) == legacy)
            # Abrupt exit between transcript segments must never dispatch an unfinished call.
            a.page("meeting")
            step("capture", lambda s: s["listening"])
            step("pause", lambda s: not s["listening"] and not s["busy"])
            step("hear Interrupted meeting with Pat", lambda s: "with Pat" in s["transcript"])
            checkpoints = Path(a.data) / "interrupted-captures"
            a.wait(lambda s: any(checkpoints.glob("*.json")))
            snapshot, = checkpoints.glob("*.json")
            original = read(snapshot)
            a.kill()
            orphan = checkpoints / (str(uuid.uuid4()) + ".json")
            orphan.write_text(json.dumps(dict(original, owner=str(uuid.uuid4()))), encoding="utf8")
            a.start()
            a.page("history")
            recovered = history / snapshot.name
            check("abrupt exit keeps the latest words without sending them", recovered.exists()
                  and read(recovered)["transcript"] == original["transcript"] and len(calls) == before)
            check("unavailable account cannot expose an interrupted transcript in Personal",
                  orphan.is_file() and not (history / orphan.name).exists())
            check("a recovered call waits for explicit retry", not snapshot.exists()
                  and read(jobs / snapshot.name)["notes"] == "failed")
            count = len(list(history.glob("*.json")))
            a.kill()
            a.start()
            a.page("history")
            check("a second restart cannot duplicate or automatically send the call",
                  len(list(history.glob("*.json"))) == count and len(calls) == before)
            # Interrupt both stages at a known point. Late replies must not
            # publish notes or create tickets after access returns.
            denial = Path(a.auto, "deny-microphone")

            def revoke():
                denial.touch(exist_ok=False)
                return step("refresh-device-access", lambda s:
                            s["deviceAccess"]["locked"] and "retryAccess" in s["probes"]
                            and not s["workbenchWorking"])

            def restore(release):
                denial.unlink()
                click("retryAccess")
                ready = a.wait(lambda s: not s["deviceAccess"]["locked"] and "permissionSetup" not in s["probes"])
                check("access returns without a waiting provider job", not ready["deviceAccess"]["locked"]
                      and not ready["workbenchWorking"])
                release.set()
                check("the delayed mock reply was released", answered.wait(10))

            a.page("meeting")
            step("workspace acme", lambda s: s["activeWorkspace"] == org)
            step("auto-tickets Checklist", lambda s: s["autoTickets"] == "Checklist")
            old = set(history.glob("*.json"))
            before = len(calls)
            answered.clear()
            notes.clear()
            step("hold-meeting " + words, lambda s: len(calls) > before)
            interrupted, = set(history.glob("*.json")) - old
            progress = jobs / interrupted.name
            pinned = read(progress)["project"]
            revoke()
            check("denial keeps both interrupted stages for explicit retry",
                  read(progress)["notes"] == read(progress)["tickets"] == "failed" and pinned)
            restore(notes)
            a.kill()
            a.start()
            a.page("history")
            check("a late answer and a relaunch cannot send or publish anything else",
                  not read(interrupted)["notes"] and calls[before:] == ["notes"]
                  and read(progress)["project"] == pinned)
            step("notes-first-meeting", lambda s: bool(read(interrupted)["notes"]) and not s["busy"])
            check("retrying notes alone does not send the draft request",
                  calls[before:] == ["notes", "notes"] and read(progress)["tickets"] == "failed")
            click("meeting0")
            a.reveal("retryDrafts")
            drafts.clear()
            answered.clear()
            click("retryDrafts")
            a.wait(lambda s: s["workbenchWorking"] and len(calls) == before + 3)
            check("the draft request reached the mock", calls[before:] == ["notes", "notes", "tickets"])
            stopped = revoke()
            check("denial preserves the completed notes and original project",
                  stopped["allTicketCount"] == 6 and read(progress)["project"] == pinned
                  and read(progress)["notes"] == "done" and read(progress)["tickets"] == "failed")
            restore(drafts)
            a.kill()
            a.start()
            a.page("history")
            click("meeting0")
            a.reveal("retryDrafts")
            check("only the explicit retry can create tickets", len(calls) == before + 3
                  and a.state()["allTicketCount"] == 6)
            click("retryDrafts")
            state = a.wait(lambda s: s["allTicketCount"] == 9 and not s["workbenchWorking"], 14)
            check("retry completes the original job exactly once",
                  state["allTicketCount"] == 9 and not progress.exists()
                  and calls[before:] == ["notes", "notes", "tickets", "tickets"])
        finally:
            notes.set()
            drafts.set()
            server.shutdown()


def main():
    app, mock = map(os.path.abspath, sys.argv[1:3])
    with tempfile.TemporaryDirectory(prefix="commit-bird-recovery-") as tmp:
        a = HiddenApp("recovery", app, mock, os.path.join(tmp, "profile"), "Ctrl+Shift+F17")
        try:
            exercise(a)
        finally:
            a.close()


if __name__ == "__main__":
    run(main)
