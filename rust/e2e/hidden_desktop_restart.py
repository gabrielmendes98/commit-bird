"""Hard-stop and immediately restart a disposable profile on a private desktop.

python hidden_desktop_restart.py <app.exe> <mock.exe> <new workdir> [repetitions]
"""
from pathlib import Path
import sys
import time

from hidden_app import HiddenApp, check, run


def main():
    app, mock, work = (Path(arg).resolve() for arg in sys.argv[1:4])
    count = int(sys.argv[4]) if len(sys.argv) > 4 else 20
    if count < 1:
        raise ValueError("use a positive repetition count")
    work.mkdir(parents=True)
    a = HiddenApp("restart", str(app), str(mock), str(work / "profile"), "Ctrl+Shift+F21")
    try:
        a.env.update(COMMIT_BIRD_TEST_AUDIO="synthetic")
        durations = []
        for index in range(count):
            started = time.monotonic()
            state = a.start()
            durations.append(time.monotonic() - started)
            if not state.get("overlayRect") or not a.workspace() or a.ended(0):
                check(f"startup {index + 1} failed", False, (a.fate(), a.log))
                return
            a.kill()
            if index == 0:
                a.env.update(COMMIT_BIRD_AGENT_BASE_URL=a.base, MEETING_AGENT_API_KEY="test-only")
        print(f"{count} starts, slowest {max(durations):.2f} s")
        check("all hard stops released the profile for reuse", not a.process)
    finally:
        a.close()


if __name__ == "__main__":
    run(main)
