# Meeting recorder verification

## Current validation

The [combined Windows and macOS validation](https://github.com/gabrielmendes98/commit-bird/actions/runs/53004257362) passed on `ff60127` after retrying unavailable Mac runners. The [browser confirmation regression](#browser-confirmation) supersedes the pre-join result on `5bdb801`. The [Windows device session](#windows-device-session) records the limits of the physical checks separately from the automated suites.

The Windows debug executable from [77e8dbc](https://github.com/gabrielmendes98/commit-bird/commit/77e8dbc12d39a2ce82f1f7812a8f9aa7e2957ea3) had SHA-256 `210e3bb4738f91192c1cef5464dd4c2559964aa2d88c07bb43320598543bb242`. The focused desktop suites and real Codex rehearsal passed on this build. The additional display and hardware checks were performed earlier in the same verification branch. [Reproduction instructions](../../rust/TESTING.md#recorder-and-audio-verification) separate the mock, signed-in Codex and hardware tests.

| Spec | Observed result on Windows | Test boundary |
| --- | --- | --- |
| [20 · Listening](20-listening-intelligence.md) | Switched system capture from a HyperX Cloud II Wireless to a BM2712GC monitor and back. Each delivered 48 kHz packets. Selecting an absent output preserved the working stream. Retrying reopened it and Stop prevented later retries. OS defaults stayed unchanged. A [separate check](#windows-device-session) covered a physical mic disconnect. | Native audio capture. Packet flow alone does not establish speech quality. |
| [25 · Invitation](25-meeting-invitation.md) | Detection passed 22/22 simulated checks. A [solo Google Meet](#windows-device-session) also exercised detection, dismissal, exit and rejoin. | Native Chrome signal relayed to an isolated desktop. The recorder used synthetic audio. |
| [26 · Recorder](26-meeting-recorder.md) | Live and saved tests covered speech during private edits, a single checkpoint, closing and reopening, failed save, pause, recovery, end and persisted private notes. | Synthetic audio and disposable profiles. |
| [27 · Tools](27-recorder-tools.md) | The signed-in Codex CLI translated a fictional Portuguese meeting into English, preserved the project, date, owner and deliverable, identified the owner and produced a catch-up. Source text survived opt-out and stop. A separate local server verified late replies, denied requests, retry and exclusion of private notes and images. Summary, Markdown and local links passed, including lookup after restart. | Real assistant, synthetic speech, isolated clipboard. No external transcription, personal meeting or public sharing. |
| [28 · Navigation](28-desktop-navigation-and-actions.md) | Layout, archive, card actions and review passed 64/64, 64/64, 13/13 and 38/38. Windows reported a five-button mouse. | Programmatic input. A device count cannot verify physical button mapping. |
| [29 · Dock](29-floating-voice-dock.md) | 30/30 additional Windows checks covered both edges of the second display above the primary, expansion within the work area, collapse and fallback from an unavailable saved display. Windows returned display affinity 0x11 with protection enabled and 0 when disabled. | Isolated desktop using actual display geometry and the native window API. The missing position was seeded. No live display removal or receiver was involved. |

The [final GitHub Actions run](https://github.com/gabrielmendes98/commit-bird/actions/runs/52980366937) passed on `77e8dbc`. [Windows Server 2025](https://github.com/gabrielmendes98/commit-bird/actions/runs/52980366937/job/164037770992) passed **2,497 checks in 41 desktop suites**, 1,183 Rust tests and 32 packaging and integration checks. The site build succeeded on Windows and macOS.

The local Windows suite total was **544/544** across twelve scripts. It includes the four navigation suites above, detection (22), meeting recorder (68), audio (15), listening (28), listener (26), permissions (37), [recorder tools](../../rust/e2e/hidden_desktop_recorder_tools.py) (78) and [overlay and main window](../../rust/e2e/hidden_desktop.py) (91). These overlap the hosted suite. This total excludes superseded runs, the additional display checks and real Codex requests.

Stopping a recording can move the dock in front of the overlay. The original UI test clicked the first topmost window, causing the Cue strip close check to fail on Windows locally and on GitHub. [eabde25](https://github.com/gabrielmendes98/commit-bird/commit/eabde25) excluded other known windows before sending the click. The same executable then passed all 91 main-window checks.

### Mac packages

The first Mac live replay timed out reopening translation options. The macOS 15 package also timed out opening the private editor. Waiting for stable pointer targets alone left both failures reproducible. The [recorder redraw fix](https://github.com/gabrielmendes98/commit-bird/commit/506cd47) requests an AppKit display pass when recorder state changes. The new [macOS 15](https://github.com/gabrielmendes98/commit-bird/actions/runs/52974161316/job/164017161741) and [macOS 26](https://github.com/gabrielmendes98/commit-bird/actions/runs/52974165256/job/164017174403) Apple silicon packages each passed **118/118** checks, including ten additional checks for stable controls. Both hosts reported local speech as unsupported.

The [Intel Mac on eabde25](https://github.com/gabrielmendes98/commit-bird/actions/runs/52977320771/job/164027705886) and [Apple silicon Mac on 77e8dbc](https://github.com/gabrielmendes98/commit-bird/actions/runs/52980366937/job/164037770745) also passed 118/118 checks each on macOS 26. The jobs verified the preview bundle signature and CPU architecture, queried audio inventory without recording and launched the packaged app. Each opened and collapsed the idle microphone without starting a session, edited exactly one saved private note, searched the transcript, copied the original and Markdown without private text, copied a local reference and restored the dock after Stealth. These jobs do not verify a physical headset, native microphone permission, a signed distribution release or the system clipboard.

On a 508 × 621 recorder window, the previous translation opt-out was below the visible language list. The [short-window fix](https://github.com/gabrielmendes98/commit-bird/commit/77e8dbc) puts the opt-out first when translation is active. The live rehearsal checks its position, clicks it and verifies that the source text remains.

The [macOS 26 live rehearsal](https://github.com/gabrielmendes98/commit-bird/actions/runs/52980366937/job/164037771146) passed 44 checks on `77e8dbc`. It started a single synthetic session, kept the private draft in its checkpoint, translated the source, disabled translation, answered a question, copied the clean transcript and saved the summary. The source occurred once. The Markdown export excluded the private marker. The assistant was a local fixture. The same job passed 1,184 Rust tests.

## Earlier checks

The initial Wispr Flow inspection was read-only. The meeting was already running. The [invitation](25-meeting-invitation.md) is a Commit Bird design. The [recorder](26-meeting-recorder.md) and [tools](27-recorder-tools.md) adapt the controls visible during that call. The inspection did not start or stop a recording, send a question, share a note or retain meeting content.

The original Windows test used a development build based on `b59ec43`. The final tested executable had SHA-256 `9741916974F299590D465F9892BDE25A1A877F2DED6B288DAFA84BFA4CA03F93`. This identifies a local build that includes pre-existing work in the checkout. No signed or published package was tested.

## Results

| Test | Passed | Coverage |
| --- | ---: | --- |
| [Recorder desktop](../../rust/e2e/hidden_desktop_meeting_recorder.py) | 41/41 | Synthetic calls, dismissal, setup, explicit start, live and saved reopening, typing while speech arrives, local search, translation, questions, slash actions, stop, stealth, failed edits and clipboard copies |
| [Detection](../../rust/e2e/hidden_desktop_detection.py) | 22/22 | Existing and new activity, preference changes, missing activity, session guards and setup |
| [Review](../../rust/e2e/hidden_desktop_review.py) and [private data](../../rust/e2e/hidden_desktop_projection.py) | 38/38 and 17/17 | Corrections, local notes, recovery, export and deletion |
| [Live transcript](../../rust/e2e/hidden_desktop_live.py), [listening](../../rust/e2e/hidden_desktop_listening.py) and [tray](../../rust/e2e/hidden_desktop_listener.py) | 27/27, 21/21 and 25/25 | Reading, pause, audio faults, tray and close |
| [Recap](../../rust/e2e/hidden_desktop_recap.py), [recovery](../../rust/e2e/hidden_desktop_recovery.py) and [answers](../../rust/e2e/hidden_desktop_answers.py) | 26/26, 50/50 and 27/27 | Saved output, ownership, retries and answer handling |
| Rust core and AI | 393 | History, filing, transcript integrity and existing suites |
| Rust desktop | 432 | Two additional tests are opt-in and remained ignored. They require a local account contract fixture and GitHub’s avatar service. |

The Windows suites ran during implementation with temporary profiles, synthetic audio, a private test clipboard and a local mock provider. The final recorder replay includes the failure path for a folder longer than 60 characters. A failed edit pauses capture immediately on Stop. Discard requires confirmation. The three focused recorder unit tests passed again after the final changes. Counts exclude repeated runs.

## Integration checks

The [Windows regression run](https://github.com/gabrielmendes98/commit-bird/actions/runs/52633375788/job/162902971759) on [f2e5e28](https://github.com/gabrielmendes98/commit-bird/commit/f2e5e28bccbddc7a8287cd4dd16b35c49f0a3e2d) passed all 40 suites, including 41 recorder checks and 28 listening checks. The recorder driver now waits for a stable button position before pressing it. The listening checks verify that earlier speech stays out of later transcription requests.

The first Intel Mac runs stalled while AppKit requested the application icon for the recorder window. [22be8c9](https://github.com/gabrielmendes98/commit-bird/commit/22be8c9c6a7b506e3e3c49d928f19c0cef74b772) registers the bundled icon at startup. The [packaged Mac test](../../rust/e2e/macos_desktop.py) then passed on [Intel macOS 26.7.3](https://github.com/gabrielmendes98/commit-bird/actions/runs/52728633974/job/163192224545) and [Apple silicon macOS 15.8.3](https://github.com/gabrielmendes98/commit-bird/actions/runs/52731153937/job/163200795027). A simulated call showed the invitation without capturing audio. The test opened a saved meeting in the recorder, then verified that stealth mode closed the recorder.

### Browser confirmation

The [updated detector](https://github.com/gabrielmendes98/commit-bird/commit/ff60127ee98d57d95ae70643227c313a0f1711a0) requires a matching in-call button before two consecutive observations can confirm a browser call. It runs on a worker and never invokes a control. Unrecognized controls and missing Accessibility access leave manual start available.

On Windows 10 build 19045, Chrome exposed one active input and one active output for over 30 seconds in the Google Meet lobby. The counts stayed the same after joining. The camera was off and the test used a private solo call.

| State | Observed with the updated detector |
| --- | --- |
| Before joining | The native scan returned `BrowserAudio(Chrome)` for about 33 seconds. No invitation or recording appeared. |
| After joining | The Portuguese **Sair da chamada** control was present. The scan returned `Call(Chrome)`. One invitation appeared about four seconds later. Capture stayed off until explicit Start. |
| Stop and mute | Stop saved one synthetic sentence in one meeting. No second start occurred. Muting in Meet left the joined signal present. |
| After leaving | Meet confirmed exit and the native scan returned `Quiet`. |

The 12 live regression assertions used the native detector and relayed only its classification to an isolated Windows app. The app used synthetic audio. This checks the transition through the recorder without transcribing a live call. It does not establish invitation placement or focus over a real browser.

The local Windows debug build had SHA-256 `12eeefff9864ae0eef03d43689dc97894387fbab298110243b825a693e591c8b`. It passed **546/546 checks in 12 desktop suites**, including detection (22), archive (64), card actions (13), layout (64), listening (28), recorder (68) and recorder tools (78). Four platform tests, seven invitation-state tests and 32 Node tests also passed.

The [Windows Server 2025 run](https://github.com/gabrielmendes98/commit-bird/actions/runs/53004257362/job/164117906965) passed **2,497 desktop checks across 41 suites** and **1,186 Rust tests**. The two local service fixtures and public GitHub avatar smoke test are opt-in and were skipped. The local and hosted suite counts overlap.

The separate [recorder rehearsal](../../rust/e2e/recorder_live.py) simulated a 12-second mic interruption while the system stream stayed active. Repeated disconnect notifications produced one recovered interruption. The saved transcript contained the sentence once and the Markdown copy excluded the private note.

**Mac verification on `ff60127`.** [Apple silicon macOS 15.8.3](https://github.com/gabrielmendes98/commit-bird/actions/runs/53004264117/job/164117942363), [Apple silicon macOS 26.7.3](https://github.com/gabrielmendes98/commit-bird/actions/runs/53007096665/job/164127418885) and [Intel macOS 26.7.3](https://github.com/gabrielmendes98/commit-bird/actions/runs/53004260858/job/164117917849) each passed 121 packaged desktop checks. The first Apple silicon macOS 26 jobs could not acquire a runner. The package succeeded on retry.

Each packaged test held the simulated preview across polling and confirmation, switched to a joined call, verified setup without recording and cleared the invitations on exit. These jobs exercise the packaged UI with test classifications. They do not exercise a live browser's Accessibility tree, physical audio devices, a five-button mouse or a trackpad. All three hosts reported local speech as unsupported.

The [macOS 26 Rust and recorder job](https://github.com/gabrielmendes98/commit-bird/actions/runs/53004257362/job/164156912896) passed 1,187 Rust tests, native helper verification and 48 recorder checks. Three opt-in Rust tests were skipped. The Mac replay used both synthetic inputs and a local assistant. During the 12-second microphone loss the transcript continued, the gap recovered once and the saved speech was not duplicated. It also verified translation, a question, private notes and a Markdown copy without private content.

### Windows device session

Windows 10 build 19045, checkout `5bdb801`. The debug app matched the SHA-256 above.

**HyperX Cloud II Wireless microphone and BM2712GC loopback.** The Windows capture library detected microphone activity, reported a disconnect and reopened only the microphone on explicit retry. Sound registered again after the retry. Windows reported the microphone absent for one second. The independent output delivered 100 packets in that interval. Stop blocked a late retry. During a second five-minute run neither stream disconnected. The eight-second interruption remains unverified. The probe kept counters only. It did not check the on-screen interruption, clocks or speech content.

**Original Google Meet issue on 5bdb801.** Dismissal hid both prompts for an ongoing private call. Restarting the app during the call offered the invitation without recording. Leaving cleared the signal and invitation. After more than 12 seconds away, returning to the lobby triggered detection before joining. The [new detector](#browser-confirmation) fixed this case.

The test relayed the detector output to a disposable desktop profile. Explicit Start and Stop saved one synthetic sentence once. The first check counted the timing file as a second meeting. Counting only meeting JSON files passed all 10 checks on rerun. No live speech was transcribed. Foreground focus, card placement over Chrome, sleep and wake, and video-only activity still need direct verification.

**Desktop regression checks.** The isolated Windows rerun passed 127 checks across layout (64), card actions (13), listening (28) and detection (22). The card suite needed a disposable work directory before it could start. These results include simulated side buttons and secondary clicks. Physical mouse mapping remains open.

**Follow-up on the same PC.** An additional five-minute capture probe received packets from both inputs but measured no audible mic signal and no disconnect. The disposable mouse profile stayed on the initial Saved meetings view. No navigation or context menu transition was observed. The optional countdown panel closed before a guided headset run started. Neither test demonstrates a hardware failure or a pass. The sample app and device probe have been closed.

## Reproduction

Run from `rust` on Windows with the existing mock binary and locked Cargo dependencies.

```powershell
cargo build --locked -p commit-bird --bins
cargo test --locked -p commit-bird-core -p commit-bird-ai
cargo test --locked -p commit-bird --bin commit-bird
python e2e/hidden_desktop_meeting_recorder.py target/debug/commit-bird.exe target/debug/commit-bird-mock.exe
python e2e/hidden_desktop_detection.py target/debug/commit-bird.exe target/debug/commit-bird-mock.exe
```

## Device checks

Use an installed build and a disposable profile on each OS. Record version, OS, device model, input mapping, pass or failure and any retry. Omit meeting URLs, participant information and captured content. Leave an item open until observed.

1. **Headset and recovery.** Choose a headset microphone and a different system output so one route can remain healthy. With consent, speak and play a test phrase separately, then together. Disconnect one device for eight seconds. Confirm one interruption with duration, continued input on the healthy side and no duplicate speech after reconnect and retry. Verify elapsed time on the recorder, tray or menu bar and overlay. Pause, say a distinct phrase, resume and stop once. The paused phrase must be absent.
2. **Meet.** Use a disposable Google Meet with consent. Remain in preview for at least 30 seconds with audio enabled. Expect no invitation. Join before launch and again after launch. Check one invitation, unchanged foreground focus, no recording before acceptance and a single session after acceptance. Dismiss and verify the same call stays dismissed even after switching tabs. Leave for more than 12 seconds before rejoining. Check muted audio, video-only activity, sleep, wake and opt-out across restart. The detected client is the browser.
3. **Notes and sharing.** With approved disposable speech, verify live transcription, edits while speech arrives, rejection and recovery of a failed edit, and a single saved recap. Paste each copy action into a scratch document and verify private markers are absent. Test light and dark appearances.
4. **Physical navigation.** Repeat the [first two navigation journeys](28-desktop-navigation-and-actions.md#5-verification) using a physical five-button mouse on each OS. Repeat secondary click near a window edge and on a Mac trackpad. Confirm the correct card is targeted and navigation never relaunches the terminal.
5. **Dock.** Drag between displays with different scales, remove a display and wake the computer. Verify bounds, focus, collapse and profile changes. Check screen protection on the receiving side of an authorized share with fictional content. Quit and confirm all controls disappear.
