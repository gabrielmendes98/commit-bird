# Audio readiness and recovery

**Start listening** uses the audio devices on this PC. **Quick check** and **Device check** are optional. Opening either panel lists devices. Only **Test audio** or **Start listening** starts capture. Listening uses your selected microphone, system audio, or both. No bot joins the call.

## Start from the floating microphone

While Commit Bird is running and unlocked, look for the microphone at the edge of the screen. Click or right-click it, check the workspace, choose **Mic**, **System** or **Both**, and select **Start listening**. This works without a detected call. **Set up transcription** takes you to Settings if a service is missing.

Drag the small grip to move the microphone to either side of a display. The **×** button, Escape and clicking another window collapse the controls. During a meeting, click the microphone for **Open recorder**, **Pause**, **Resume** or **Stop listening**. Pausing keeps the same meeting. The square button on the narrow strip stops it. The microphone disappears in Stealth and returns when you leave it.

## Detect meetings

Commit Bird checks for an ongoing call when you open it, after waking the computer and while it runs, including in the tray. On Windows and macOS 14.2 or later, **Settings → Meeting and overlay → Detect meetings** is on by default. Turn it off and save to stop checking.

When Commit Bird sees sustained call activity, a **Possible call** card appears at the edge of the display. The workspace shows the same offer and the tray icon gets a blue dot. The card leaves the foreground app focused. Check the audio source, let everyone know and choose **Start listening**. If you need a transcription service, **Set up transcription** opens its settings. **Not now** dismisses the suggestion for the current call. A different client or a break in activity can bring it back.

Detection checks which supported apps have active audio streams. For a browser with active input and output, Commit Bird also checks local accessibility controls for a recognized button such as **Leave call**. The Google Meet preview can open both audio streams before you join. It should stay quiet until the call controls appear.

On macOS, confirming a browser call needs existing Accessibility access for Commit Bird. The detector never asks for access in the background. If the controls are unavailable, in a hidden tab or in an unsupported language, use **Start listening** from the microphone or Meeting screen. Detection does not request microphone samples, read window titles or URLs, join a meeting, contact a service or save a call history. It never starts, resumes or ends a recording.

## Meeting recorder

**Start listening** on a call suggestion opens the recorder beside your call once the input is ready. If you started from the regular Meeting screen, choose **Open meeting recorder** in the Meeting or Transcript toolbar. The small window button inside the recorder switches to compact controls. On a saved recap, use **More → Open in recorder** to return to your thoughts and folder. Expand to return. Closing the window keeps listening active. **Stop listening** ends capture and opens Summary when a note was saved. If an edit cannot be saved, audio pauses while you fix the edit or discard the draft.

- Choose **Edit** to set a title or **Add to folder** to file the note locally. Leave the title empty for automatic naming. Search Saved meetings for `folder:Roadmap` to find a folder called Roadmap.
- **My thoughts** saves to the local meeting record. Private text stays outside the summary, questions and standard copies. **Transcript** searches locally. **Translate** sends confirmed speech to your configured assistant only after you select a language. Turn translation off in the same menu.
- Use **What did I miss?** for a catch-up, type a question or enter `/` for actions and decisions. The assistant sees up to the latest 16,000 characters of confirmed speech.
- **Share** copies a summary or Markdown with the original transcript. A local link works by pasting it into Saved meetings in the same profile. Nothing is published. The **More** menu opens settings, copies content-free diagnostics or takes you to the full meeting for review.

## Detection limits

Zoom, Teams, Webex and FaceTime need microphone activity. Chat apps such as Slack and Discord also need active output. Browser calls such as Google Meet appear under the browser name. Muting, joining without a microphone or using an unrecognized client can prevent detection.

In **Settings → Meeting and overlay**, look under **Suggestions** for the latest local observation. A browser with active audio still needs a recognized in-call control. A preview stays quiet. On Mac, check Accessibility access for Commit Bird if browser controls are unavailable.

**Snooze 1 hour** withdraws suggestions immediately for up to an hour in this app run. **Resume now** waits for fresh confirmation. Neither action changes an active recording. For a persistent exception, open **Excluded apps → Choose apps**, check the ones to ignore and save settings. A browser exception applies to all its sites and windows. Uncheck it and save to include it again.

## Device diagnostics

In **Settings → Diagnostics**, choose **Run local check**. Availability means the selected endpoint is listed. A configured assistant or transcription provider can still need network access or account credit. This check never opens a recording or contacts a provider.

- **Test mouse** captures Back, Forward and a secondary click inside Settings. Press Escape to finish. Stop early to leave the result incomplete.
- **Test headset** uses microphone and output levels locally for up to three minutes. First select a removable mic and a separate playback device under **Meeting and overlay → Audio checks → Device check**. Play a clip continuously and speak until prompted. Disconnect the mic, wait for the 12-second countdown, then reconnect the same device and speak again. Leaving Diagnostics cancels the test. No audio or meeting is saved.
- **Preview report** shows the fields that **Save report** writes locally. You control whether to share the file. See [troubleshooting](troubleshooting.md).

## Quick check

Open **Settings → Meeting and overlay → Audio checks → Quick check**. Enable both inputs to check both sides of a call. Select the microphone you speak into and the output where the call plays. Choose **Test audio**, then speak and play a sound on that output.

![Quick check shows a silent microphone and active system sound](commit-bird-audio/quick.png)

Each device has its own meter. With both selected, the left side of Commit Bird follows the microphone and the right side follows system sound. The compact meter in the meeting header and floating overlay uses the same order. With one input selected, Commit Bird mirrors just that one signal. Reduced motion keeps the waves still and the status labels continue to update.

The local test runs for up to 12 seconds. It has no transcription connection and saves no recording. **Stop test**, changing an input, closing the check or starting a meeting ends the test. The results describe the selected inputs during the check.

## Device check

Under **Audio checks**, select **Device check** for a larger view of both level meters, source selection and the configured transcription and assistant providers. Use the device menus to refresh the list or select **Windows default**. The Windows default is resolved when the input opens.

If Windows reports a thread mode conflict while opening a default input, Commit Bird retries once using that device directly. A recovered stream stays on that device until you reopen it or choose another one. Other inputs keep running. Choosing a device by name always uses that device.

![Device check with source choices and a separate meter for each input](commit-bird-audio/prep.png)

Selections apply to this meeting, including pause and resume. Ending the meeting restores the saved source and default devices. Use **Settings → Transcription** to change the default source.

## Tray companion

Select **Move to the system tray when listening starts** in Device check or **Move to system tray** during a meeting. Click the Commit Bird icon in the Windows notification area to check levels, pause, resume, end the meeting or reopen the workspace. The green dot means listening and amber means paused. Right-click the icon for the menu.

Closing an idle window quits the app. During an active or paused meeting, closing offers to keep the meeting in the tray, cancel or end and quit. Ending waits for the last words and saves the transcript before exiting.

## Smart monitor

When listening, open **Audio** in the meeting header to see the live meters. Monitoring reuses the capture streams that feed transcription. It never starts a second test.

![A microphone warning appears above the conversation while the system signal continues](commit-bird-audio/monitor.png)

| What appears | What to check |
| --- | --- |
| Silent | No sound has registered since the input opened. Speak or play sound on the selected device, then check mute and routing. |
| Quiet | This input picked up sound earlier. An ordinary pause leaves the conversation alone. |
| No frames | The device has stopped delivering samples for at least three seconds. Check the connection or choose another device. |
| Offline | Windows reported an input failure. Reconnect or replace the device. |

A silent source gets a two-second grace period in a local test and twelve seconds in a live meeting. Dismiss a warning to keep working. A recovered signal clears the warning automatically. A new failure can raise another warning.

![Repair a disconnected mic or stay on system audio without ending the meeting](commit-bird-audio/repair.png)

Choose **Check mic** or **Check output** to reconnect, change devices, or continue on the working input. Switching one device keeps the other stream and the meeting timeline open. If a replacement cannot open, the previous selection stays in place. Choose **Enable** to restore a disabled input.

## Repeated or missing speech

Check the input meters independently with headphones. If one voice reaches both inputs, test with a single source. [Live recognition](../rust/crates/ai/src/live.rs) submits each clip without the previous transcript as a prompt. It preserves genuine repetitions. For missing text or a provider warning see [troubleshooting](troubleshooting.md#the-transcript-is-empty).

When a disconnected device returns, **Reconnect** targets its original endpoint ID. A different headset with the same name requires a manual selection. Check the interruption list for the duration after recovery. A newly connected device alone never starts a session.

The live status uses green for capture, yellow for **Transcript delayed**, orange for **Check audio**, red for **Stopped** or **Save failed**, and a muted label for **Paused**. The compact microphone shows the status color on its grip and border. Open it for the full label. If a device and transcription both need attention, restore the device first.

## Verification

These screenshots use the native app’s offline fixtures with example signals and devices. From the `rust` directory, run `target/debug/commit-bird.exe --shot AUDIO-QUICK --out quick.png`. The other IDs are `AUDIO-PREP`, `AUDIO-MONITOR` and `AUDIO-REPAIR`. Add `--size 940x620` to check the compact window.

Run `python e2e/hidden_desktop_audio.py target/debug/commit-bird.exe target/debug/commit-bird-mock.exe` on Windows to exercise the controls without opening audio streams. Rust tests cover separate capture callbacks, device replacement, the mixer timeline, warning states and waveform rendering.

For a hardware check, use headphones to limit acoustic bleed. With both inputs enabled, speak with playback paused, then mute the microphone and play a sound. Only the corresponding half should move. Try both together and then silence. During a test meeting, disconnect the microphone, confirm the output continues, then reconnect the microphone without losing the transcript.
