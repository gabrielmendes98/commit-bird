# LISTEN · Listening intelligence

[Technical launch plan](README.md#meeting-experience) · [Launch checklist](../../TODO.md#improve-the-meeting-experience) · P0 · Phase 1

## Starting point

Show which inputs are available and whether words are arriving. Build on [independent capture and recovery](06-meetings.md) and the existing tray, overlay and meeting controls. Start with the current speech pipeline. Keep recording user-initiated. This feature adds no meeting bot, automatic recording or background audio upload.

## Local meeting detection

For browsers, require input, output and a recognized in-call button exposed through local accessibility APIs. Treat browser audio alone as unconfirmed for as long as it lasts. A hidden tab can keep an earlier dismissal alive while audio continues. It cannot generate a new invitation or carry a preview over into the two confirmation samples. [Spec 25](25-meeting-invitation.md) covers a real Google Meet lobby.

[Detect meetings](../commit-bird-audio.md#detect-meetings) offers an optional [quiet meeting invitation](25-meeting-invitation.md) and workspace prompt on Windows and macOS 14.2+. Check existing audio sessions at startup and after wake, then poll on a worker every four seconds. Confirm a candidate after two seconds. A missing signal hides the prompt. Retain a dismissal or completed start across short gaps, then rearm after twelve seconds without a match. No prompt while recording, paused, in a voice room, using a meeting agent, in stealth or blocked on access. Keep activity in memory and never expose a call hint through the shared overlay.

[Platform classification](../../rust/crates/platform/src/meeting.rs), [prompt lifecycle](../../rust/crates/app/src/call_detection.rs) and [Windows desktop regression](../../rust/e2e/hidden_desktop_detection.py) cover this behavior. The desktop regression uses simulated activity and synthetic audio. For a real-device check, join a supported call before launch and again after launch. Confirm the selected source and lack of capture before clicking, dismiss once, end the call and repeat with a non-default headset. Check a video-only tab, a muted call, a disconnected device, sleep and wake, and a saved opt-out.

## State model

Track each selected input independently from the transcription service. Measure elapsed time from the same meeting clock used by [transcript turns](21-speech-and-speakers.md). A zero meter alone cannot establish a disconnection. Only report missing speech as possible when the contents of a gap are unknown.

| Observation | Example message | Available action |
| --- | --- | --- |
| Input healthy, no speech yet | Listening for speech | Check audio |
| Output device disconnected, mic available | System audio lost. Mic still active. | Retry system audio |
| Capture active, speech request overdue | Audio active. Transcript delayed. | Read the last confirmed line |
| Speech provider failed | Transcription stopped | Review status and retry |
| User paused capture | Paused at 18:42 | Resume or End |
| Transcript write succeeded, recap pending | Transcript saved. Preparing recap. | Open transcript |

## Acceptance criteria

- [x] **LISTEN-01 · User control** — Display the selected sources and consent reminder before starting. Device tests, opening an overlay, reminders and silence never start or end a call. Closing a panel leaves the recording indicator accessible. Reopening returns to the same session and reading position.
- [ ] **LISTEN-02 · Input loss** — Treat disabled, quiet, unavailable and active inputs separately. On a confirmed disconnect, name the lost input and what still works. Retry only that source while the healthy input continues where supported. If the platform must stop both, show that outcome and its gap. Respect [permission revocation](17-permission-onboarding.md) before any retry.
- [x] **LISTEN-03 · Timeline** — Insert one accessible marker per interruption with source, start time and open or recovered state. Close it with elapsed duration when recovery succeeds or capture ends. Repeated device notifications must not multiply markers. Separate intentional pauses, input gaps and service delays. Exclude event text from speech, search results and AI prompts.
- [x] **LISTEN-04 · Recognition delay** — Use outstanding speech work and the documented provider timeout or latency budget to detect delay. Silence, a disabled input and intentional clip recording are distinct. Keep the last confirmed line visible. A delayed success inserts its words once without reporting a permanent gap.
- [x] **LISTEN-05 · Provider failure** — State whether capture continues or stopped. Preserve confirmed text and mark any unrecoverable interval. Offer an explicit retry when permitted. Never claim that unsaved audio can be recovered or upload a backlog without consent.
- [x] **LISTEN-06 · Pause and end** — Pause excludes sound across all inputs. Resume continues the same meeting. End stops new input immediately, resolves pending pre-stop speech once and distinguishes Saving, Transcript saved and Recap ready. A write failure offers recovery. A recap failure allows retry without starting a new recording.
- [ ] **LISTEN-07 · Consistency** — The meeting, transcript, overlay and tray or menu bar agree on capture state and elapsed time. Repeated Retry, End or late callbacks after switching meetings cannot create a second stream, change another meeting or restart a stopped input.

## How to verify

Run the [four input cases](06-meetings.md#how-to-verify) on installed Windows and macOS builds with consenting participants. Unplug one device for eight seconds while the other receives speech. Inspect status, marker duration and transcript continuity. Repeat with silence, revoked permission, a delayed response, network loss, a unique phrase during pause and a failed save. Separate physical-device observations from simulated failures. Use the agreed D7 latency budget for performance claims.

## Implementation references

[Audio controls](../../rust/crates/app/src/ui/audio/screen.rs) · [Speech pipeline](../../rust/crates/ai/src/live.rs) · [Controller](../../rust/crates/app/src/controller.rs) · [Audio checks](../../rust/e2e/hidden_desktop_audio.py) · [Listener checks](../../rust/e2e/hidden_desktop_listener.py)

## Evidence

The [current hardware results](recorder-evidence.md#current-validation) include real Windows loopback switching, failure of a replacement route, retry and a late retry after stop. Use the [route probe](../../rust/TESTING.md#switch-two-real-windows-outputs) to repeat this safely with different devices. A [physical HyperX disconnect](recorder-evidence.md#windows-device-session) verified microphone recovery at the capture layer. LISTEN-02 and LISTEN-07 still need live interruption and clock observations in the app.

| ID | Owner | State | Commit | Environment | Result | Report |
| --- | --- | --- | --- | --- | --- | --- |
| LISTEN-01, 03–06 | Codex | Verified | [b0cdc54](https://github.com/gabrielmendes98/commit-bird/commit/b0cdc54a0a10627b11653a7cbf54f68139f30297) | Windows synthetic capture, local HTTP provider, native Rust tests | Stop, retry, save and event checks | [Windows and Intel Mac](https://github.com/gabrielmendes98/commit-bird/actions/runs/52168629835) · [Apple Silicon](https://github.com/gabrielmendes98/commit-bird/actions/runs/52168626957) |
| LISTEN-01, 03–06 | Codex | Verified | [2cc2043](https://github.com/gabrielmendes98/commit-bird/commit/2cc2043721d6c66384c8235a1ff1ad9ae2457460) | Windows and macOS | Integrated desktop and Rust tests | [Windows and Apple Silicon](https://github.com/gabrielmendes98/commit-bird/actions/runs/52174166374) · [Intel Mac](https://github.com/gabrielmendes98/commit-bird/actions/runs/52174169152) |
| LISTEN-02, 07 | Codex | In progress | ff60127 | Physical Windows capture and synthetic Windows and Mac recorders | A one-second HyperX disconnect recovered. Both desktops recovered from a 12-second simulated loss with one copy of the sentence. Extended hardware and clock checks remain. | [Recorder and device results](recorder-evidence.md#browser-confirmation) |

- The [Windows fault replay](../../rust/e2e/hidden_desktop_listening.py) passed 21 checks. With both inputs selected, two disconnect notifications produced one microphone event lasting about eight seconds. System speech continued. Reconnecting closed the event. A 12-second response arrived once. HTTP 503 stopped capture and kept the confirmed words. Explicit retry followed by End saved the final phrase. Four test phrases made four requests. Retrying a failed recap left capture off.
- Delay starts after 10 seconds of outstanding voiced work, one sixth of the default hosted speech timeout. This local warning never cancels or retries a request. D7 remains open for release performance targets. Clip mode, silence and pauses do not start the delay clock.
- [Permissions](../../rust/e2e/hidden_desktop_permissions.py), [tray](../../rust/e2e/hidden_desktop_listener.py) and [recovery](../../rust/e2e/hidden_desktop_recovery.py) passed 32, 25 and 50 Windows checks respectively. Recovery includes a failed ownership write and explicit retry. Events stay in memory and out of the saved transcript.
- Across 13 Windows desktop suites, 438 checks passed including one isolated rerun. The Home file import initially measured a 127 ms frame under concurrent build load, above the 50 ms threshold. An unchanged isolated run measured 37 ms and passed 72 of 72 checks.
- Windows Defender blocked the local mock GitHub CLI used by 39 workspace tests. Protection stayed enabled. The clean GitHub-hosted Windows run covered those tests.
- The Windows build at [2cc2043](https://github.com/gabrielmendes98/commit-bird/commit/2cc2043721d6c66384c8235a1ff1ad9ae2457460) passed all 465 desktop checks across 14 suites in one run. This included 27 AI answer checks, 58 layout checks and a 45 ms frame during Home file import. The hosted workspace suites passed 1,151 tests on Windows and 1,152 on Apple Silicon. Each skipped the separate service fixture and public avatar tests. Both packaged Mac builds passed 58 desktop checks each.
- After merging the [onboarding update](https://github.com/gabrielmendes98/commit-bird/commit/5dee3cf043e035b90df3ed6e5802188c9873deee), the combined Windows build passed another 112 checks across onboarding (49), live transcript (27), listening (21) and audio (15). The native Mac reports above cover the meeting changes before this setup-only update.
- Mac packaging checks launch the native app and query audio inventory without recording. Both runners reported that the local speech model was unsupported. Verify the four input combinations, physical unplug and reconnect, revoked access and elapsed time in the visible tray or menu bar on installed Windows and Mac builds before closing the device matrix.
