# 34 · Recording health across windows

A user looking at any meeting surface should understand what is being captured, whether transcription is delayed and whether action is needed.

## Acceptance

- [x] **HEALTH-01** Use one health model for the main window, live recorder, floating microphone, overlay and tray text. Keep the existing elapsed clock and independent live waveforms.
- [x] **HEALTH-02** Pair clear labels with accessible theme colors. Use green for healthy capture, yellow for delayed transcription, orange for input interruption, red for failure and muted neutral for pause. Do not label a stopped provider as paused.
- [x] **HEALTH-03** Prioritize failure and input loss above delay. Preserve explicit saving, saved and save failure states. A recovered input clears its warning without erasing the event.
- [x] **HEALTH-04** Show safe status only on compact surfaces. Do not expose private notes, transcript content, device identifiers or raw provider errors.

## Visual reference

These Windows captures use the GPUI renderer with a disposable profile, synthetic inputs and a loopback transcription server. The labels remain visible when a meter is quiet. The compact grip and border carry the same color as the expanded label.

| State | Expanded microphone | What to expect |
| --- | --- | --- |
| Listening | ![Green Listening label with two active meters](recording-health/listening.png) | Both inputs can move independently. |
| Delayed | ![Yellow Transcript delayed label](recording-health/delayed.png) | Playback continues while the provider responds. |
| Interrupted | ![Orange Check audio label with a quiet mic and active output](recording-health/interrupted.png) | The remaining input keeps working. |
| Paused | ![Muted Paused label and Resume action](recording-health/paused.png) | Resume the same session or end it. |
| Stopped | ![Red Stopped label with guidance to open the meeting](recording-health/stopped.png) | A provider failure stops capture. Review the issue before resuming. |

## Verification

Check delay, loss, recovery, pause, provider failure, stop and save. Inspect compact and expanded controls in both appearances. Keep automated status checks separate from physical audio and screen-sharing tests.

## Evidence

| ID | Owner | State | Build | Environment | Result |
| --- | --- | --- | --- | --- | --- |
| HEALTH-01–04 | Codex | Verified | [6dd1989 and de78c41](readiness-evidence.md) | Windows and macOS, development | [State tests](../../rust/crates/app/src/listening.rs) covered competing issues, pause, failure and save. The [Windows listening suite](../../rust/e2e/hidden_desktop_listening.py) passed 28/28. Rendered Windows controls were inspected with synthetic inputs, including stopped transcription and the End session action. The [recorder checks](../../rust/e2e/recorder_live.py) replayed loss and recovery on Windows and macOS. |

The [installed-device round](../../rust/TESTING.md#before-the-hardware-round) remains open for release sign-off.
