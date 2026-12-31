# 25 · Meeting invitation and compact controls

A person joins a Google Meet in a browser while Commit Bird is in the background. They should be able to start a transcript without finding the workspace and keep the call in view.

## Evidence and scope

The local Wispr Flow inspection found a separate Meeting Recorder window and a slim edge control with a level and stop button. The meeting was already underway. The following invitation is a Commit Bird design based on [LISTEN](20-listening-intelligence.md). No private meeting material is part of this spec.

## Acceptance

- [ ] **INVITE-01** Offer one quiet card on the current display for a confirmed local call. Keep the foreground app focused. Show the detected client, selected input, workspace and permission reminder. Browser activity identifies a browser. Never infer a meeting title, URL or participant list.
- [ ] **INVITE-02** Start listening validates the current signal and uses the existing capture path. Open [Recorder](26-meeting-recorder.md) after success. Setup takes an unconfigured user to transcription settings. Not now dismisses the same call across the workspace and card. Do not start on detection, on setup or after dismissal.
- [ ] **INVITE-03** Preserve the detection preference, rearm delay and access, busy, room and stealth exclusions. Apply screen protection before displaying content. Closing the recorder leaves capture running. Allow reopening from the live workspace.
- [ ] **INVITE-04** Compact mode shows actual input activity, expand and stop. The controls share one capture session. Stop ends once and returns to the saved recap. Keep the existing overlay and tray controls usable.

## Verification

Replay simulated client activity, gaps, dismissal, failed setup, double start and stop. On Windows and macOS 14.2+ check focus, monitor edges, scale, sleep and screen sharing during a disposable real call. Record physical checks separately from replay.

## Evidence

The [latest detection run](recorder-evidence.md#current-validation) passed all 22 Windows checks with simulated activity. Keep the [live call checks](recorder-evidence.md#device-checks) open until verified with Google Meet.

| ID | Owner | State | Commit or build | Environment | Result or blocker | Report |
| --- | --- | --- | --- | --- | --- | --- |
| INVITE-01–04 | Codex | In progress | f2e5e28 (Windows), 22be8c9 (Mac) | Simulated activity | The invitation appeared and cleared without starting a recording. Real calls remain open. | [Recorder verification](recorder-evidence.md) |
