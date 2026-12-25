"""Settings and update handoff on a disposable desktop. No live services or installers."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

from hidden_app import HiddenApp, check, run, user32


# Only inert text artifacts. The signing key never leaves the Node test process.
FIXTURES = r"""
const { catalog, publicHex } = require(process.argv[1]);
const { privateKey } = require('node:crypto').generateKeyPairSync('ed25519');
const { join } = require('node:path');
const { writeFileSync } = require('node:fs');
const [, , dir, installed] = process.argv;
const write = (name, data) => writeFileSync(join(dir, name), data);
write('public.hex', publicHex(privateKey));
const targets = ['windows-x86_64'];
async function issue(sequence, state, version, platforms = targets) {
  write('CommitBird-' + version + '-Setup.exe', 'test bytes');
  write('CommitBird-' + version + '-macos-aarch64.zip', 'other bytes');
  const envelope = await catalog(dir, {
    version, sequence, notes: 'Fixture notes', expires: Math.floor(Date.now() / 1000) + 3600,
    targets: platforms, withdrawn: state === 'withdrawn',
  }, privateKey);
  if (state === 'bad') envelope.payload = envelope.payload.replace('notes', 'xxxxx');
  write(state + '.json', JSON.stringify(envelope));
}
(async () => {
  await issue(1, 'current', installed);
  await issue(2, 'mac', '99.0.0', ['macos-aarch64']);
  await issue(3, 'bad', '99.0.0');
  await issue(4, 'new', '99.0.0');
  await issue(5, 'withdrawn', '99.0.0', []);
})();
"""


def exercise(a, feed):
    def click(name):
        if not a.click(name):
            raise AssertionError(name)

    def shown(name):
        return name in a.wait(lambda s: name in s["probes"])["probes"]

    def expect(label, state):
        s = a.wait(lambda x: x["updateStatus"] == state
                   and ("downloadUpdate" in x["probes"]) == (state == "available")
                   and ("showUpdate" in x["probes"]) == (state == "staged"))
        check(label, s["updateStatus"] == state
              and ("downloadUpdate" in s["probes"]) == (state == "available")
              and ("showUpdate" in s["probes"]) == (state == "staged"), s["updateStatus"])

    def offer(name, state):
        shutil.copyfile(feed / (name + ".json"), feed / "desktop.json")
        click("checkUpdates")
        expect(f"release {name} is {state}", state)

    a.env.update(COMMIT_BIRD_TEST_RELEASE_DIR=str(feed), COMMIT_BIRD_TEST_AUDIO="synthetic", STT_PROVIDER="auto", STT_PROVIDER_API_KEY="")
    # Hold a test-only shortcut as another program would. Saving an unrelated key must still work.
    a.write("settings.json", {**json.loads(a.read("settings.json")), "FULL_SCREENSHOT_HOTKEY": "Ctrl+Alt+Shift+F23"})
    first = a.start()
    a.page("meeting")
    check("unconfigured Windows has a direct setup action", shown("listeningSetup") and "capture" not in a.probes())
    click("listeningSetup")
    check("automatic selection with no key requires an explicit provider", shown("speechProvider") and "transcriptionKey" not in a.probes())
    click("speechProvider")
    click("selectOption0")  # Included speech must never ask for a personal key.
    check("included speech offers account sign-in without a key field",
          shown("accountSignIn") and "transcriptionKey" not in a.probes())
    click("speechProvider")
    click("selectOption1")  # Windows lists OpenAI after included speech.
    click("transcriptionKey")
    a.type("mock")
    click("saveSettings")
    ready = a.wait(lambda s: s["hasSttKey"] and "saveSettings" not in s["probes"])
    check("shortcut collision does not block saving the transcription key", ready["hasSttKey"] and ready["settings"]["STT_PROVIDER"] == "openai")
    click("settingsClose")
    check("setup returns to an actionable meeting", shown("capture"))
    click("capture")
    a.wait(lambda s: s["listening"])
    a.cmd("time segment")
    transcript = a.wait(lambda s: s["transcript"], 15)["transcript"]
    check("sample reaches the local test transcriber", bool(transcript))
    click("sessionEnd")
    a.wait(lambda s: s["page"] == "History" and "meetingDetail" in s["probes"] and not s["busy"], 20)
    a.cmd("quit")
    check("normal exit after saving", a.ended(15))
    a.kill()
    files = list(Path(a.data, "meetings").glob("*.json"))
    assert len(files) == 1
    meeting = json.loads(files[0].read_text(encoding="utf8"))
    # End flushes the final chunk. The live transcript can still be one chunk behind.
    expected = ("Okay, let's get started, thanks everyone for joining the weekly product sync. "
                "The main topic today is the mobile checkout redesign and whether we can still hit the March launch.")
    check("sample saved once including the final chunk",
          expected.startswith(transcript) and meeting["transcript"] == expected, len(meeting["transcript"]))
    digest = hashlib.sha256(files[0].read_bytes()).digest()
    # Preserve the last compatible profile. An incompatible installation must
    # never open history or attempt a migration before rejecting the marker.
    data = Path(a.data)
    backup = data.with_name("backup")
    shutil.copytree(data, backup)
    marker = data / "profile-format"
    marker.write_text("2", encoding="ascii")
    before = {p.relative_to(data): p.read_bytes() for p in data.rglob("*") if p.is_file()}
    a.start_process()
    until = time.monotonic() + 10
    while time.monotonic() < until and not a.ended(0):
        if "This profile needs a different version" in Path(a.log).read_text(errors="replace"):
            break
        time.sleep(0.1)
    time.sleep(0.5)
    check("incompatible profile triggers a warning before the workspace opens",
          "This profile needs a different version" in Path(a.log).read_text(errors="replace")
          and not Path(a.auto, "state.json").exists() and not a.ended(0))
    a.kill()
    check("no data changed on incompatible launch",
          {p.relative_to(data): p.read_bytes() for p in data.rglob("*") if p.is_file()} == before)
    # Both paths belong to this temporary test. Retain the newer copy separately.
    data.rename(data.with_name("newer"))
    backup.rename(data)
    a.env["STT_PROVIDER_API_KEY"] = "mock"  # The isolated keyring is memory-only.
    a.start()
    a.page("history")
    click("meeting0")
    check("saved meeting reopens unchanged", shown("meetingDetail") and hashlib.sha256(files[0].read_bytes()).digest() == digest)
    a.page("settings")
    click("settings:updates")
    check("version and release notes are available", bool(first["appVersion"]) and shown("releaseNotes"))
    signer = Path(__file__).with_name("sign-desktop-release.cjs")
    if not signer.exists():
        signer = Path(__file__).resolve().parents[2] / "scripts" / "sign-desktop-release.cjs"
    subprocess.run(["node", "-e", FIXTURES, str(signer), str(feed), first["appVersion"]], check=True)
    click("checkUpdates")
    expect("offline", "failed")
    reports = Path(a.data, "support")
    click("diagnosticPreview")
    check("diagnostic review needs a second action", shown("diagnosticExport") and not reports.exists())
    click("diagnosticCancel")
    check("cancelling a report writes nothing", shown("diagnosticPreview") and not reports.exists())
    click("diagnosticPreview")
    click("diagnosticExport")
    check("export offers a local file", shown("diagnosticReveal"))
    saved = list(reports.glob("diagnostics-*.json"))
    check("one report per explicit save", len(saved) == 1)
    text = saved[0].read_text(encoding="utf8")
    report = json.loads(text)
    check("diagnostics contain only the five reviewed fields",
          set(report) == {"build", "platform", "operation", "errorCategory", "correlationId"}
          and report["build"] == first["appVersion"]
          and report["platform"] == "windows-x86_64"
          and report["operation"] == "Desktop update"
          and report["correlationId"] == saved[0].stem.removeprefix("diagnostics-")
          and str(a.data) not in text and "product sync" not in text and "mock" not in text)
    click("diagnosticClose")
    check("closing the report preserves the saved copy", shown("diagnosticPreview")
          and saved[0].read_text(encoding="utf8") == text)
    offer("current", "current")
    offer("mac", "failed")
    offer("bad", "failed")
    offer("new", "available")
    asset = feed / "CommitBird-99.0.0-Setup.exe"
    updates = Path(a.data, "updates")
    asset.write_bytes(b"cut")
    click("downloadUpdate")
    expect("truncated download rejected", "failed")
    check("no installer or temporary file left", not list(updates.rglob("*.exe")) and not list(updates.rglob("*.part")))
    asset.write_bytes(b"test bytes")
    offer("new", "available")
    click("downloadUpdate")
    expect("retry stages verified bytes", "staged")
    files = list(updates.rglob("*.exe"))
    check("only the expected Windows artifact", len(files) == 1 and files[0].name == asset.name and files[0].read_bytes() == asset.read_bytes())
    shutil.copyfile(feed / "withdrawn.json", feed / "desktop.json")
    click("showUpdate")
    expect("withdrawal before handoff blocks reveal", "withdrawn")
    offer("new", "failed")


def main():
    app, mock = map(os.path.abspath, sys.argv[1:3])
    with tempfile.TemporaryDirectory(prefix="desktop-updates-") as tmp:
        feed = Path(tmp, "feed")
        feed.mkdir()
        a = HiddenApp("updates", app, mock, os.path.join(tmp, "test"), "Ctrl+Alt+Shift+F19")
        try:
            if not user32.RegisterHotKey(None, 0x86, 0x4007, 0x86):
                raise AssertionError("The test needs Ctrl+Alt+Shift+F23")
            try:
                exercise(a, feed)
            finally:
                user32.UnregisterHotKey(None, 0x86)
        finally:
            a.close()


if __name__ == "__main__":
    run(main)
