"""Run the transcript replay on a private Windows desktop with disposable local providers."""
import os
from pathlib import Path
import sys
import tempfile

from hidden_app import HiddenApp, check, run
import live_transcript


def exercise(a):
    def wait(name, predicate):
        state = a.wait(predicate)
        if not predicate(state):
            raise AssertionError((name, state.get("page"), state.get("transcriptView"), sorted(state.get("probes", {}))))
        check(name, True)
        return state

    a.env["COMMIT_BIRD_TEST_AUDIO"] = "synthetic"
    a.start()
    baseline = a.ask("/__requests")
    live_transcript.exercise(a.cmd, wait)
    check("reader actions send no requests", a.ask("/__requests") == baseline)
    a.cmd("capture")
    wait("new meeting clears search and counter", lambda s: s["listening"] and not s["transcriptView"]["reader"]["open"]
         and not s["transcriptView"]["reader"]["new"])
    a.cmd("hear The first sentence.")
    wait("confirmed speech shown", lambda s: s["transcript"] == "The first sentence.")
    a.page("transcript")
    wait("active transcript is visible", lambda s: "findTranscript" in s["probes"])
    a.cmd("transcript-key find")
    wait("active meeting keeps Ctrl+F", lambda s: "transcriptQuery" in s["probes"])
    a.type("sentence")
    wait("find works during capture", lambda s: s["transcriptView"]["reader"]["result"] == "1 of 1")
    a.cmd("pause")
    wait("pause is intentional and recorded exactly once", lambda s: not s["busy"] and s["captureLabel"] == "Paused"
         and len(s["interruptions"]) == 1 and "Paused" in s["interruptions"][0][0])
    a.cmd("transcript-key escape")
    wait("Escape also works when paused", lambda s: not s["transcriptView"]["reader"]["open"])
    a.cmd("capture")
    wait("resume closes the pause", lambda s: s["listening"] and "Resumed" in s["interruptions"][0][1])
    a.cmd("end")
    a.cmd("end")
    wait("repeated End closes one meeting", lambda s: not s["session"] and not s["busy"])
    check("one transcript saved", len(list(Path(a.path("meetings")).glob("*.json"))) == 1)
    check("pause markers stay outside speech", "Paused" not in a.state()["transcript"])


def main():
    app, mock = map(os.path.abspath, sys.argv[1:3])
    with tempfile.TemporaryDirectory(prefix="commit-bird-live-") as tmp:
        a = HiddenApp("live", app, mock, os.path.join(tmp, "desktop"), "Ctrl+Alt+Shift+F19")
        try:
            exercise(a)
        except Exception:
            print(Path(a.log).read_text(errors="replace")[-1600:])
            raise
        finally:
            a.close()


if __name__ == "__main__":
    run(main)
