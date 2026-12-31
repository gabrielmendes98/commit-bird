"""Recorder opt-out, retries and saved links. No external accounts, devices or system clipboard."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import sys
import tempfile
import threading
import time

from hidden_app import HiddenApp, check, run
import meeting_archive
from recorder_checks import exercise_saved, has, panel, settled


class Assistant(BaseHTTPRequestHandler):
    """Hold the first response past cancellation, refuse the second, then answer normally."""
    def log_message(self, *_):
        pass

    def do_POST(self):
        if self.path != "/v1/chat/completions":
            self.send_error(400)
            return
        body = self.rfile.read(int(self.headers["Content-Length"]))
        self.server.requests.append(json.loads(body))
        n = len(self.server.requests)
        if n == 1:
            self.server.release.wait(15)
        if n == 2:
            self.send_error(403)
            return
        chunk = {"delta": {"content": f"response-{n}"}, "finish_reason": "stop"}
        message = json.dumps({"choices": [chunk]})
        try:
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.end_headers()
            self.wfile.write(f"data: {message}\n\ndata: [DONE]\n\n".encode())
        except OSError:
            # Cancelling the first request can close its connection.
            if n != 1:
                raise


def exercise(a, server):
    def wait(label, pred):
        state = a.wait(pred, 15)
        if not pred(state):
            raise AssertionError((label, len(server.requests), state.get("page")))
        check(label, True)
        return state

    def click(name, part="desk", text=""):
        wait(name, settled(name, part))
        a.cmd(("recorder-input " + name + " " + text).strip())

    def recorder(s):
        return panel(s, "state")

    records = meeting_archive.seed(a.data)
    a.env.update(COMMIT_BIRD_TEST_AUDIO="synthetic", COMMIT_BIRD_TEST_CALLS="1",
                 AGENT_MODEL="gpt-4.1-mini", STT_PROVIDER="groq", STT_PROVIDER_API_KEY="mock",
                 COMMIT_BIRD_OPENAI_BASE_URL=f"http://127.0.0.1:{server.server_port}/v1")
    activity = Path(a.auto, "call.txt")
    activity.write_text("browser", encoding="ascii")
    a.start()
    wait("isolated audio", lambda s: s.get("syntheticInputs") and not s["session"])
    click("recStart", "card")
    wait("explicit start", lambda s: s["listening"])
    click("recThoughts")
    click("recPrivate", text="SecretLocalMarker")
    a.cmd("hear Ann confirmed delivery.")
    wait("speech while editing", lambda s: "delivery" in s["transcript"] and not recorder(s)["dirty"])
    click("recTranscript")
    click("recLang")
    click("English")
    wait("provider received translation", lambda _: len(server.requests) == 1)
    click("recLang")
    click("recOff")
    wait("translation off", lambda s: not has(s, "recOff"))
    server.release.set()
    a.cmd("hear Ann confirmed delivery. Bob confirmed pickup.")
    wait("further speech arrives", lambda s: "pickup" in s["transcript"])
    time.sleep(1)
    check("ignored late reply after opting out", not recorder(a.state())["translated"])
    check("no new request after opt-out", len(server.requests) == 1)
    click("recLang")
    click("English")
    wait("assistant failure signaled", lambda s: recorder(s)["assistantFailed"])
    # Wait past the recorder's normal five-second send interval.
    time.sleep(5.6)
    check("no unattended retry after failure", len(server.requests) == 2 and a.state()["listening"])
    click("recLang")
    click("English")
    wait("explicit retry succeeds", lambda s: recorder(s)["fixtureTranslation"] == "response-3")
    click("recLang")
    click("recOff")
    click("recQuestion", text="/actions")
    click("recAsk")
    wait("slash shortcut answered", lambda s: recorder(s)["fixtureAnswer"] == "response-4")
    request = json.dumps(server.requests[-1])
    check("question expanded with confirmed speech", "List action items" in request and "pickup" in request)
    a.cmd("pause")
    wait("pause keeps speech", lambda s: not s["listening"] and s["session"] and "pickup" in s["transcript"])
    click("recCatch")
    wait("catch-up during pause", lambda s: recorder(s)["fixtureAnswer"] == "response-5" and not s["listening"])
    requests = json.dumps(server.requests)
    check("private notes and images excluded", "SecretLocalMarker" not in requests and "image_url" not in requests)
    click("recEnd")
    wait("session stopped", lambda s: not s["session"] and not s["busy"])

    def restart():
        a.cmd("quit")
        if not a.ended(15):
            raise AssertionError("app did not quit")
        a.kill()
        a.start()
        a.cmd("find-meeting")
        wait("history available on relaunch", lambda s: "historySearch" in s["probes"] and not s["session"])

    activity.write_text("", encoding="ascii")
    restart()
    # Select a known archived note independently of the newly saved meeting.
    title = "Planning session 12"
    ident = next(key for key, r in records.items() if r["title"] == title)
    a.cmd("history-filter " + title)
    wait("exactly one fixture", lambda s: meeting_archive.titles(s) == [title])
    a.cmd("open-first-meeting")
    wait("open saved note", lambda s: "meetingMore" in s["probes"])
    a.cmd("review-click meetingMore")
    wait("recorder option", lambda s: "openSavedRecorder" in s["probes"])
    a.cmd("review-click openSavedRecorder")
    wait("saved recorder", lambda s: has(s, "recThoughts"))
    exercise_saved(a.cmd, wait, a.data)
    link = a.state()["transcriptClipboard"]
    check("reference targets this meeting", link == "commitbird:meeting/" + ident)
    click("recShare")
    click("recCopySummary")
    wait("copy summary includes only saved notes", lambda s: s.get("transcriptClipboard") == records[ident]["notes"])
    a.cmd("find-meeting")
    wait("opens saved meetings", lambda s: "historySearch" in s["probes"])
    a.cmd("history-filter " + link)
    wait("the link finds exactly one correct note", lambda s: meeting_archive.titles(s) == [title])
    a.cmd("history-filter commitbird:meeting/55555555-1111-4111-8111-111111111111")
    wait("a link outside this profile finds no records", lambda s: not meeting_archive.titles(s))
    restart()
    a.cmd("history-filter " + link)
    wait("local reference survives relaunch", lambda s: meeting_archive.titles(s) == [title])
    a.cmd("open-first-meeting")
    wait("can reopen the matching note", lambda s: "meetingMore" in s["probes"])
    saved = json.loads(Path(a.data, "meetings", ident + ".json").read_text("utf8"))
    check("private edit survived", saved["review"]["private_notes"] == "fixture-private-817")


def main():
    app, mock = map(os.path.abspath, sys.argv[1:3])
    with tempfile.TemporaryDirectory() as d, ThreadingHTTPServer(("127.0.0.1", 0), Assistant) as server:
        server.requests = []
        server.release = threading.Event()
        a = HiddenApp("recorder-tools", app, mock, os.path.join(d, "test"), "Ctrl+Alt+F21")
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            exercise(a, server)
        finally:
            server.release.set()
            a.close()
            server.shutdown()


if __name__ == "__main__":
    run(main)
