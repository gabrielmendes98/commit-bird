"""Manual Windows endurance check. Synthetic inputs and a loopback provider only.

python -B e2e/meeting_soak.py target/debug 720
"""
import ctypes
from ctypes import wintypes as wt
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

from hidden_app import HiddenApp, check, run


def main():
    folder = Path(sys.argv[1]).resolve()
    duration = int(sys.argv[2])
    mock = str(folder / "commit-bird-mock.exe")
    with tempfile.TemporaryDirectory(prefix="commit-bird-soak-") as root:
        a = HiddenApp("soak", str(folder / "commit-bird.exe"), mock,
                      str(Path(root) / "profile"), "Ctrl+Shift+Alt+F14")
        a.env["COMMIT_BIRD_TEST_AUDIO"] = "synthetic"

        def step(command, pred, timeout=15):
            a.cmd(command)
            state = a.wait(pred, timeout)
            if not pred(state):
                raise AssertionError((command, state.get("status"), state.get("listening")))
            return state

        def sample():
            h = wt.HANDLE(a.process.hProcess)
            times = [wt.FILETIME() for _ in range(4)]
            if not ctypes.windll.kernel32.GetProcessTimes(h, *(ctypes.byref(t) for t in times)):
                raise ctypes.WinError()
            cpu = sum((t.dwHighDateTime << 32) | t.dwLowDateTime for t in times[2:]) / 1e7
            mem = (ctypes.c_size_t * 10)()
            if not ctypes.windll.psapi.GetProcessMemoryInfo(h, mem, ctypes.sizeof(mem)):
                raise ctypes.WinError()
            return time.monotonic(), cpu, mem[2] / 1048576

        def segment():
            length = len(a.state()["transcript"])
            return step("time segment", lambda s: len(s["transcript"]) > length)

        try:
            assert a.start()["syntheticInputs"]
            a.page("meeting")
            start = sample()
            step("capture", lambda s: s["listening"])
            first = segment()
            print("First transcript ms", round((time.monotonic() - start[0]) * 1000))
            paused = step("pause", lambda s: not s["busy"] and not s["listening"])
            a.cmd("time segment")
            time.sleep(2)
            after = a.state()["transcript"]
            lengths = (len(first["transcript"]), len(paused["transcript"]), len(after))
            print("Transcript lengths before flush, after flush and after paused speech", lengths)
            check("pause flushes the previous segment and discards new speech",
                  paused["transcript"].startswith(first["transcript"]) and paused["transcript"] == after, lengths)
            step("capture", lambda s: s["listening"])
            previous = segment()["transcript"]
            a.mock.kill()
            a.mock.wait()
            stopped = step("time segment", lambda s: not s["listening"] and not s["busy"])
            check("provider loss keeps the session and previous words",
                  stopped["session"] and stopped["transcript"] == previous)
            a.mock = subprocess.Popen([mock], env=dict(os.environ, HOST="127.0.0.1",
                PORT=a.base.rsplit(":", 1)[1], MOCK_DELAY_MS="5"),
                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            time.sleep(1)
            step("capture", lambda s: s["listening"])
            check("resume appends to the same transcript", segment()["transcript"].startswith(previous))
            samples = []
            while time.monotonic() - start[0] < duration:
                segment()
                samples.append(sample())
                if len(samples) % 20 == 0:
                    print("Completed segments", len(samples))
                time.sleep(3)
            end = sample()
            print("Seconds %.1f, CPU %.2f%% of one core, working set %.1f to %.1f MiB, %d samples" %
                  (end[0]-start[0], 100*(end[1]-start[1])/(end[0]-start[0]),
                   min(s[2] for s in samples), max(s[2] for s in samples), len(samples)))
            step("end", lambda s: not s["session"] and not s["busy"])
            history = Path(a.path("meetings"))
            a.wait(lambda s: any(json.loads(p.read_text(encoding="utf8"))["notes"] for p in history.glob("*.json")))
            saved, = history.glob("*.json")
            entry = json.loads(saved.read_text(encoding="utf8"))
            check("one final recap and no duplicate checkpoints", entry["notes"]
                  and entry["transcript"].startswith(previous)
                  and not list(Path(a.path("interrupted-captures")).glob("*.json")))
        finally:
            a.close()


if __name__ == "__main__":
    run(main)
