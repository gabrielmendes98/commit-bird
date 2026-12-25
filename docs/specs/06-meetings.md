# MEET · Meeting capture and reliability

[Technical launch plan](README.md) · [Source checklist](https://github.com/gabrielmendes98/commit-bird/blob/e258e97d459749e544767d5dea5bb64b401bef4c/TODO.md#L73-L78)

## Starting point

The desktop already offers listening, independent audio meters, Interview mode and meeting recovery. Verify these on each supported platform with working devices. Keep synthetic results separate from real capture and receiver observations.

Start regression checks now. Use D1 to select device and provider combinations. Agree on latency and resource budgets in D7 before evaluating performance. Use consenting participants and disposable meeting content.

## Acceptance criteria

- [ ] **MEET-01 · Independent capture** — Test headset, speakers and mic in system-only, mic-only and combined modes. Run the four input cases below in Quick check, Device check, the meeting window and floating overlay. Only included audio enters the transcript. Preflight creates no meeting.
- [ ] **MEET-02 · Permissions** — Deny and restore microphone and system capture independently. Identify the unavailable source, offer the correct recovery action, retry without restarting the app where supported and verify that failed startup leaves no active capture.
- [ ] **MEET-03 · Changing conditions** — Test silence, overlapping voices, hot-plug, unplug and default-device changes. Identify lost audio, explain which source is active and recover without duplicate audio, runaway meters or a second recording.
- [ ] **MEET-04 · Long sessions** — Run a long call with pause, resume, sleep, wake and network loss. Document any gap. Verify one recoverable session in the original profile, the intended project for any tickets and a usable final recap. Paused speech must not enter the recording.
- [ ] **MEET-05 · Performance** — Measure start to first transcript, question to first and final answer, CPU and memory during idle, active capture and a long call. Record hardware, duration and sample count. Compare to the agreed budgets and investigate regressions.
- [ ] **MEET-06 · Providers and languages** — Test supported combinations of OpenAI, Groq, Cursor, Codex CLI and local Mac speech in their actual roles. Check selected input and output languages, missing keys or tools, unavailable models, quota, timeout, cancellation and retry.
- [ ] **MEET-07 · Start Interview** — Start with a different saved mode and audio source. Confirm Interview, system audio only, auto-answer and Stealth after successful startup. Pause and resume retain the session. Ending restores prior preferences and leaves Stealth under user control. After a failed start, show the recovery action and apply the [permission checks](17-permission-onboarding.md).
- [ ] **MEET-08 · Receiver verification** — For every advertised sharing client, inspect display, window and tab sharing from a second device. Record what is visible while answering, moving and hiding the overlay. Publish limitations for each combination.
- [ ] **MEET-09 · Desktop controls** — Test each overlay layout, close and reopen, shortcuts and conflicts, full and region capture, clipboard, tray or menu bar, single instance, fullscreen, scaling and multiple monitors. Check keyboard focus, contrast and release of the pointer after resizing.

## How to verify

Use a headset and distinct spoken phrases to separate the inputs. In combined mode, an idle meter should settle to its baseline. Repeat each row with one input disabled and verify the disabled source stays out of the recording.

| Input during the sample | Microphone meter | System meter |
| --- | --- | --- |
| Silence | Idle | Idle |
| Speak with playback stopped | Responds | Idle |
| Play speech with the mic quiet | Idle | Responds |
| Speak over playback | Responds to voice | Responds to playback |

Run the [desktop checks](../../rust/TESTING.md) with Windows cases `audio`, `listener`, `interview`, `home`, `layout` and `recovery`, then repeat on installed Windows and Mac builds. Record device names, source, provider, observed failure and recovery. Use the [screen-sharing matrix](../stealth-compatibility.md) for receiver results.

## Implementation references

[Audio readiness](../commit-bird-audio.md) · [Capture](../../rust/crates/platform/src/audio.rs) · [Live session](../../rust/crates/ai/src/live.rs) · [Interview checks](../../rust/e2e/hidden_desktop_interview.py) · [Mac smoke test](../../rust/e2e/macos_desktop.py)

## Evidence

[Desktop implementation and verification](delivery-evidence.md) separates automated results from outstanding device and service checks.

Record the item ID, build or commit, environment, observed result and a link to the test or redacted report.
