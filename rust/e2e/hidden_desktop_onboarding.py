"""Exercise first run on a private Windows desktop. Never open an audio device."""
import json
import os
import shutil
from pathlib import Path
import sys
import tempfile

from hidden_app import HiddenApp, check, run


def exercise(a):
    def shown(name):
        return name in a.wait(lambda s: name in s["probes"]).get("probes", {})

    def click(name):
        if not a.click(name):
            raise AssertionError(name)

    # Simulate a clean installation. Keep the harness's isolated keyboard shortcuts.
    a.env.update(json.loads(a.read("settings.json")))
    os.remove(a.path("settings.json"))
    a.env.update(AGENT_API_KEY="", STT_PROVIDER_API_KEY="", STT_PROVIDER="auto")
    a.start()
    check("fresh profile starts with the sample", shown("setupStart"))
    click("askOwners")
    check("the question changes the answer", shown("sampleOwners"))
    click("sampleRecap")
    check("recap shows a draft without a real meeting", shown("sampleDraft") and not os.listdir(a.path("meetings")))
    click("setupStart")
    click("setupSkipAssistant")
    click("sttIncluded")
    check("included speech is offered without a personal API key or coding subscription",
          shown("accountSignIn") and "setupSpeechKey" not in a.probes() and not a.state()["hasAgentKey"])
    click("setupNext")
    check("an unsigned profile cannot start included speech", shown("setupError") and not a.state()["hasSttKey"])
    click("setupBack")
    click("setupOpenAI")
    click("setupNext")
    check("a missing assistant key blocks the next step", shown("setupError"))
    click("setupAgentKey")
    a.type("setup-agent-example")
    click("setupNext")
    check("assistant saved and speech key is separate", shown("setupSpeechKey") and a.state()["hasAgentKey"])
    click("setupSpeechKey")
    a.type("wrong-provider-example")
    click("sttGroq")
    click("setupNext")
    check("changing providers clears the previous key and requires a new one", shown("setupError"))
    click("setupSpeechKey")
    a.type("setup-speech-example")
    click("setupNext")
    check("audio test is opt-in", shown("setupTest") and a.state()["hasSttKey"])
    click("testBoth")
    click("setupNext")
    check("finish shows the chosen providers and source", shown("setupSummary"))
    click("setupNext")
    check("finish opens the empty meeting", shown("capture") and "setupStart" not in a.probes())
    settings = json.loads(a.read("settings.json"))
    check("Groq and both devices were saved", settings.get("STT_PROVIDER") == "groq" and settings.get("AUDIO_SOURCE") == "both")
    check("no keys appear in settings, progress, logs or automation",
          all("setup-agent-example" not in data and "setup-speech-example" not in data and "wrong-provider-example" not in data for data in a.everything().values()))
    check("finish recorded", json.loads(a.read("onboarding.json"))["position"] == "finished")
    a.kill()
    a.start()
    check("completed setup stays dismissed after restart", shown("conversation") and "setupAssistant" not in a.probes() and "setupStart" not in a.probes())
    a.kill()

    # Reuse the same desktop with a new, empty test profile.
    for name in ("settings.json", "onboarding.json"):
        os.remove(a.path(name))
    a.start()
    click("skipWelcome")
    check("skipping the sample shows the workspace checklist", shown("setupAssistant"))
    click("setupAudio")
    click("testMic")
    click("setupNext")
    check("the checklist accepts audio before the assistant", shown("setupAssistant") and json.loads(a.read("onboarding.json"))["audio"] == "microphone")
    a.kill()
    a.start()
    check("partial setup reopens on the checklist", shown("setupAudio"))
    click("setupAssistant")
    check("both CLI assistants are listed", shown("setupClaude") and shown("setupCodex"))
    click("setupClaude")
    click("setupNext")
    settings = json.loads(a.read("settings.json"))
    check("Claude Code saves without an API key", shown("setupAudio") and settings["AGENT_PROVIDER"] == "claude"
          and settings["AGENT_MODEL"] == "cli-default" and not a.state()["hasAgentKey"])
    a.kill()
    a.start()
    check("Claude Code survives restart", shown("setupAssistant") and a.state()["settings"]["AGENT_PROVIDER"] == "claude"
          and a.state()["agentReady"])
    click("setupAssistant")
    click("setupCodex")
    click("setupNext")
    check("detected Codex can be selected without a key", shown("setupAudio") and json.loads(a.read("settings.json"))["AGENT_PROVIDER"] == "codex")
    click("setupTrySample")
    click("setupStart")
    check("replaying the sample returns to the checklist", shown("deferSetup"))
    click("deferSetup")
    check("deferring keeps a way back", shown("resumeSetup"))
    a.kill()
    a.start()
    check("deferral survives a restart", shown("resumeSetup"))
    click("resumeSetup")
    check("setup resumes in the workspace", shown("setupAssistant"))
    click("deferSetup")
    a.page("settings")
    click("settings:meeting")
    click("resumeSetup")
    check("Meeting and overlay settings reopen the checklist", shown("setupAssistant"))
    a.kill()

    for name in ("settings.json", "onboarding.json"):
        os.remove(a.path(name))
    a.env.pop("COMMIT_BIRD_CODEX", None)
    a.start()
    click("setupStart")
    assert shown("setupClaude")
    click("setupNext")
    check("Claude alone is selected automatically", shown("sttOpenAI") and a.state()["settings"]["AGENT_PROVIDER"] == "claude")
    a.kill()
    a.write("onboarding.json", {"position": "finished"})
    a.start()
    a.page("settings")
    click("settings:agent")
    check("Claude settings show the installed tool without an API key",
          shown("checkPrograms") and "agentKey" not in a.probes())
    a.page("meeting")
    a.cmd("chat Review our sample decision")
    reply = a.wait(lambda s: s["latestReply"] and not s["busy"], 20)
    check("the selected Claude assistant answers in the meeting", reply["latestReply"] == "Sample decision confirmed.")
    runs = [json.loads(line) for line in Path(a.env["FAKE_CLI_LOG"]).read_text(encoding="utf-8").splitlines()]
    launches = [run for run in runs if run["event"] == "start"]
    check("only Claude saw the request and it went over stdin", len(launches) == 1 and launches[0]["cli"] == "claude"
          and "sample decision" in launches[0]["stdin"] and "sample decision" not in str(launches[0]["args"]))
    a.kill()
    for name in ("settings.json", "onboarding.json"):
        os.remove(a.path(name))
    a.env.pop("COMMIT_BIRD_CLAUDE", None)
    a.start()
    click("setupStart")
    check("no CLI defaults to the OpenAI key field", shown("setupAgentKey"))
    click("setupCodex")
    check("a missing CLI offers a recheck", shown("checkCodex"))
    click("skipSetup")
    check("skipping guided setup also leads to the checklist", shown("setupTranscription"))


def main():
    app, mock = map(os.path.abspath, sys.argv[1:3])
    with tempfile.TemporaryDirectory(prefix="commit-bird-onboarding-") as tmp:
        a = HiddenApp("onboarding", app, mock, os.path.join(tmp, "desktop"), "Ctrl+Alt+F18")
        try:
            claude = Path(tmp) / "claude.exe"
            shutil.copyfile(Path(mock).with_name("commit-bird-fake-cli.exe"), claude)
            scenario = Path(tmp) / "scenario.json"
            scenario.write_text(json.dumps({"steps": [{"answer": "Sample decision confirmed."}]}))
            a.env.update(COMMIT_BIRD_CLAUDE=str(claude), FAKE_CLI_LOG=str(Path(tmp) / "cli.jsonl"),
                         FAKE_CLI_SCENARIO=str(scenario))
            a.env["COMMIT_BIRD_CODEX"] = mock  # Only file detection is needed.
            exercise(a)
        finally:
            a.close()


if __name__ == "__main__":
    run(main)
