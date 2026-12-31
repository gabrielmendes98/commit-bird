"""Replay a fictional meeting through the recorder in a debug build.

Default: synthetic capture, local mock, disposable profile, test clipboard.
--real-codex on Windows explicitly opts into a few requests using the logged-in
Codex CLI. No microphone, screen, user notes or cloud speech service is used.
"""
import argparse
import json
import os
from pathlib import Path
import shutil
import socket
import subprocess
import tempfile
import time

from recorder_checks import has, panel, settled

SPEECH = "A entrega do projeto Aurora foi adiada para sexta-feira. A Marina vai preparar o relatório."
PRIVATE = "private-fixture-734"


def exercise(command, state, data, codex):
    def wait(name, test, timeout=20):
        until = time.monotonic() + timeout
        while time.monotonic() < until:
            s = state() or {}
            if s and test(s):
                print("PASS", name, flush=True)
                return s
            if panel(s, "state").get("assistantFailed"):
                raise AssertionError("Assistant unavailable during " + name)
            time.sleep(.1)
        raise AssertionError((name, s.get("page"), panel(s, "state").get("tab"),
                              panel(s, "state").get("languageMenu"), panel(s).get("rect"), panel(s).get("controls"),
                              s.get("deviceAccess"), s.get("settings", {}).get("AGENT_PROVIDER")))

    def click(name, part="desk", text=""):
        wait(name + " is present", lambda s: has(s, name, part))
        # A translation can reflow the toolbar and AppKit may have the
        # previous frame's hit region. Move first, then check the rendered
        # target again before dispatching a single press/release pair.
        if not text:
            command("recorder-input hover " + name)
        wait(name + " settled", settled(name, part))
        command("recorder-input " + name + (" " + text if text else ""))

    def language_menu(active):
        click("recLang")
        opened = wait("language actions available", lambda s:
                      has(s, "English") and bool(has(s, "recOff")) == active)
        controls = panel(opened)["controls"]
        if active and controls["recOff"][1] >= controls["English"][1]:
            raise AssertionError("translation opt-out is below the language list")

    s = wait("synthetic capture only", lambda s: s.get("syntheticInputs") and not s["session"])
    provider = "codex" if codex else "openai"
    if s["settings"]["AGENT_PROVIDER"] != provider:
        raise AssertionError("unexpected provider")
    click("recStart", "card")
    wait("one live recorder", lambda s: s["listening"] and has(s, "recThoughts"))
    click("recThoughts")
    click("recPrivate", text=PRIVATE)
    wait("private draft stays in the checkpoint", lambda s:
         any(PRIVATE in p.read_text("utf8") for p in (Path(data) / "interrupted-captures").glob("*.json")))
    if not codex:
        # Reproduce an unplug on both desktop platforms. No hardware or
        # permissions are required. The other input stays in the same session.
        wait("both synthetic inputs selected", lambda s: s["meetingAudio"] == "both")
        command("meter system active")
        command("meter mic lost")
        command("meter mic lost")
        wait("microphone loss reported", lambda s: "Mic lost" in s["captureDetail"] and s["captureLabel"] == "Check audio")
        started = time.monotonic()
        command("hear " + SPEECH)
        while time.monotonic() - started < 12:
            command("meter system active")
            time.sleep(.3)
            s = state() or {}
            if s and (not s["listening"] or len(s["interruptions"]) != 1):
                raise AssertionError("mic loss stopped capture or created duplicate interruptions")
        wait("speech continued during mic loss", lambda s:
             s["transcript"] == SPEECH and "System audio active" in s["captureDetail"])
        command("meter mic retry")
        s = wait("one interruption recovers without duplicating speech", lambda s:
                 s["listening"] and len(s["interruptions"]) == 1
                 and s["captureLabel"] == "Listening" and "Recovered" in s["interruptions"][0][1] and s["transcript"] == SPEECH)
        if not 11 <= int(s["interruptions"][0][1].split()[-1][:-1]) <= 16:
            raise AssertionError("incorrect microphone interruption duration")
    else:
        command("hear " + SPEECH)
    wait("Portuguese source arrives once", lambda s: s["transcript"].count(SPEECH) == 1)
    click("recTranscript")
    language_menu(False)
    click("English")
    s = wait("English translation returns", lambda s: panel(s, "state").get("translated"), 120)
    translated = panel(s, "state")["fixtureTranslation"]
    if PRIVATE in translated or (codex and not all(x in translated.lower() for x in ("aurora","friday","marina","report"))):
        raise AssertionError("translation changed the facts or exposed private text")
    language_menu(True)
    click("recOff")
    wait("turning off translation keeps source text", lambda s:
         not panel(s, "state")["translated"] and SPEECH in s["transcript"])
    click("recQuestion", text="Who prepares the report? Answer with the name only.")
    time.sleep(.3)
    click("recAsk")
    s = wait("answer arrives", lambda s: panel(s, "state").get("answered"), 120)
    answer = panel(s, "state")["fixtureAnswer"]
    if PRIVATE in answer or (codex and "marina" not in answer.lower()):
        raise AssertionError("incorrect owner or private text in response")
    if codex:
        print("PASS real Codex translated the project, date, owner and deliverable and answered the ownership question")
        click("recCatch")
        s = wait("catch-up uses the same speech", lambda s:
                 (text := panel(s,"state")["fixtureAnswer"]) and text != answer, 120)
        catch = panel(s,"state")["fixtureAnswer"].lower()
        if PRIVATE in catch or "marina" not in catch or "aurora" not in catch:
            raise AssertionError("catch-up lost a key fact or included private text")
    command("page transcript")
    wait("isolated clipboard accessible", lambda s: s["page"] == "Transcript")
    click("recCopy")
    wait("copied speech excludes notes and answers", lambda s:
         (s.get("transcriptClipboard") or "").strip() == SPEECH)
    click("recEnd")
    wait("end opens saved summary", lambda s:
         not s["session"] and panel(s, "state").get("tab") == "summary", 120)
    saved, = (Path(data) / "meetings").glob("*.json")
    record = json.loads(saved.read_text("utf8"))
    if record["review"]["private_notes"] != PRIVATE or record["transcript"].count(SPEECH) != 1:
        raise AssertionError("private note or speech changed")
    command("page transcript")
    wait("saved recorder keeps clipboard access", lambda s:
         s["page"] == "Transcript" and has(s, "recShare"))
    click("recShare")
    click("recMarkdown")
    wait("shared Markdown contains the original only", lambda s:
         "## Transcript" in (s.get("transcriptClipboard") or "") and SPEECH in s["transcriptClipboard"]
         and PRIVATE not in s["transcriptClipboard"])
    print("PASS recorder rehearsal complete", flush=True)


def windows(args, work):
    from hidden_app import HiddenApp
    a = HiddenApp("isolated-tools", args.app, args.mock, str(work / "desktop"), "Ctrl+Alt+F19")
    try:
        a.env.update(COMMIT_BIRD_TEST_AUDIO="synthetic", COMMIT_BIRD_TEST_CALLS="1")
        if not args.real_codex:
            a.env["AUDIO_SOURCE"] = "both"
        if args.real_codex:
            exe = shutil.which("codex.exe")
            if not exe:
                raise RuntimeError("Install and sign in to Codex before the opt-in test")
            for key in ("OPENAI_API_KEY", "CODEX_API_KEY", "OPENAI_BASE_URL", "COMMIT_BIRD_OPENAI_BASE_URL"):
                a.env.pop(key, None)
            a.env.update(AGENT_PROVIDER="codex", AGENT_MODEL="cli-default", COMMIT_BIRD_CODEX=exe,
                         AGENT_API_KEY="", STT_PROVIDER="groq", STT_PROVIDER_API_KEY="mock")
        Path(a.auto,"call.txt").write_text("browser",encoding="ascii")
        a.start()
        exercise(a.cmd, a.state, a.data, args.real_codex)
        a.cmd("quit")
        if not a.ended(15):
            raise AssertionError("did not quit")
    finally:
        a.close()


def mac(args, work):
    from macos_desktop import Desktop, child_environment
    if args.real_codex:
        raise ValueError("Packaged Mac checks never contact an external provider")
    desktop = Desktop(Path(args.app), work, 20, "Command+Control+Option+Shift+F19")
    desktop.write_json("settings.json", dict(desktop.settings, shortcutVersion="2", AUDIO_SOURCE="both"))
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    base = f"http://127.0.0.1:{port}"
    env = child_environment(desktop.auto, desktop.data)
    env.update(COMMIT_BIRD_TEST_AUDIO="synthetic", STT_PROVIDER_API_KEY="mock", AGENT_API_KEY="mock",
               COMMIT_BIRD_OPENAI_BASE_URL=base + "/v1", COMMIT_BIRD_GROQ_BASE_URL=base + "/openai/v1")
    (desktop.auto / "call.txt").write_text("browser",encoding="ascii")
    with subprocess.Popen([args.mock], env=dict(env, HOST="127.0.0.1", PORT=str(port))) as mock:
        try:
            desktop.process = subprocess.Popen([args.app], cwd=work, env=env, start_new_session=True)
            exercise(desktop.command, desktop.state, desktop.data, False)
            desktop.quit()
        finally:
            desktop.close()
            mock.terminate()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=os.path.abspath)
    parser.add_argument("mock", type=os.path.abspath)
    parser.add_argument("--real-codex", action="store_true")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="commit-bird-tools-") as root:
        if os.name == "nt":
            from hidden_app import run
            run(lambda: windows(args, Path(root)))
        else:
            mac(args, Path(root))
