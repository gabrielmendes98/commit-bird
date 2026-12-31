# Meeting recorder verification

## Current validation

The Windows debug executable from [77e8dbc](https://github.com/gabrielmendes98/commit-bird/commit/77e8dbc12d39a2ce82f1f7812a8f9aa7e2957ea3) had SHA-256 `210e3bb4738f91192c1cef5464dd4c2559964aa2d88c07bb43320598543bb242`. The focused desktop suites and real Codex rehearsal passed on this build. The additional display and hardware checks were performed earlier in the same verification branch. [Reproduction instructions](../../rust/TESTING.md#recorder-and-audio-verification) separate the mock, signed-in Codex and hardware tests.

| Spec | Observed result on Windows | Test boundary |
| --- | --- | --- |
| [20 · Listening](20-listening-intelligence.md) | Switched system capture from a HyperX Cloud II Wireless to a BM2712GC monitor and back. Each delivered 48 kHz packets. Selecting an absent output preserved the working stream. Retrying reopened it and Stop prevented later retries. OS defaults stayed unchanged. | Physical outputs, no microphone. Packet flow alone does not establish speech quality. |
| [25 · Invitation](25-meeting-invitation.md) | Detection passed 22/22 including a call in progress at startup, dismissal, signal loss, manual start, opt-out and setup. | Simulated call activity. A native scan during idle returned quiet. |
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
2. **Meet.** Use a disposable Google Meet with consent. Join before launch and again after launch. Check one invitation, unchanged foreground focus, no recording before acceptance and a single session after acceptance. Dismiss and verify the same call stays dismissed. Leave for more than 12 seconds before rejoining. Check muted audio, video-only activity, sleep, wake and opt-out across restart. The detected client is the browser.
3. **Notes and sharing.** With approved disposable speech, verify live transcription, edits while speech arrives, rejection and recovery of a failed edit, and a single saved recap. Paste each copy action into a scratch document and verify private markers are absent. Test light and dark appearances.
4. **Physical navigation.** Repeat the [first two navigation journeys](28-desktop-navigation-and-actions.md#5-verification) using a physical five-button mouse on each OS. Repeat secondary click near a window edge and on a Mac trackpad. Confirm the correct card is targeted and navigation never relaunches the terminal.
5. **Dock.** Drag between displays with different scales, remove a display and wake the computer. Verify bounds, focus, collapse and profile changes. Check screen protection on the receiving side of an authorized share with fictional content. Quit and confirm all controls disappear.
