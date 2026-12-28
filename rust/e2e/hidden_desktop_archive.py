"""Archive discovery, navigation and restart on an isolated Windows desktop."""
import os
import sys

from hidden_app import HiddenApp, check, run
import meeting_archive


def main():
    app, mock, work = map(os.path.abspath, sys.argv[1:4])
    desktop = HiddenApp("archive", app, mock, work, "Ctrl+Alt+Shift+F16")
    for key in ("AGENT_API_KEY", "STT_PROVIDER_API_KEY", "OPENAI_API_KEY", "GROQ_API_KEY", "CURSOR_API_KEY"):
        desktop.env[key] = ""

    def wait(name, test):
        state = desktop.wait(test, 15)
        check(name, test(state))

    try:
        records = meeting_archive.seed(desktop.data)
        desktop.start()
        meeting_archive.exercise(desktop.cmd, wait, desktop.data, records)
        desktop.cmd("quit")
        check("the archive closes cleanly", desktop.ended(15))
        desktop.kill()
        desktop.start()
        meeting_archive.after_restart(desktop.cmd, wait, desktop.data, records)
        meeting_archive.review(desktop.cmd, wait, desktop.data, records)
        pages = ("History", "Context", "Modes", "Board", "Pulls", "Projects", "Code", "Transcript", "Meeting")
        rows = {"nav-" + name.lower() for name in pages}
        for page in pages:
            if not desktop.click("nav-" + page.lower()):
                raise AssertionError(page)
            wait(page + " opens from the same nine sidebar rows without starting a session",
                 lambda s: s["page"] == page and rows <= s["probes"].keys()
                 and meeting_archive.no_recent(s) and "workspaceMenu" not in s["probes"]
                 and not s["session"] and not s["listening"])
        desktop.cmd("quit")
        check("the second launch exits", desktop.ended(15))
    finally:
        desktop.close()


if __name__ == "__main__":
    run(main)
