# 34 · Recording health across windows

A user looking at any meeting surface should understand what is being captured, whether transcription is delayed and whether action is needed.

## Acceptance

- [ ] **HEALTH-01** Use one health model for the main window, live recorder, floating microphone, overlay and tray text. Keep the existing elapsed clock and independent live waveforms.
- [ ] **HEALTH-02** Pair clear labels with accessible theme colors. Use green for healthy capture, yellow for delayed transcription, orange for input interruption, red for failure and muted neutral for pause. Do not label a stopped provider as paused.
- [ ] **HEALTH-03** Prioritize failure and input loss above delay. Preserve explicit saving, saved and save failure states. A recovered input clears its warning without erasing the event.
- [ ] **HEALTH-04** Show safe status only on compact surfaces. Do not expose private notes, transcript content, device identifiers or raw provider errors.

## Verification

Check delay, loss, recovery, pause, provider failure, stop and save. Inspect compact and expanded controls in both appearances. Keep automated status checks separate from physical audio and screen-sharing tests.
