"""Opt-in smoke test of the Rust GPUI app on a logged-in macOS desktop.

Usage: python3 rust/e2e/macos_desktop.py /path/to/commit-bird --run
The app's workspace, overlay, and menu bar item will appear briefly. The script
uses file automation only, an isolated profile, and a temporary global shortcut.
It never captures sound/screens, starts transcription, or contacts providers.
"""

import argparse
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import time

import meeting_archive
import live_transcript
import recorder_checks


SHORTCUTS = (
    "HOTKEY", "SCREENSHOT_HOTKEY", "FULL_SCREENSHOT_HOTKEY", "SCREEN_ASSIST_HOTKEY",
    "IMPROVE_SOLUTION_HOTKEY", "CLEAR_CHAT_HOTKEY", "SETTINGS_HOTKEY", "STEALTH_HOTKEY",
    *(f"OVERLAY_{name}_HOTKEY" for name in (
        "TOGGLE", "LEFT", "RIGHT", "UP", "DOWN", "SCROLL_UP", "SCROLL_DOWN",
        "OPACITY_DOWN", "OPACITY_UP", "RESET",
    )),
)


def initial_settings(stealth_hotkey):
    return {
        **dict.fromkeys(SHORTCUTS, ""),
        "STEALTH_HOTKEY": stealth_hotkey,
        "AGENT_PROVIDER": "openai",
        "AGENT_MODEL": "gpt-4.1-mini",
        "STT_PROVIDER": "openai",
        "OVERLAY_OPACITY": "100",
        "MEETING_AUDIO_LANGUAGE": "en-US",
        "OUTPUT_LANGUAGE": "en-US",
        "AUDIO_SOURCE": "system",
        "AUTO_ANSWER": "off",
        "OVERLAY_DISPLAY": "primary",
        "AUTO_LAUNCH": "off",
    }


def child_environment(auto, data):
    # Do not inherit provider credentials, executable overrides, or proxy URLs.
    env = {key: os.environ[key] for key in ("HOME", "USER", "LOGNAME", "TMPDIR", "LANG", "LC_ALL", "LC_CTYPE")
           if key in os.environ}
    env.update(
        PATH="/usr/bin:/bin:/usr/sbin:/sbin",
        COMMIT_BIRD_AUTOMATION=str(auto),
        COMMIT_BIRD_DATA_DIR=str(data),
        COMMIT_BIRD_TEST_CALLS="1",
        AGENT_API_KEY="",
        STT_PROVIDER_API_KEY="",
        OPENAI_API_KEY="",
        GROQ_API_KEY="",
        CURSOR_API_KEY="",
        COMMIT_BIRD_OPENAI_BASE_URL="http://127.0.0.1:1/v1",
        COMMIT_BIRD_GROQ_BASE_URL="http://127.0.0.1:1/openai/v1",
        NO_PROXY="127.0.0.1,localhost",
    )
    return env


def check(name, condition, detail=""):
    if not condition:
        raise AssertionError(f"{name}: {detail}")
    print(f"PASS {name}", flush=True)


class Desktop:
    def __init__(self, app, work, timeout, stealth_hotkey):
        self.app = app
        self.work = work
        self.timeout = timeout
        self.auto = work / "automation"
        self.data = work / "data"
        self.log = work / "app.log"
        self.auto.mkdir(mode=0o700)
        self.data.mkdir(mode=0o700)
        self.settings = initial_settings(stealth_hotkey)
        self.write_json("settings.json", dict(self.settings, shortcutVersion="2"))
        self.write_json("workbench-settings.json", {"focusHotkey": "", "repoFolders": [], "appearance": "auto"})
        self.process = None
        self.last_state = {}

    def write_json(self, name, value):
        (self.data / name).write_text(json.dumps(value), encoding="utf-8")

    def start(self):
        for name in ("state.json", "commands.txt"):
            (self.auto / name).unlink(missing_ok=True)
        self.last_state = {}
        with self.log.open("wb") as output:
            self.process = subprocess.Popen(
                [str(self.app)], cwd=self.work, env=child_environment(self.auto, self.data),
                stdin=subprocess.DEVNULL, stdout=output, stderr=subprocess.STDOUT,
                start_new_session=True,
            )
        state = self.wait("GPUI desktop starts", lambda s: s.get("workspaceShown") is True
                         and isinstance(s.get("overlayRect"), list) and len(s["overlayRect"]) == 4
                         and s["overlayRect"][2] > 0 and s["overlayRect"][3] > 0
                         and isinstance(s.get("settings"), dict)
                         and (self.auto / "commands.txt").is_file())

        check("Auto applies the system palette at startup",
              state.get("savedAppearance") == "auto" and state.get("palette") in ("white", "dark")
              and state["palette"] == state.get("systemPalette"))
        return state

    def state(self):
        try:
            value = json.loads((self.auto / "state.json").read_text(encoding="utf-8"))
        except (OSError, ValueError):
            # The first snapshot might still be pending.
            return None
        if not isinstance(value, dict):
            return None
        self.last_state = value
        return value

    def wait(self, name, predicate):
        before = (self.last_state.get("renders") or {}).get("workspace")
        deadline = time.monotonic() + self.timeout
        while time.monotonic() < deadline:
            if self.process.poll() is not None:
                raise AssertionError(f"{name}: app exited with code {self.process.returncode}")
            state = self.state()
            if state is not None:
                if state.get("listening") or state.get("session"):
                    raise AssertionError(f"{name}: unexpected live audio session")
                if predicate(state):
                    print(f"PASS {name}", flush=True)
                    return state
            time.sleep(0.1)
        report = self.diagnostic()
        report["workspaceFramesBeforeWait"] = before
        # Request fresh display-link diagnostics without triggering a redraw.
        if (self.auto / "commands.txt").is_file():
            self.command("frame-status")
            end_offset = (self.auto / "commands.txt").stat().st_size
            end = time.monotonic() + 1
            while time.monotonic() < end:
                state = self.state() or {}
                if state.get("commandBytes", 0) >= end_offset:
                    report["frameStatus"] = state.get("frameStatus")
                    break
                time.sleep(0.05)
        raise AssertionError(f"{name}: no matching state within {self.timeout:g}s; {report}")

    def wait_for_inventory_frame(self):
        # The asynchronous inventory can finish before the next native frame
        # replaces the disabled mouse button. Inspect the frame without
        # requesting a redraw or sending the click twice.
        pending = None

        def ready(state):
            nonlocal pending
            if pending is not None:
                if state.get("commandBytes", 0) < pending:
                    return False
                frame = state.get("frameStatus") or {}
                if frame.get("dirty") is False and "mouseCheck" in state["probes"]:
                    return True
            self.command("frame-status")
            pending = (self.auto / "commands.txt").stat().st_size
            return False

        self.wait("local inventory result rendered", ready)

    def command(self, line):
        if "\n" in line or "\r" in line:
            raise ValueError("Automation commands must occupy one line")
        with (self.auto / "commands.txt").open("a", encoding="utf-8") as commands:
            commands.write(line + "\n")

    def diagnostic(self):
        keys = ("page", "status", "overlayVisible", "overlayShown", "workspaceShown", "trayAvailable",
                "stealth", "stealthAvailable", "busy", "configurationError", "notice")
        report = {key: self.last_state.get(key) for key in keys}
        report["navigation"] = self.last_state.get("navigation")
        report["deviceChecks"] = self.last_state.get("deviceChecks")
        report["recorder"] = (self.last_state.get("recorder") or {}).get("desk")
        report["recorderTab"] = ((self.last_state.get("recorder") or {}).get("state") or {}).get("tab")
        report["transcriptView"] = self.last_state.get("transcriptView")
        report["matchVisible"] = self.last_state.get("transcriptMatchVisible")
        report["archiveView"] = self.last_state.get("archiveView")
        report["workspaceFrames"] = (self.last_state.get("renders") or {}).get("workspace")
        report["resultCount"] = len(self.last_state.get("meetings") or [])
        report["archiveControls"] = [key for key in ("conversation", "historySearch", "historySearchFocused", "meeting0", "meetingDetail")
                                     if key in (self.last_state.get("probes") or {})]
        return report

    def quit(self):
        self.command("quit")
        try:
            code = self.process.wait(timeout=self.timeout)
        except subprocess.TimeoutExpired as error:
            raise AssertionError("Desktop did not quit through its own controller") from error
        check("desktop quits normally", code == 0, code)

    def close(self):
        if self.process is None or self.process.poll() is not None:
            return
        # Prefer the application's own shutdown path, even following a failed check.
        try:
            self.command("quit")
            self.process.wait(timeout=3)
            return
        except (OSError, subprocess.TimeoutExpired):
            pass
        # Signal only the process group created by this script, then reap it.
        for sig in (signal.SIGTERM, signal.SIGKILL):
            if self.process.poll() is not None:
                return
            try:
                os.killpg(self.process.pid, sig)
            except ProcessLookupError:
                pass
            try:
                self.process.wait(timeout=3)
                return
            except subprocess.TimeoutExpired:
                continue
        raise RuntimeError("Could not stop the isolated desktop process")

    def exercise(self):
        records = meeting_archive.seed(self.data)
        activity = self.auto / "call.txt"
        activity.write_text("teams", encoding="ascii")
        state = self.start()
        check("isolated profile has no provider credentials", state.get("hasAgentKey") is False
              and state.get("hasSttKey") is False, self.diagnostic())
        check("standard package omits room and agent actions",
              state["room"]["helper"] is False and state["meetingAgent"]["available"] is False
              and "sendAgent" not in state["probes"])
        check("menu bar item is available", state.get("trayAvailable") is True, self.diagnostic())
        check("temporary stealth shortcut is registered", state.get("stealthAvailable") is True,
              f"{self.settings['STEALTH_HOTKEY']} may be unavailable; {self.diagnostic()}")
        check("overlay begins hidden", state.get("overlayShown") is False and state.get("overlayVisible") is False,
              self.diagnostic())
        self.wait("a call at launch prompts without recording or user input", lambda s:
                  "callSetup" in s["probes"] and not s["session"] and not s["listening"] and not s["overlayShown"])
        self.wait("idle microphone appears independently of the invitation", lambda s:
                  "mic" in ((s.get("recorder") or {}).get("dock") or {}).get("controls", {})
                  and s["recorder"]["dock"]["shown"] and not s["session"])
        self.wait("quiet call card renders above other windows", lambda s:
                  "recStart" in ((s.get("recorder") or {}).get("card") or {}).get("controls", {})
                  and s["recorder"]["card"]["shown"] and not s["session"])
        activity.write_text("", encoding="ascii")
        self.wait("idle call prompt clears when the call ends", lambda s:
                  "callPrompt" not in s["probes"] and not s["session"] and not s["recorder"]["card"])
        recorder_checks.browser_preview(activity, self.state)
        self.wait("joining the browser call offers setup without recording", lambda s:
                  "callSetup" in s["probes"] and recorder_checks.has(s, "recStart", "card"))
        activity.write_text("", encoding="ascii")
        self.wait("browser exit clears both invitations", lambda s:
                  "callPrompt" not in s["probes"] and not s["recorder"]["card"])
        recorder_checks.exercise_dock(self.command, self.wait)
        self.command("toggle-overlay")
        self.wait("overlay appears", lambda s: s.get("overlayShown") is True and s.get("overlayVisible") is True)
        self.command("toggle-overlay")
        self.wait("overlay hides", lambda s: s.get("overlayShown") is False and s.get("overlayVisible") is False)
        live_transcript.exercise(self.command, self.wait)
        meeting_archive.exercise(self.command, self.wait, self.data, records)
        self.quit()
        self.start()
        meeting_archive.after_restart(self.command, self.wait, self.data, records)
        meeting_archive.review(self.command, self.wait, self.data, records)
        self.command("review-click meetingMore")
        self.wait("saved meeting offers a separate window", lambda s: "openSavedRecorder" in s["probes"])
        self.command("review-click openSavedRecorder")
        self.wait("native recorder opens on the saved summary", lambda s:
                  (s["recorder"].get("state") or {}).get("tab") == "summary" and not s["session"]
                  and "recThoughts" in s["recorder"]["desk"]["controls"])
        recorder_checks.exercise_saved(self.command, self.wait, self.data)
        self.command("page settings")
        self.wait("Settings page opens", lambda s: s.get("page") == "Settings" and s.get("workspaceShown") is True)

        def check_input(key, condition):
            self.command("check-input " + key)
            self.wait("local settings rehearsal · " + key, condition)

        self.wait("diagnostics navigation available", lambda s: "settings:diagnostics" in s["probes"])
        check_input("settings:diagnostics", lambda s: "runLocalCheck" in s["probes"])
        check_input("runLocalCheck", lambda s: s["deviceChecks"]["localComplete"] and not s["session"])
        self.wait_for_inventory_frame()
        for key, stage in [("mouseCheck", "Back"), ("back", "Forward"), ("forward", "Right"),
                           ("context", "Dismiss"), ("escape", "Done")]:
            check_input(key, lambda s: s.get("deviceChecks", {}).get("mouse") == stage)
        check_input("settings:meeting", lambda s: "detectionSnooze" in s["probes"])
        check_input("detectionSnooze", lambda s: s["detectionSnoozed"])
        check_input("detectionSnooze", lambda s: not s["detectionSnoozed"])

        changed = dict(self.settings, STT_PROVIDER="macos", MEETING_AUDIO_LANGUAGE="pt-BR", OVERLAY_OPACITY="73")
        self.command("save-settings " + ";".join(f"{key}={value}" for key, value in changed.items()))
        self.wait("controller saves local speech selection and overlay opacity", lambda s:
                  s.get("settings", {}).get("STT_PROVIDER") == "macos"
                  and s.get("settings", {}).get("MEETING_AUDIO_LANGUAGE") == "pt-BR"
                  and abs(s.get("opacity", 0) - 0.73) < 0.001
                  and not s.get("hasSttKey"))
        persisted = json.loads((self.data / "settings.json").read_text(encoding="utf-8"))
        check("settings persisted only in isolated profile", persisted.get("STT_PROVIDER") == "macos"
              and persisted.get("MEETING_AUDIO_LANGUAGE") == "pt-BR" and persisted.get("OVERLAY_OPACITY") == "73"
              and all(key not in persisted for key in ("AGENT_API_KEY", "STT_PROVIDER_API_KEY")))

        self.command("toggle-overlay")
        self.wait("overlay is shown before stealth", lambda s: s.get("overlayShown") is True)
        self.command("stealth")
        self.wait("stealth hides workspace and menu bar item", lambda s: s.get("stealth") is True
                  and s.get("workspaceShown") is False and s.get("trayAvailable") is False
                  and s.get("overlayShown") is True and not s["recorder"]["desk"] and not s["recorder"]["dock"])
        self.command("stealth")
        self.wait("leaving stealth restores workspace and menu bar item", lambda s: s.get("stealth") is False
                  and s.get("workspaceShown") is True and s.get("trayAvailable") is True
                  and (s["recorder"].get("dock") or {}).get("shown"))
        self.quit()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=Path, help="Rust binary or CommitBird.app bundle")
    parser.add_argument("--run", action="store_true", help="opt in to opening windows on the current desktop")
    parser.add_argument("--timeout", type=float, default=20, help="maximum seconds per assertion or graceful quit")
    parser.add_argument("--stealth-hotkey", default="Command+Ctrl+Alt+Shift+F19",
                        help="rare temporary shortcut, used only while this isolated process runs")
    args = parser.parse_args()
    if not args.run:
        parser.error("pass --run to opt in to visible desktop automation")
    if sys.platform != "darwin":
        parser.error("this smoke test needs a logged-in macOS desktop")
    if not 0 < args.timeout < float("inf"):
        parser.error("--timeout must be positive and finite")
    if any(char in args.stealth_hotkey for char in ";=\r\n") or not args.stealth_hotkey.strip():
        parser.error("invalid --stealth-hotkey")
    app = args.app.expanduser().resolve()
    if app.suffix == ".app":
        app = app / "Contents" / "MacOS" / "commit-bird"
    if not app.is_file() or not os.access(app, os.X_OK):
        parser.error(f"cannot execute {app}")

    os.umask(0o077)
    with tempfile.TemporaryDirectory(prefix="commit-bird-macos-desktop-") as folder:
        desktop = Desktop(app, Path(folder), args.timeout, args.stealth_hotkey)
        try:
            desktop.exercise()
        except (AssertionError, OSError, ValueError) as error:
            print(f"FAIL {error}", file=sys.stderr, flush=True)
            if desktop.log.is_file():
                print("App output (tail):", file=sys.stderr)
                with desktop.log.open("rb") as output:
                    output.seek(max(0, desktop.log.stat().st_size - 4000))
                    print(output.read().decode("utf-8", "replace"), file=sys.stderr)
            return 1
        finally:
            desktop.close()
    return 0


if __name__ == "__main__":
    sys.exit(main())
