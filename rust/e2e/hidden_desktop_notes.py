"""Hold local mock summaries until the user has saved or drafted a change."""
import json
import os
import sys
import tempfile
import threading
from http.client import HTTPConnection
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from hidden_app import HiddenApp, check, run

MOCK_TITLE = "Weekly product sync: mobile checkout redesign"


def exercise(a):
    ready, release, sent, reject = (threading.Event() for _ in range(4))

    class DelayedNotes(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_POST(self):
            body = self.rfile.read(int(self.headers["Content-Length"]))
            mock = HTTPConnection("127.0.0.1", int(a.base.rsplit(":", 1)[1]), timeout=8)
            try:
                headers = {"Authorization": "Bearer mock", "Content-Type": "application/json"}
                if reject.is_set():
                    headers["x-mock-status"] = "400"
                mock.request("POST", self.path, body=body, headers=headers)
                response = mock.getresponse()
                reply = response.read()
                ready.set()
                if not release.wait(30):
                    return
                self.send_response(response.status)
                self.send_header("Content-Type", response.getheader("Content-Type"))
                self.send_header("Content-Length", str(len(reply)))
                self.end_headers()
                self.wfile.write(reply)
                sent.set()
            finally:
                mock.close()

    def click(name):
        if not a.click(name):
            raise AssertionError(name)

    def start(text):
        a.page("meeting")
        ready.clear()
        release.clear()
        sent.clear()
        files = set(folder.glob("*.json"))
        a.cmd("hold-meeting " + text)
        if not ready.wait(10):
            raise AssertionError("Missing mock notes request")
        path, = set(folder.glob("*.json")) - files
        state = a.wait(lambda s: s["page"] == "History" and "recapWriting" in s["probes"])
        if "meetingNotes" not in state["probes"] or "recapWriting" not in state["probes"]:
            raise AssertionError("The saved meeting did not open while its notes were pending")
        return path, state["probes"]["meetingDetail"]

    def read(path):
        return json.loads(path.read_text(encoding="utf-8"))

    def finish():
        release.set()
        if not sent.wait(8):
            raise AssertionError("Missing mock response")

    def rename(bounds):
        x, y, _, _ = bounds
        a.click_at(x + 38, y + 14)
        a.key(0x24)  # Home in the title field
        a.type("Launch review ")

    def save():
        click("saveMeeting")
        state = a.wait(lambda s: "saveMeeting" not in s["probes"])
        if "saveMeeting" in state["probes"]:
            raise AssertionError("Changes were not saved")

    folder = Path(a.path("meetings"))
    with ThreadingHTTPServer(("127.0.0.1", 0), DelayedNotes) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        a.env["COMMIT_BIRD_OPENAI_BASE_URL"] = f"http://127.0.0.1:{server.server_port}/v1"
        try:
            a.start()
            original, bounds = start("Alex will check the rollout on Tuesday.")
            rename(bounds)
            click("meetingNotes")
            a.type("My action item for Friday")
            save()
            mine = read(original)
            check("custom title and notes saved while the summary is pending",
                  "Launch review" in mine["title"] and mine["notes"] == "My action item for Friday")
            finish()

            # A second response provides a positive control for the same delivery path.
            renamed, bounds = start("Sam will confirm the launch schedule.")
            rename(bounds)
            save()
            custom_title = read(renamed)["title"]
            finish()
            a.wait(lambda s: s["meetings"][0]["hasNotes"])
            check("a rename survives and untouched notes still populate",
                  "Launch review" in custom_title and read(renamed)["title"] == custom_title and bool(read(renamed)["notes"]))
            check("the earlier meeting kept all saved fields", read(original) == mine)

            typing, bounds = start("Review the checkout plan.")
            timestamp = read(typing)["title"]
            rename(bounds)
            finish()
            state = a.wait(lambda s: s["meetings"][0]["hasNotes"] and "saveMeeting" in s["probes"])
            check("the generated title reaches history without replacing an unsaved rename",
                  state["meetings"][0]["title"] == MOCK_TITLE and "saveMeeting" in state["probes"])
            save()
            check("saving the pending rename keeps the recap and uses my title",
                  read(typing)["title"] == "Launch review " + timestamp and bool(read(typing)["notes"]))

            draft, _ = start("Lee will review the checklist.")
            click("meetingNotes")
            a.type("Draft typed before delivery")
            finish()
            a.wait(lambda s: s["meetings"][0]["hasNotes"])
            check("automatic notes arrived while the editor was open", bool(read(draft)["notes"]))
            save()
            check("the draft was preserved and can be saved", read(draft)["notes"] == "Draft typed before delivery")
            check("saving an unsaved notes edit preserves the new automatic title", read(draft)["title"] == MOCK_TITLE)
            check("late responses never changed the original meeting", read(original) == mine)

            reject.set()
            failed, _ = start("Check the launch plan again.")
            fallback = read(failed)["title"]
            finish()
            state = a.wait(lambda s: "retrySummary" in s["probes"])
            check("a failed summary keeps the transcript and offers retry",
                  "retrySummary" in state["probes"] and read(failed)["transcript"] == "Check the launch plan again." and not read(failed)["notes"])
            check("a provider failure keeps the original timestamp", fallback.startswith("Meeting · ") and read(failed)["title"] == fallback)
            reject.clear()
            click("retrySummary")
            state = a.wait(lambda s: "recapTask0" in s["probes"])
            check("retry fills the same meeting without changing a previous one",
                  "recapTask0" in state["probes"] and bool(read(failed)["notes"]) and read(original) == mine)
            check("retry updates the title and the open recap without creating a draft",
                  read(failed)["title"] == MOCK_TITLE and "MEETING_TITLE:" not in read(failed)["notes"]
                  and "saveMeeting" not in state["probes"])
        finally:
            release.set()
            server.shutdown()


def main():
    app, mock = map(os.path.abspath, sys.argv[1:3])
    with tempfile.TemporaryDirectory(prefix="saved-note-review-") as tmp:
        a = HiddenApp("saved-notes", app, mock, os.path.join(tmp, "test"), "Ctrl+Shift+Alt+F19")
        try:
            exercise(a)
        finally:
            a.close()


if __name__ == "__main__":
    run(main)
