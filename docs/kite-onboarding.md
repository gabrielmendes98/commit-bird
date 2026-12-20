# First meeting setup

A new profile opens with a sample meeting. Existing installations with saved settings, configured credentials or recent meetings go straight to the workspace. Reopen the checklist from **Settings → Meeting and overlay → Meeting setup** when no meeting or conversation is open.

## 1. Try the sample

Ask what the team decided or who owns the follow-up. **View recap** shows a draft based on the same conversation. This example runs locally with prepared answers. It never opens an audio device, calls a provider or creates a meeting in history.

![Sample product sync with a suggested question and answer](kite-onboarding/sample.png)

## 2. Set up a meeting

Choose **Set up my first meeting** to continue.

1. **Assistant** offers Codex CLI when installed or OpenAI with an API key. Detection checks for the executable. Sign in to Codex before using it.
2. **Transcription** uses a separate OpenAI or Groq key. The app saves keys through Windows Credential Manager. The first provider request checks access.
3. **Audio** lets you choose system sound, microphone or both. **Test audio** opens only the selected inputs for up to 12 seconds. Test audio stays in memory and is discarded. Changing sources, leaving the step or choosing **Stop test** ends the check. You can also save a source without testing.
4. **Open Meeting** returns to the empty meeting. Choose **Start listening** to send meeting audio to the selected transcription service.

![Guided assistant setup with Codex detected](kite-onboarding/assistant.png)

![Local audio test before it starts](kite-onboarding/audio.png)

During the test and while listening, the large Kite and compact meters follow the volume of the selected audio mix. When no new samples arrive for 100 ms the meter decays toward silence. The bars are static while idle and when the system requests reduced motion.

## 3. Finish later

Choose **Set up later** from the sample or a guided step to open the workspace checklist. Complete the three items in any order. Choose **Set up later** there to use the workspace immediately. The **Meeting setup** button in the empty meeting reopens it.

![Workspace checklist showing three setup tasks](kite-onboarding/checklist.png)

The app remembers the checklist, deferral or completion and the selected source in `onboarding.json`. It reads provider readiness from the current settings. Restarting partway through setup opens the checklist.

## Verification

From `rust`, run the following in PowerShell on Windows. The desktop test uses a disposable profile with mock credentials and leaves real audio devices closed. Rust tests exercise signal and silence through the mixer and meter.

```powershell
cargo test --workspace --locked
cargo build --locked -p meeting-copilot -p copilot-mock
python e2e/hidden_desktop_onboarding.py target/debug/meeting-copilot.exe target/debug/copilot-mock.exe
```

To reproduce the native screenshots, use the debug build in the same directory.

```powershell
$env:COPILOT_SHOT_THEME = 'dark'
foreach ($name in 'sample', 'assistant', 'audio', 'checklist') {
    $id = 'ONBOARD-' + $name.ToUpperInvariant()
    .\target\debug\meeting-copilot.exe --shot $id --out "../docs/kite-onboarding/$name.png" | Out-Host
}
```
