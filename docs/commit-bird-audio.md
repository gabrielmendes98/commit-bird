# Audio readiness and recovery

**Start listening** uses the audio devices on this PC. **Quick check** and **Device check** are optional. Opening either panel lists devices. Only **Test audio** or **Start listening** starts capture. Listening uses your selected microphone, system audio, or both. No bot joins the call.

## Detect meetings

Commit Bird checks for an ongoing call when you open it, after waking the computer and while it runs, including in the tray. On Windows and macOS 14.2 or later, **Settings → Meeting and overlay → Detect meetings** is on by default. Turn it off and save to stop checking.

When Commit Bird sees sustained call activity, a **Possible call** banner appears in the workspace and the tray icon gets a blue dot. The app stays in the background if you are using another window. Check the audio source, let everyone know and choose **Start listening**. If you need a transcription service, **Set up transcription** opens its settings. **Not now** dismisses the suggestion for the current call. A different client or a break in activity can bring it back.

Detection checks which supported apps have active audio streams. It does not request microphone samples, read window titles, join a meeting, contact a service or save a call history. It never starts, resumes or ends a recording. Your normal [audio checks](#quick-check) and manual controls still work.

The detector looks for microphone activity from Zoom, Teams, Webex and FaceTime. Browsers and chat apps such as Slack and Discord also need active output. Browser calls such as Google Meet appear under the browser name. A microphone test or unrelated tabs can resemble a call. Muting, joining without a microphone or using an unrecognized client can prevent detection.

## Quick check

In **Meeting**, select **Quick check**. Enable both inputs to check both sides of a call. Select the microphone you speak into and the output where the call plays. Choose **Test audio**, then speak and play a sound on that output.

![Quick check shows a silent microphone and active system sound](commit-bird-audio/quick.png)

Each device has its own meter. With both selected, the left side of Commit Bird follows the microphone and the right side follows system sound. The compact meter in the meeting header and floating overlay uses the same order. With one input selected, Commit Bird mirrors just that one signal. Reduced motion keeps the waves still and the status labels continue to update.

The local test runs for up to 12 seconds. It has no transcription connection and saves no recording. **Stop test**, changing an input, closing the check or starting a meeting ends the test. The results describe the selected inputs during the check.

## Device check

Select **Device check** for a larger view of both level meters, source selection and the configured transcription and assistant providers. Use the device menus to refresh the list or select **Windows default**. The Windows default is resolved when the input opens.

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

## Verification

These screenshots use the native app’s offline fixtures with example signals and devices. From the `rust` directory, run `target/debug/commit-bird.exe --shot AUDIO-QUICK --out quick.png`. The other IDs are `AUDIO-PREP`, `AUDIO-MONITOR` and `AUDIO-REPAIR`. Add `--size 940x620` to check the compact window.

Run `python e2e/hidden_desktop_audio.py target/debug/commit-bird.exe target/debug/commit-bird-mock.exe` on Windows to exercise the controls without opening audio streams. Rust tests cover separate capture callbacks, device replacement, the mixer timeline, warning states and waveform rendering.

For a hardware check, use headphones to limit acoustic bleed. With both inputs enabled, speak with playback paused, then mute the microphone and play a sound. Only the corresponding half should move. Try both together and then silence. During a test meeting, disconnect the microphone, confirm the output continues, then reconnect the microphone without losing the transcript.
