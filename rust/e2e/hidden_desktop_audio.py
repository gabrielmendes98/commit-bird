"""Audio readiness navigation on a private desktop. Never start a capture or a test."""
import os
import sys
import tempfile

from hidden_app import HiddenApp, check, run


def exercise(a):
    def shown(*names):
        wanted = set(names)
        s = a.wait(lambda s: wanted <= set(s["probes"]))
        return wanted <= set(s.get("probes", {}))

    def click(name):
        if not a.click(name):
            raise AssertionError(name)

    def settings_checks():
        click("userSettings")
        click("settings:meeting")
        assert shown("quickCheck", "meetingPrep")

    a.start()
    check("empty meeting prioritizes the two start actions and source", shown("capture", "startInterview", "meetingAudio")
          and not {"quickCheck", "meetingPrep"}.intersection(a.probes()))
    check("new toolbar keeps focus, overlay and Settings", shown("userSettings", "userWidget", "userFocus"))
    settings_checks()
    original = a.state()["settings"]["AUDIO_SOURCE"]
    click("meetingPrep")
    check("optional prep opens before listening", shown("chooseBoth", "chooseMic", "chooseSystem", "audioTest"))
    click("chooseBoth")
    check("two device pickers and two meters", shown("micWave", "systemWave", "audioMicDevice", "audioSystemDevice"))
    click("audioMicDevice")
    check("automatic device and refresh available", shown("audioMicDevice:0", "refreshDevices"))
    click("refreshDevices")
    click("chooseMic")
    check("mic only hides system meter", shown("micWave", "enableSystem") and "systemWave" not in a.probes())
    click("enableSystem")
    check("enable restores both", shown("systemWave", "micWave"))
    click("chooseSystem")
    check("system only hides mic meter", shown("systemWave", "enableMic") and "micWave" not in a.probes())
    click("enableMic")
    click("audioSystemDevice")
    click("audioSystemDevice:0")
    click("closePrep")
    check("same meeting uses both without changing defaults", shown("meetingAudio") and a.state()["meetingAudio"] == "both"
          and a.state()["settings"]["AUDIO_SOURCE"] == original)
    settings_checks()
    click("quickCheck")
    check("quick check keeps the start button", shown("capture", "audioTest", "micWave", "systemWave", "closeCheck"))
    click("meetingPrep")
    check("detailed setup uses the same selection", shown("closePrep", "micWave", "systemWave"))
    a.key(0x1B)
    check("escape returns to meeting", shown("meetingAudio") and "audioTest" not in a.probes())
    settings_checks()
    click("quickCheck")
    click("closeCheck")
    check("collapsing quick check restores the composer", shown("conversation", "meetingAudio"))
    check("no session, transcript or saved audio", not a.state()["listening"] and not os.listdir(a.path("meetings")))


def main():
    app, mock = map(os.path.abspath, sys.argv[1:3])
    with tempfile.TemporaryDirectory(prefix="commit-bird-audio-") as tmp:
        a = HiddenApp("audio-readiness", app, mock, os.path.join(tmp, "desktop"), "Ctrl+Alt+F17")
        try:
            exercise(a)
        finally:
            a.close()


if __name__ == "__main__":
    run(main)
