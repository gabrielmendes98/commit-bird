# LISTEN · Listening intelligence

[Technical launch plan](README.md#meeting-experience) · [Launch checklist](../../TODO.md#improve-the-meeting-experience) · P0 · Phase 1

## Starting point

Show which inputs are available and whether words are arriving. Build on [independent capture and recovery](06-meetings.md) and the existing tray, overlay and meeting controls. Start with the current speech pipeline. Keep recording user-initiated. This feature adds no meeting bot, automatic recording or background audio upload.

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

- [ ] **LISTEN-01 · User control** — Display the selected sources and consent reminder before starting. Device tests, opening an overlay, reminders and silence never start or end a call. Closing a panel leaves the recording indicator accessible. Reopening returns to the same session and reading position.
- [ ] **LISTEN-02 · Input loss** — Treat disabled, quiet, unavailable and active inputs separately. On a confirmed disconnect, name the lost input and what still works. Retry only that source while the healthy input continues where supported. If the platform must stop both, show that outcome and its gap. Respect [permission revocation](17-permission-onboarding.md) before any retry.
- [ ] **LISTEN-03 · Timeline** — Insert one accessible marker per interruption with source, start time and open or recovered state. Close it with elapsed duration when recovery succeeds or capture ends. Repeated device notifications must not multiply markers. Separate intentional pauses, input gaps and service delays. Exclude event text from speech, search results and AI prompts.
- [ ] **LISTEN-04 · Recognition delay** — Use outstanding speech work and the documented provider timeout or latency budget to detect delay. Silence, a disabled input and intentional clip recording are distinct. Keep the last confirmed line visible. A delayed success inserts its words once without reporting a permanent gap.
- [ ] **LISTEN-05 · Provider failure** — State whether capture continues or stopped. Preserve confirmed text and mark any unrecoverable interval. Offer an explicit retry when permitted. Never claim that unsaved audio can be recovered or upload a backlog without consent.
- [ ] **LISTEN-06 · Pause and end** — Pause excludes sound across all inputs. Resume continues the same meeting. End stops new input immediately, resolves pending pre-stop speech once and distinguishes Saving, Transcript saved and Recap ready. A write failure offers recovery. A recap failure allows retry without starting a new recording.
- [ ] **LISTEN-07 · Consistency** — The meeting, transcript, overlay and tray or menu bar agree on capture state and elapsed time. Repeated Retry, End or late callbacks after switching meetings cannot create a second stream, change another meeting or restart a stopped input.

## How to verify

Run the [four input cases](06-meetings.md#how-to-verify) on installed Windows and macOS builds with consenting participants. Unplug one device for eight seconds while the other receives speech. Inspect status, marker duration and transcript continuity. Repeat with silence, revoked permission, a delayed response, network loss, a unique phrase during pause and a failed save. Separate physical-device observations from simulated failures. Use the agreed D7 latency budget for performance claims.

## Implementation references

[Audio controls](../../rust/crates/app/src/ui/audio/screen.rs) · [Speech pipeline](../../rust/crates/ai/src/live.rs) · [Controller](../../rust/crates/app/src/controller.rs) · [Audio checks](../../rust/e2e/hidden_desktop_audio.py) · [Listener checks](../../rust/e2e/hidden_desktop_listener.py)

## Evidence

Record the device, selected inputs, provider, fault time, visible status, recovered words and any gap using the [tracker format](README.md#how-to-track-work).
