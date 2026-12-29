# First meeting setup

Grant required device permissions first. Use **Open privacy settings** and **Check again** if prompted. Setup does not record a meeting. After the permission check a new profile opens with a sample meeting. Existing installations with saved settings, configured credentials or recent meetings go straight to the workspace. Reopen the checklist from **Settings → Meeting and overlay → Meeting setup** when no meeting or conversation is open.

## 1. Try the sample

Ask what the team decided or who owns the follow-up. **View recap** shows a draft based on the same conversation. This example runs locally with prepared answers. It never opens an audio device, calls a provider or creates a meeting in history.

![Sample product sync with a suggested question and answer](commit-bird-onboarding/sample.png)

## 2. Set up a meeting

Choose **Set up my first meeting** to continue.

1. **Assistant** offers Codex CLI, Claude Code and the OpenAI API. A configured account can also offer included answers. For either CLI, check detection and sign in separately. **Continue with transcription only** skips the assistant. Questions and generated notes need one.
2. **Transcription** offers your own OpenAI or Groq key, **On-device** on supported Macs, or **Commit Bird** on a configured beta service. For included transcription, select **Sign in or create account**, finish verification in the browser and choose your [local profile](specs/account-evidence.md). Save your work before restarting. The service has not yet been verified live. Personal keys use Windows Credential Manager or macOS Keychain.
3. **Audio** lets you choose system sound, microphone or both. **Test audio** opens only the selected inputs for up to 12 seconds. Test audio stays in memory and is discarded. Changing sources, leaving the step or choosing **Stop test** ends the check. You can also save a source without testing.
4. **Open Meeting** returns to the empty meeting. Choose **Start listening** to send meeting audio to the selected transcription service.

![Guided assistant setup with Codex detected](commit-bird-onboarding/assistant.png)

![Local audio test before it starts](commit-bird-onboarding/audio.png)

During the test and while listening, the large Commit Bird and compact meters follow the volume of the selected audio mix. When no new samples arrive for 100 ms the meter decays toward silence. The bars are static while idle and when the system requests reduced motion.

## 3. Finish later

Choose **Set up later** from the sample or a guided step to open the workspace checklist. Complete the three items in any order. Choose **Set up later** there to use the workspace immediately. The **Meeting setup** button in the empty meeting reopens it.

![Workspace checklist showing three setup tasks](commit-bird-onboarding/checklist.png)

The app remembers the checklist, deferral or completion and the selected source in `onboarding.json`. It reads provider readiness from the current settings. Restarting partway through setup opens the checklist.

For missing permissions, silent audio, account access and a local support report, see [Troubleshooting](troubleshooting.md).

## Verification

From `rust`, run the following in PowerShell on Windows. The desktop test uses a disposable profile with mock credentials and leaves real audio devices closed. Rust tests exercise signal and silence through the mixer and meter.

```powershell
cargo test --workspace --locked
cargo build --locked -p commit-bird -p commit-bird-mock
python e2e/hidden_desktop_onboarding.py target/debug/commit-bird.exe target/debug/commit-bird-mock.exe
```

To reproduce the native screenshots, use the debug build in the same directory.

```powershell
$env:COMMIT_BIRD_SHOT_THEME = 'dark'
foreach ($name in 'sample', 'assistant', 'audio', 'checklist') {
    $id = 'ONBOARD-' + $name.ToUpperInvariant()
    .\target\debug\commit-bird.exe --shot $id --out "../docs/commit-bird-onboarding/$name.png" | Out-Host
}
```
