# 25 · Meeting invitation and compact controls

A person joins a Google Meet in a browser while Commit Bird is in the background. They should be able to start a transcript without finding the workspace and keep the call in view.

## Evidence and scope

The local Wispr Flow inspection found a separate Meeting Recorder window and a slim edge control with a level and stop button. The meeting was already underway. The following invitation is a Commit Bird design based on [LISTEN](20-listening-intelligence.md). No private meeting material is part of this spec.

## Acceptance

- [ ] **INVITE-01** Offer one quiet card on the current display for a confirmed local call. Keep the foreground app focused. Show the detected client, selected input, workspace and permission reminder. Browser activity identifies a browser. Never infer a meeting title, URL or participant list.
- [ ] **INVITE-02** Start listening validates the current signal and uses the existing capture path. Open [Recorder](26-meeting-recorder.md) after success. Setup takes an unconfigured user to transcription settings. Not now dismisses the same call across the workspace and card. Do not start on detection, on setup or after dismissal.
- [ ] **INVITE-03** Preserve the detection preference, rearm delay and access, busy, room and stealth exclusions. Apply screen protection before displaying content. Closing the recorder leaves capture running. Allow reopening from the live workspace.
- [ ] **INVITE-04** Compact mode shows actual input activity, expand and stop. The controls share one capture session. Stop ends once and returns to the saved recap. Keep the existing overlay and tray controls usable.
- [x] **INVITE-05** Keep the browser lobby quiet even when Chrome opens both audio streams. Confirm a recognized in-call control on two observations before offering to listen. If it disappears, withdraw the suggestion. Preserve a prior dismissal during continuing audio. Keep manual start available.

## Verification

Replay simulated client activity, gaps, dismissal, failed setup, double start and stop. On Windows and macOS 14.2+ check focus, monitor edges, scale, sleep and screen sharing during a disposable real call. Record physical checks separately from replay.

Stay on the Google Meet preview for at least 30 seconds with camera off and microphone enabled. Verify no card, workspace prompt or recording. Join without inviting anyone. Check for one suggestion after the Leave call button appears. Mute, then leave. On Mac, check the fallback with Accessibility unavailable. No background permission prompt should open. Manual start must still work.

## Evidence

The [private Google Meet regression](recorder-evidence.md#browser-confirmation) passed on Windows in Portuguese. The native detector recognized **Sair da chamada** after joining. The 22 Windows desktop checks with simulated activity also passed. The Mac packages on Apple silicon macOS 15 and 26 and Intel macOS 26 passed the preview, join and exit replay independently of macOS Accessibility consent.

| ID | Owner | State | Commit or build | Environment | Result or blocker | Report |
| --- | --- | --- | --- | --- | --- | --- |
| INVITE-01–04 | Codex | In progress | ff60127 | Chrome on Windows, simulated activity on Mac | A real call signal relayed to an isolated Windows app offered one invitation without recording. Focus, placement, sleep and wake still require direct checks. | [Recorder verification](recorder-evidence.md) |
| INVITE-05 | Codex | Verified on Windows | ff60127 | Chrome, private solo Meet | The lobby stayed quiet. The card followed joining and did not start capture. A physical Mac browser call remains unverified. | [Browser confirmation](recorder-evidence.md#browser-confirmation) |
