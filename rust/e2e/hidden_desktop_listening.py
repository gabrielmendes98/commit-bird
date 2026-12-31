"""Inject audio faults and controlled speech responses without touching devices or accounts."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import sys
import tempfile
import threading
import time

from hidden_app import HiddenApp, check, run, user32


class Speech(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        if self.path.endswith("/audio/transcriptions"):
            if b'name="prompt"' in body:
                self.server.prompts += 1
            self.server.calls += 1
            n = self.server.calls
            if n == 2:
                time.sleep(12)  # Longer than the status warning, shorter than provider timeout.
            status = 503 if n == 3 else 200
            result = {"text": {1: "First.", 2: "Second.", 4: "Recovered."}.get(n, "Unexpected.")}
            if n == 5:
                status, result = 429, {"error": {"code": "insufficient_quota", "message": "do-not-display"}}
        else:
            self.server.recaps += 1
            status, result = 500, {"error": {"message": "Simulated offline recap"}}
        data = json.dumps(result).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)


def exercise(a, server):
    def verify(label, pred, timeout=8):
        s = a.wait(pred, timeout)
        if not pred(s):
            raise AssertionError((label, s.get("captureLabel"), s.get("captureDetail"), s.get("interruptions"), server.calls))
        check(label, True)
        return s

    def resize(width):
        user32.SetWindowPos(a.workspace(), None, 0, 0, width, 790, 0x2 | 0x4 | 0x10)
        time.sleep(.6)

    def click(name):
        if not a.click(name):
            raise AssertionError(name)

    a.start()
    a.cmd("capture")
    verify("start both inputs manually", lambda s: s.get("listening") and s["meetingAudio"] == "both")
    # Meter events are independent from the short WAVs sent through the speech worker.
    stop = threading.Event()

    def meters():
        while not stop.wait(.35):
            a.cmd("meter system active\nmeter mic quiet")

    threading.Thread(target=meters, daemon=True).start()
    try:
        a.cmd("meter mic lost")
        a.cmd("meter mic lost")
        verify("mic loss leaves system audio active", lambda s: "Mic lost" in s["captureDetail"] and "System audio active" in s["captureDetail"])
        started = time.monotonic()
        a.cmd("time phrase")
        verify("system audio continues during mic loss", lambda s: s["transcript"] == "First.")
        click("audioMonitor")
        time.sleep(max(0, 7.6 - (time.monotonic() - started)))
        click("audioRetry")
        s = verify("one mic marker recovers", lambda s: len(s["interruptions"]) == 1
                   and "Recovered" in s["interruptions"][0][1] and s["listening"])
        check("gap lasts about eight seconds", 7 <= int(s["interruptions"][0][1].split()[-1][:-1]) <= 10)
        click("audioMonitor")
        resize(1360)
        click("meetingLayout")
        click("layoutSplit")
        verify("wide split offers Find", lambda s: {"wideSplit", "findTranscript"} <= s["probes"].keys())
        click("findTranscript")
        a.type("First.")
        verify("find in split", lambda s: s["transcriptView"]["reader"]["result"] == "1 of 1")
        resize(940)
        click("splitTranscript")
        verify("compact split preserves search", lambda s: "transcriptQuery" in s["probes"]
               and s["transcriptView"]["reader"]["result"] == "1 of 1")
        resize(1360)
        a.cmd("time phrase")
        verify("delayed recognition keeps words visible", lambda s: s["captureLabel"] == "Transcript delayed" and "delayed" in s["captureDetail"] and s["transcript"] == "First.", 18)
        verify("delayed result arrives once", lambda s: s["transcript"] == "First. Second." and "delayed" not in s["captureDetail"])
        check("reader has one new confirmation", a.state()["transcriptView"]["reader"]["new"] == 1)
        click("returnLive")
        verify("return to live resets counter", lambda s: s["transcriptView"]["reader"]["new"] == 0 and "returnLive" not in s["probes"])
        click("closeFind")
        a.cmd("time phrase")
        verify("503 stops capture with speech preserved", lambda s: not s["listening"] and s["session"]
               and s["transcript"] == "First. Second." and s["captureLabel"] == "Stopped", 15)
        verify("cloud failure identifies the provider status and offers settings", lambda s:
               "(503)" in s["captureDetail"] and "speechErrorSettings" in s["probes"])
        check("live audio uploads never feed prior speech back as a prompt", server.prompts == 0)
        check("no automatic retry", server.calls == 3)
        a.page("transcript")
        click("speechErrorSettings")
        verify("provider repair opens transcription settings", lambda s: s["page"] == "Settings"
               and "speechProvider" in s["probes"] and not s["listening"])
        a.page("transcript")
        click("listeningAction")
        verify("explicit retry starts fresh capture", lambda s: s["listening"])
        a.cmd("time phrase")
        a.cmd("end")
        verify("End keeps pre-stop words once", lambda s: not s["session"] and s["transcript"] == "First. Second.\n\nRecovered.")
        check("no backlog replay", server.calls == 4)
        verify("failure and delay are distinct", lambda s: sum("delayed" in e[0] and "Recovered" in e[1] for e in s["interruptions"]) == 1
               and sum("Transcription stopped" in e[0] for e in s["interruptions"]) == 1)
        # End opens the archived recap. Return to the live reader to exercise
        # the failed-recap action while keeping the original recording closed.
        a.page("transcript")
        verify("recap attempted after saving", lambda s: server.recaps > 0 and "listeningAction" in s["probes"])
        time.sleep(.6)
        before = server.recaps
        click("listeningAction")
        verify("retrying recap leaves capture stopped", lambda s: server.recaps > before and not s["session"] and not s["listening"])
        verify("ready for another recording", lambda s: not s["busy"])
        a.cmd("capture")
        verify("next recording starts cleanly", lambda s: s["listening"] and not s["transcript"])
        a.cmd("time phrase")
        verify("an empty transcript identifies exhausted API quota", lambda s: not s["listening"]
               and "quota exhausted" in s["captureDetail"] and "do-not-display" not in s["captureDetail"] and "speechBilling" in s["probes"]
               and "speechErrorSettings" in s["probes"], 15)
        a.cmd("end")
        verify("closing the empty meeting retains recovery guidance", lambda s: not s["session"]
               and "speechErrorSettings" in s["probes"] and server.calls == 5)
    finally:
        stop.set()


def main():
    app, mock = map(os.path.abspath, sys.argv[1:3])
    with tempfile.TemporaryDirectory(prefix="commit-bird-fault-") as tmp, ThreadingHTTPServer(("127.0.0.1", 0), Speech) as server:
        server.calls = server.recaps = server.prompts = 0
        threading.Thread(target=server.serve_forever, daemon=True).start()
        a = HiddenApp("fault", app, mock, os.path.join(tmp, "desktop"), "Ctrl+Alt+Shift+F16")
        a.env.update(COMMIT_BIRD_TEST_AUDIO="synthetic", COMMIT_BIRD_OPENAI_BASE_URL=f"http://127.0.0.1:{server.server_port}/v1",
                     AUDIO_SOURCE="both")
        try:
            exercise(a, server)
        except Exception:
            print(Path(a.log).read_text(errors="replace")[-800:])
            raise
        finally:
            a.close()
            server.shutdown()


if __name__ == "__main__":
    run(main)
