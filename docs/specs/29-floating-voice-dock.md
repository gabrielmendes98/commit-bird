# 29 · Floating voice dock

Start a transcript from the edge of a display, even with the main window minimized. Keep the same session available in the [recorder](26-meeting-recorder.md), workspace, overlay and tray.

## Reference and decision

Skydive on Windows showed a narrow marker at the right edge. Hovering revealed a microphone above a separate round record control and a shortcut hint for typing by voice. The local installation was showing a setup tip. Windows attributed the attempted context click to the app underneath, so the exact menu on this machine remains unverified. No recording was started.

Wispr documents [click to dictate](https://docs.wisprflow.ai/articles/6391241694-use-flow-hands-free) and a separate button for [meeting recording](https://docs.wisprflow.ai/articles/9238501024-recording-a-meeting-with-notetaker-beta). Its documented right-click options include [Microphone](https://docs.wisprflow.ai/articles/8884408990), [Transcript history and Paste last transcript](https://docs.wisprflow.ai/articles/7336156466-use-flow-with-remote-desktops-citrix-rdp-vdi) and [Hide for 1 hour](https://docs.wisprflow.ai/articles/1790396454-move-and-dock-the-flow-bar-on-desktop).

Commit Bird keeps the microphone visible. Both primary and secondary clicks open [meeting controls](../commit-bird-audio.md#start-from-the-floating-microphone). Only an explicit Start listening or Resume can open audio. There is no typing into another app, clipboard access or automatic recording.

## Acceptance

- [x] **DOCK-01** Show one small, always-on-top microphone as soon as the unlocked app is ready. Preserve foreground focus. Keep it through minimize, call detection, recorder close, compact mode, pause, stop and return from the tray. Never require an invitation or ticket.
- [x] **DOCK-02** Open toward the screen interior. Show workspace, current source, Mic / System / Both choices, saved meetings, settings and an explicit start. Route missing transcription setup to Settings. Prevent competing starts while busy, in a room, during a sound check or while another listener is active.
- [x] **DOCK-03** On a successful start open the recorder. Show live input levels from the current capture only. Offer elapsed time, Open recorder, Pause or Resume, and Stop listening. Preserve the same note through pauses, other controls and reopening. Ignore stale clicks. Return to idle after stop.
- [ ] **DOCK-04** Collapse on Escape, outside focus loss or the close control without ending a session. Drag by the grip and snap inside the nearer left or right work-area edge. Remember the position locally and recover after a display change. Respect Windows scale, Mac points, negative monitor origins, appearance and reduced motion.
- [ ] **DOCK-05** Hide at profile, access and stealth boundaries. Apply screen-share protection before showing and exclude the dock from the app's own screenshot path. Keep private notes and transcript text out of the dock. Quit removes it.

## Verification

Use synthetic input in a disposable profile. Exercise the idle control, setup, source selection, start, external pause, resume, compact and reopen, stop, saved summary and stealth. Check that the same checkpoint survives and no duplicate session starts. Check display geometry at different scales. Separately verify physical microphones, system playback, multi-monitor dragging, foreground focus, screen sharing and sleep/wake on Windows and macOS.

## Evidence

The [current validation](recorder-evidence.md#current-validation) adds checks on the second Windows display and native screen-capture protection. The [device checklist](recorder-evidence.md#device-checks) covers remaining physical display and screen-sharing observations.

| ID | Owner | State | Build | Environment | Result |
| --- | --- | --- | --- | --- | --- |
| DOCK-01–03 | Codex | Verified | Local changes on `0c594cd` | Windows, synthetic capture | [Recorder replay](../../rust/e2e/hidden_desktop_meeting_recorder.py) passed 68/68, including setup, all three audio routes, menu bounds, pause and resume, a failed draft save, reopening and a single saved meeting. [Tray and quit](../../rust/e2e/hidden_desktop_listener.py) passed 26/26. |
| DOCK-04 | Codex | In progress | 77e8dbc | Windows and Mac | Windows verified both clicks, Escape, focus loss, drag and restart. Native Mac packages verified opening, expanding and collapsing the dock. Physical display changes remain open. |
| DOCK-05 | Codex | In progress | Same build | Windows | Verified Stealth and quit. [Access checks](../../rust/e2e/hidden_desktop_permissions.py) passed 37/37. Revocation removes the dock. Restoring access shows the paused session without restarting capture. Check the receiver’s view of screen sharing and profile changes on installed builds. |

The [audio readiness](../../rust/e2e/hidden_desktop_audio.py) and [listening recovery](../../rust/e2e/hidden_desktop_listening.py) suites passed 15/15 and 28/28 respectively. The five Windows suites passed 174/174 checks on the final build, excluding repeat runs.

The initial Windows development executable had SHA-256 `0f00c165a2916f12ee599a841aa250b6f51ef3c737602dd0eaba5bed09e45989`. The app test run passed 405 cases, with 3 opt-in tests ignored and 33 unrelated pull request tests filtered out. The [subsequent Mac packages](recorder-evidence.md#mac-packages) passed launch, expansion, collapse, Stealth, restoration and quit checks. The [full Windows suite](https://github.com/gabrielmendes98/commit-bird/actions/runs/52980366937/job/164037770992) also passed with the dock present.
