"""Local, disposable profile only. Hardware and cloud accounts are never used."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import sys
import tempfile
import threading
import time

from hidden_app import HiddenApp, check, run


class Speech(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        self.server.requests.append(("GET", self.path, int(self.headers.get("Content-Length", "0"))))
        if self.server.delay:
            self.server.resume.wait(8)
            # The client has already cancelled and closed this socket.
            return
        self.send_response(200)
        self.end_headers()
        self.wfile.write(b'{"id":"gpt-4o-mini-transcribe"}')

    def do_POST(self):
        body = self.rfile.read(int(self.headers["Content-Length"]))
        self.server.requests.append(("POST", self.path, b"\x00" * 32000 in body))
        self.send_response(200)
        self.end_headers()
        self.wfile.write(b'{"text":"private-test-response"}')


def exercise(a, server):
    a.env.update(COMMIT_BIRD_TEST_AUDIO="synthetic", COMMIT_BIRD_TEST_CALLS="1",
                 COMMIT_BIRD_OPENAI_BASE_URL=f"http://127.0.0.1:{server.server_port}/v1")

    def click(name, reveal=False):
        if reveal:
            a.reveal(name)
        assert a.click(name), name

    def expect(label, test, timeout=10):
        state = a.wait(test, timeout)
        ok = bool(state and test(state))
        check(label, ok, (state.get("page"), state.get("deviceChecks"), list(state.get("probes", {}))) if state else "")
        assert ok, label

    def device(field, value):
        return lambda s: s.get("deviceChecks", {}).get(field) == value and s["page"] == "Settings"

    a.start()
    a.page("settings")
    click("settings:transcription")
    click("checkSpeech", True)
    expect("metadata request succeeds", device("connection", True))
    check("no audio or prompt on a key check", server.requests == [("GET", "/v1/models/gpt-4o-mini-transcribe", 0)])
    click("sampleSpeech")
    click("cancelSpeechCheck")
    check("cancel before confirmation makes no request", len(server.requests) == 1)
    click("sampleSpeech")
    click("sendSilence")
    expect("confirmed generated audio succeeds", device("connection", True))
    check("one synthetic upload, no returned speech in the UI",
          server.requests[1:] == [("POST", "/v1/audio/transcriptions", True)]
          and "private-test-response" not in json.dumps(a.state()))
    server.delay = True
    click("checkSpeech")
    expect("in-flight probe shows cancel", lambda s: "cancelSpeechCheck" in s["probes"])
    click("cancelSpeechCheck")
    server.resume.set()
    time.sleep(.5)
    check("a cancelled result stays cleared", device("connection", None)(a.state()))
    click("autoAnswer", True)
    click("checkSpeech", True)
    check("unsaved changes cannot use old credentials", len(server.requests) == 3)
    click("resetSettings")

    click("settings:diagnostics")
    click("runLocalCheck")
    expect("inventory check finishes without listening", lambda s: device("localComplete", True)(s) and not s["listening"])
    click("mouseCheck", True)
    a.side_button(True)
    expect("wrong order does not change history", device("mouse", "Back"))
    a.side_button()
    expect("Back stays in the test", device("mouse", "Forward"))
    a.side_button(True)
    expect("Forward stays in the test", device("mouse", "Right"))
    a.right_click("mouseCheck")
    expect("secondary click is recognized", device("mouse", "Dismiss"))
    a.key(0x1B)
    expect("Escape finishes the check without closing Settings", device("mouse", "Done"))
    click("headsetCheck", True)
    expect("local headset test has a stop action", device("headsetRunning", True))
    click("settings:meeting")
    expect("changing sections stops a local test", device("headsetRunning", False))
    click("settings:diagnostics")
    click("diagnosticPreview", True)
    files = Path(a.data, "support")
    check("a preview alone writes nothing", not files.exists())
    click("diagnosticExport", True)
    expect("export completes", lambda s: "diagnosticClose" in s["probes"])
    saved = json.loads(next(files.glob("diagnostics-*.json")).read_text("utf8"))
    result = saved.pop("checks")
    check("export has only allowlisted results",
          set(saved) == {"build", "platform", "operation", "errorCategory", "correlationId"}
          and set(result) == {"assistant", "transcription", "microphone", "output", "mouse", "headset"}
          and set(result.values()) <= {"Incomplete", "Passed", "Configured", "Available", "Unavailable"}
          and result["mouse"] == "Passed" and result["headset"] == "Incomplete", result)
    check("diagnostics never transcribes or saves a meeting",
          len(server.requests) == 3 and not a.state()["session"] and not os.listdir(a.path("meetings")))

    activity = Path(a.auto, "call.txt")
    click("settings:meeting")
    click("detectionSnooze")
    activity.write_text("browser", encoding="ascii")
    expect("snooze is visible", lambda s: s.get("detectionSnoozed"))
    time.sleep(3)
    click("detectionSnooze")
    expect("resume needs two fresh observations", lambda s: s.get("detectionStatus") == "Confirming call")
    expect("joined browser is confirmed", lambda s: s.get("detectionStatus") == "Call confirmed")
    click("detectionExclude", True)
    click("excludeChrome")
    click("saveSettings")
    expect("excluding Chrome withdraws the offer", lambda s: s.get("detectionStatus") == "No eligible call detected")
    check("the exclusion is saved", json.loads(a.read("workbench-settings.json")).get("meetingExclusions") == 1 << 7)
    a.cmd("quit")
    assert a.ended(15)
    a.kill()
    a.start()
    time.sleep(4)
    check("exclusion survives restart", "callStart" not in a.probes())
    activity.write_text("teams", encoding="ascii")
    expect("an eligible client still prompts", lambda s: "callStart" in s["probes"] and not s["session"], 14)


def main():
    app, mock = map(os.path.abspath, sys.argv[1:3])
    with tempfile.TemporaryDirectory(prefix="commit-bird-checks-") as tmp, ThreadingHTTPServer(("127.0.0.1", 0), Speech) as server:
        server.requests, server.delay, server.resume = [], False, threading.Event()
        threading.Thread(target=server.serve_forever, daemon=True).start()
        a = HiddenApp("diagnostics", app, mock, os.path.join(tmp, "desktop"), "Ctrl+Alt+F18")
        try:
            exercise(a, server)
        finally:
            server.resume.set()
            server.shutdown()
            a.close()


if __name__ == "__main__":
    run(main)
