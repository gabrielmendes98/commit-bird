# Desktop verification · 24 December 2026

[APP acceptance criteria](01-desktop.md) · [WORK acceptance criteria](07-workspaces.md) · [Update and recovery drill](../desktop-updates.md)

## Windows rendering and PR drafts · 26 December 2026

[Windows on 2c08928](https://github.com/gabrielmendes98/commit-bird/actions/runs/51864169948/job/160345870857) passed 1,115 Rust tests with two opt-in skips. The layout exercise passed 58/58, including a saved project changing during action review. The PR exercise stopped after a file preview stayed open. [The dialog fix](07-workspaces.md#evidence) passed 38 focused desktop checks locally.

The stage passed 48/49. It drew 472 frames in 10.011 seconds at 47.15 fps. The paused window received 44.00 callbacks per second. Both samples stayed active. The [automation driver](../../rust/crates/app/src/automation.rs) now reads [Windows compositor counters](../../rust/crates/app/src/ui/code/trial/compositor.rs) just outside each timed interval. The summary shows desktop refreshes and composed frames separately from the app measurements. These counters cover the desktop as a whole. A reset, unavailable counter or change of refresh rate discards the comparison.

Five isolated Rust tests passed. Python replay preserved the failed rate, reported missing and zero counters separately and rejected eight invalid samples. The ten-second test still requires more than 50 fps and zero workspace or shell rebuilds. The cause of the slowdown remains open pending a hosted run with the new measurements.

### Invitation stopped by Meeting focus · 26 December 2026

[Windows on 6580794](https://github.com/gabrielmendes98/commit-bird/actions/runs/51963540159) passed 273 of 276 People checks. An invitation went out before Meeting focus could stop it. The most likely cause is the test setup and not the app. The [fake GitHub](../../rust/crates/mock/src/gh_state.rs) dropped a state change whenever Windows refused to replace a file that the test was reading. The planned slow answer then stayed armed, so the test waited for it after the invitation had already been sent.

Holding the state file open for 1.2 seconds at that step in a copy of the [People test](../../rust/e2e/hidden_desktop_people.py) produced the same three failures locally. The hosted run kept no details, so the cause there is not proven. With a reader that held the file for 4 ms at a time, the old fake lost 60 of 400 changes and the new one lost none. It now retries for two seconds and answers with an error if the change still cannot be saved. A [regression test](../../rust/crates/mock/tests/gh_state.rs) covers a short read, a kept issue and a read that outlasts the wait.

With a local Windows development build of the app from the same day, not rebuilt from that commit, the People test passed all 276 checks with the file held open and all 276 without. With the same fake, pull requests passed 222, Code 193, shared boards 84 and GitHub 143. Run one copy of the People test at a time: it registers real Windows shortcuts, and two copies block each other. A hosted run with this change is still open.

## Free beta check · 25 December 2026

On `c4ed82f` the [Windows and macOS test jobs](https://github.com/gabrielmendes98/commit-bird/actions/runs/51797219280) passed. The separate Apple silicon packaging job timed out in the hosted runner queue twice and the [macOS 15 attempt](https://github.com/gabrielmendes98/commit-bird/actions/runs/51801723497) also had no runner. The [Intel Mac package and launch](https://github.com/gabrielmendes98/commit-bird/actions/runs/51801726742) and [unsigned Windows installer](https://github.com/gabrielmendes98/commit-bird/actions/runs/51797222732) passed. [Local results](account-evidence.md) include the hidden Windows desktop suites. The previews do not establish production signing, notarization or physical-device support.

### Reopening a filtered archive · 25 December 2026

The [Apple silicon preview on `f2e7b30`](https://github.com/gabrielmendes98/commit-bird/actions/runs/51858630314/job/160328127354) passed Back and Forward. After leaving and reopening the archive it still displayed a meeting detail at workspace frame 14. The workspace was visible and dirty, with its display link attached. The [Intel preview on `8bbe453`](https://github.com/gabrielmendes98/commit-bird/actions/runs/51856905225/job/160322664957) completed 44 checks.

AppKit now receives a display request on page changes and archive transitions, including Find a meeting. The shared [archive exercise](../../rust/e2e/meeting_archive.py) waits for the meeting conversation to replace the detail view and for the focused search to replace the conversation. Nine Windows snapshot assertions accepted the expected controls and rejected stale or unfocused views. Native validation of the updated transition remains open.

### Reading the shell size after output · 25 December 2026

[Windows on `f2e7b30`](https://github.com/gabrielmendes98/commit-bird/actions/runs/51858630314/job/160328127237) printed the final line of a 20,000-line stream and echoed the size command, then timed out before showing the answer. The [test](../../rust/crates/term/tests/shells.rs) now requires a fresh response at the prompt after the stream ends. It keeps the 60 resizes during output, final 101 × 33 dimensions and exact shell output assertions. The focused test passed locally with one Windows worker in 15.62 seconds. A hosted rerun remains open.

### Terminal startup and frame timing · 25 December 2026

[Windows on dcb57d6](https://github.com/gabrielmendes98/commit-bird/actions/runs/51851430601/job/160304976791) passed 1,081 Rust tests with two opt-in skips, 68 terminal checks, 49 stage checks and 38 archive checks. The active sample reached 51.03 fps and the paused clock ran at 50.22 Hz. All 1,985 checks with a complete summary passed. The direct Code script stopped on a ticket assertion before it could report a total. This revision predates the terminal layout fix. The [Apple silicon Rust job on 0fb1e8c](https://github.com/gabrielmendes98/commit-bird/actions/runs/51854469065/job/160314739958) was cancelled in the hosted runner queue.

[Windows on c26d25c](https://github.com/gabrielmendes98/commit-bird/actions/runs/51849859539/job/160299888147) passed 1,079 Rust tests with two opt-in skips and 38 archive checks. Direct session recovery failed before the change in `0fb1e8c`. The terminal reached 48.13 fps with 152 gaps over 25 ms. With terminal redraws paused, the clock reached 50.09 Hz with 40 such gaps in 3.01 seconds. Both samples stayed active. Keep the target above 50 fps.

The blank Git Bash prompt also missed the first-input assertion on that runner. The failure log lacked cursor and focus details. The [terminal test](../../rust/e2e/hidden_desktop_terminal.py) now checks for the cursor after a one-space prompt and sends the three keys once. Failures report counts and flags without terminal text. Eight isolated Windows pseudoconsole trials preserved the letters, including three after the prompt and resize. Eight fixture checks covered prompt readiness, focus, missing or repeated input and log redaction. The hosted desktop case still needs a repeat.

### Session recovery and archive redraw · 25 December 2026

The [Apple silicon package on 0fb1e8c](https://github.com/gabrielmendes98/commit-bird/actions/runs/51854469065/job/160314740094) passed all 44 launch checks, including Back. The Windows test job was cancelled. Check the later Windows run separately.

The direct Code scenario failed after an abrupt restart on [Windows 00475e4](https://github.com/gabrielmendes98/commit-bird/actions/runs/51846781185/job/160290058376) and [Windows 81e462f](https://github.com/gabrielmendes98/commit-bird/actions/runs/51848042316/job/160294099332). A project switch could save tabs that were later closed without updating the saved layout. Tab removal now updates the file immediately. Two isolated Windows checks covered restoring an older layout, ignoring a moved checkout and closing three tabs with a save and restore between removals. The [direct scenario](../../rust/e2e/hidden_desktop_direct.py) now checks the file after each close and checks for unexpected tabs immediately after restart. Both runs passed 38 archive checks. Their terminal measurements were 59.64 and 49.38 fps respectively. Both precede the additional measurement in 2dd6d14.

The [Apple Silicon launch on dcb57d6](https://github.com/gabrielmendes98/commit-bird/actions/runs/51851430601/job/160304976829) passed 13 checks before Back stalled. The selected detail had cleared and one search result remained, but the detail controls were still on screen. The workspace frame count stayed at 11. Archive navigation now requests one asynchronous display pass on the actual GPUI view in AppKit, without changing focus. Three simulated checks of the timeout reporter passed on Windows, including rejection of a late result. Native verification of both changes remains open.

The [Intel Mac tests on c26d25c](https://github.com/gabrielmendes98/commit-bird/actions/runs/51849859539/job/160299888462) passed 1,079 Rust tests with two opt-in skips. Its [package](https://github.com/gabrielmendes98/commit-bird/actions/runs/51849859539/job/160299888515) passed 44 launch checks.

### Windows archive and appearance · 25 December 2026

The [Intel Mac tests on 00475e4](https://github.com/gabrielmendes98/commit-bird/actions/runs/51846781185/job/160290058016) passed 1,071 Rust tests with two opt-in skips. Both [Apple Silicon jobs on 81e462f](https://github.com/gabrielmendes98/commit-bird/actions/runs/51848042316) expired in the hosted queue. The runner annotations cited capacity. Verification of Back from an archive detail is still pending on Apple Silicon.

The [Windows run on e296da2](https://github.com/gabrielmendes98/commit-bird/actions/runs/51844391997/job/160282341452) passed 1,067 Rust tests with two opt-in skips and 1,987 of 1,988 desktop checks, including all 32 permission checks. The terminal missed its target at 45.79 fps with 178 intervals over 25 ms and no inactive frames. The [Intel Mac test job on ce0d2e3](https://github.com/gabrielmendes98/commit-bird/actions/runs/51843150549/job/160278354991) passed 1,066 Rust tests with two opt-in skips. The [Intel preview on 00475e4](https://github.com/gabrielmendes98/commit-bird/actions/runs/51846781185/job/160290058286) passed 44 launch checks.

The [stage test](../../rust/e2e/hidden_desktop_stage.py) now measures the paused window's callback rate separately from idle and active rendering. This helps distinguish slow frame delivery from slow drawing. On Windows, all desktop targets compiled, the three isolated [sampler tests](../../rust/crates/app/src/ui/code/trial/frames.rs) passed and simulated reports distinguished both sample types and rejected seven invalid measurements. The active ten-second threshold is unchanged. A Windows desktop run with the extra measurement is pending.

The [Windows run on ce0d2e3](https://github.com/gabrielmendes98/commit-bird/actions/runs/51843150549/job/160278354708) passed 1,066 Rust tests with two opt-in skips and 1,955 of 1,956 desktop checks. The terminal reached 45.77 fps with 174 gaps over 25 ms and no inactive frames. Suspending automation snapshots during the sample was insufficient. The 50 fps target remains open.

On [d1c1837](https://github.com/gabrielmendes98/commit-bird/actions/runs/51841193038/job/160272125438) Windows passed 1,060 Rust tests with two opt-in skips and 1,950 of 1,951 desktop checks. The terminal stand-in drew 488 frames over 10.014 seconds, or 48.73 frames per second. That missed the 50 fps target. This revision predates the frame isolation change in `596e682`. Keep the target unchanged and check the later revisions separately.

The [e255a25 Windows job](https://github.com/gabrielmendes98/commit-bird/actions/runs/51836746440/job/160257946239) passed 1,044 Rust tests and 1,916 desktop checks. The [81c4e0b Windows job](https://github.com/gabrielmendes98/commit-bird/actions/runs/51837415992/job/160260068151) passed 1,046 Rust tests and 1,917 desktop checks, including all 12 appearance checks, 19 archive checks and 49 stage checks. Each job skipped two opt-in Rust tests and ran 30 desktop scenarios. The terminal measured 58.47 and 58.56 frames per second respectively. Both runs predate the changes to frame sampling, meeting source selection and permission recovery.

### Account and diagnostic regression · `912b335`

The [Windows x64 and Intel Mac jobs](https://github.com/gabrielmendes98/commit-bird/actions/runs/51808283528) each ran 41 Rust test groups. Windows passed 1,015 tests and Intel Mac passed 1,012. Each job skipped two opt-in tests. The opt-in desktop service check ran separately on Windows with synthetic credentials. The Mac job also verified the Intel preview, opened the packaged app, exercised Settings and quit cleanly. On-device speech reported unsupported. The subsequent runtime inventory and website changes through `b0cf0ac` did not modify the Rust desktop or native helpers.

| Intel Mac preview file | SHA-256 |
| --- | --- |
| Executable | `40c3873e0eaef8529ecbb1a4fd9b053630d0fcd958c5dcaf63d02631ea9dad36` |
| Audio helper | `c48d6bdbb5a99a52e6083a263a59d74f2f33ed87ffac3c07b09655221b199eff` |
| Speech helper | `f6fdf400f4f39d312b5709a7d54fcef4bdcfbb49e7d8605001b2ccf9e73c05d4` |

### Runtime inventory follow-up · `f725dcd`

The [Apple silicon Mac preview](https://github.com/gabrielmendes98/commit-bird/actions/runs/51808619947) passed bundle verification, native launch, settings persistence, stealth transitions and shutdown. The hosted machine reported local speech as unsupported, so the check establishes no live language coverage. The [Windows preview](https://github.com/gabrielmendes98/commit-bird/actions/runs/51808623609) passed installation, shortcut checks, onboarding and removal. Both machines verified Node 22.24.0 and 133 helper packages and each flagged one license entry for review. See [DIST-05](05-distribution.md#evidence).

| Preview file | SHA-256 |
| --- | --- |
| Windows x64 unsigned installer | `236fa8524d9a8ead74274a723549f7d0dac25f11a4396239c1765615d42f8fb4` |
| Apple silicon executable | `affc44075f0d6ad69980259d00261f5d4049faf5c0195c1f4f1d3df1d43911a1` |
| Apple silicon audio helper | `09a61e74a076ab15d9da9dd1a56f4a65652c7cab6a0680a32b6a45d055c894ba` |
| Apple silicon speech helper | `6cf7a9dd271db06cf34b5a7f657e185c7d5e96f13acda201251102c975326eb7` |

These hashes identify disposable preview files only. Keep them separate from the signed distribution catalog and website metadata.

### Windows rendering and resize checks

On `29eea20` the [Windows job](https://github.com/gabrielmendes98/commit-bird/actions/runs/51817751921/job/160197320026) passed 1,017 Rust tests with two opt-in skips and 1,893 of 1,894 hidden desktop assertions in 29 scenarios. The stage frame rate missed its target. The old log omitted the measured rate and window state, so the original cause remains unconfirmed. The unchanged test passed locally at 59.9 fps.

The [stage test](../../rust/e2e/hidden_desktop_stage.py) now waits for active frames and uses the app's monotonic timestamps for both counter samples. It still requires more than 50 fps over ten seconds and zero workspace or shell rebuilds. Two updated Windows runs each passed 49/49 with synthetic audio at 60.00 and 60.08 fps. The summary reports the measured rate without exposing profile contents.

The next [Windows test job](https://github.com/gabrielmendes98/commit-bird/actions/runs/51821422009/job/160209032679) on `67dbf49` passed 1,016 Rust tests with two opt-in skips. One resize assertion saw a 60-column grid before it matched the console. The [resize tests](../../rust/crates/term/tests/programs.rs) now wait for the full screen at the requested size to match a fresh console capture. Both the dimensions and every row must agree. All ten terminal program tests passed locally. Ten additional consecutive runs passed all 230 resize comparisons.

The [Windows Server 2025 rehearsal on `7182bb9`](https://github.com/gabrielmendes98/commit-bird/actions/runs/51825515883/job/160222085430) passed **1,895 of 1,895 desktop checks in 29 scenarios**. The stage passed 49/49 at 58.22 fps. All resize tests passed. The job also passed 1,017 Rust tests and 24 Node tests, built the locked website and reported zero tracked changes. The two opt-in Rust checks were the local API fixture and public avatar CDN.

On `cbc5b2e` the [Windows run](https://github.com/gabrielmendes98/commit-bird/actions/runs/51829691926/job/160235394758) passed 1,894 of 1,895 desktop checks. The active stage drew 447 frames in 10.085 seconds (44.32 fps). The shell and workspace rebuild checks passed. The exact cause of the slowdown remains unknown. Stage now runs before parallel fixtures and logs host and app CPU usage. The [automation driver](../../rust/crates/app/src/automation.rs) moves file reads, JSON encoding and snapshot writes off the render thread. The ten-second window and requirement to exceed 50 fps remain unchanged.

On 25 December 2026 the desktop test target passed a locked offline Windows compile check. A standalone test of the command reader verified split UTF-8, transient read failure and delivery exactly once. A local harness check verified the CPU calculations, live process counters, all 29 scenario entries and four subsets. The [Windows rehearsal on e7a554f](https://github.com/gabrielmendes98/commit-bird/actions/runs/51835388923/job/160253569920) passed 1,041 Rust tests with two opt-in skips and 1,896 of 1,897 desktop checks across 29 scenarios. The only failure was the active terminal at 49.65 fps. Host CPU averaged 22.1% and app CPU averaged 12.7% of the machine. Workspace and shell rebuilds stayed at zero.

The [stage test](../../rust/e2e/hidden_desktop_stage.py) now takes two counter readings inside the app while the [automation driver](../../rust/crates/app/src/automation.rs) suspends its recurring profile snapshots. The ordinary application loop keeps running. The same ten-second interval, more than 50 fps and zero workspace and shell rebuilds still apply. The driver reports the longest frame gap, intervals over 25 ms and inactive frames. Two isolated Rust tests for [sampling](../../rust/crates/app/src/ui/code/trial/frames.rs) and ten Python measurement cases passed on Windows. The prior result still fails the threshold in replay. The new desktop test targets compiled. Native performance and the cause of the slowdown remain unverified.

The [fresh checkout report](11-maintenance.md#fresh-checkouts-on-25-december-2026) covers the separate preview checks on `67dbf49`. The unsigned Windows installer SHA-256 was `3e01266d8cf48ea18803e0beabeaa3b9974b82d9d3f024f53381766585f4fc7f`. The Apple silicon executable was `8ea40488508e327db355234420a9c83ce2c99860f3a7d102e780f9822085524a`. Its audio and speech helper hashes matched the `f725dcd` preview above.

## Scope and versions

Release candidate work based on `main` at `d979e15`. The first cross-platform snapshot is `11506a0`. The handoff checks at `3f7106e` revalidate a staged file before showing it. The Mac packaging retry uses `713f1dc` with separate helper and launch checks. [Mac tests](https://github.com/gabrielmendes98/commit-bird/actions/runs/51628170490) use `28287ad` after correcting a fixture that assumed every Mac already had a speech model. The supplemental macOS 15 check uses `a3bc3cb`. The Windows installer retry uses `992d416` with the same application code, a verified Node archive and the profile recovery test. Release version 0.1.0. Tests use isolated data, fake credentials, local fixtures and temporary repositories. No GitHub invitations, live PRs, published releases or real provider charges are part of this verification.

## Platform matrix

| APP | Candidate | Build and launch | Audio, helpers and remaining evidence |
| --- | --- | --- | --- |
| 01 | Windows 10 Pro x64, 10.0.19045 | Local native executable, fresh profile, restart and reopening verified | OpenAI-compatible loopback provider with synthetic system audio. The audio suite also exercises independent mic and system inputs. No physical microphone or headset, paid cloud provider or Credential Manager persistence claimed. |
| 01 | Windows 11 x64 | Blocked. No accessible Windows 11 x64 desktop or guest on this host. | Desktop QA must record the exact build and repeat the fresh-profile procedure below, with hardware, using the signed installer. Windows Server does not qualify. |
| 01 | Windows Server 2025 x64 | [Installer workflow](https://github.com/gabrielmendes98/commit-bird/actions/runs/51628527411) | Unsigned preview passed silent install, registration, shortcut, bundled SDK, onboarding render and uninstall on 10.0.26100. Supplemental evidence only. |
| 02 | macOS 26.7.3 (25G342), Apple silicon arm64 | [Native package and app launch](https://github.com/gabrielmendes98/commit-bird/actions/runs/51626759500/job/159593575764) passed 15/15. | Audio device inventory passed. The en-US speech helper returned `unsupported` on the hosted machine. Real speech capture still needs an eligible Mac. |
| 02 | macOS 26.7.3 (25G342), Intel x86_64 | [Native package and app launch](https://github.com/gabrielmendes98/commit-bird/actions/runs/51626755291/job/159575850592) passed 15/15. | Audio inventory returned a microphone list. The en-US speech helper returned `unsupported`. No recording or automatic selection of a remote provider. |
| 02, 03 | macOS 15.8.3 (24H241), Apple silicon arm64 | [Native package and app launch](https://github.com/gabrielmendes98/commit-bird/actions/runs/51630333635/job/159587779581) passed 15/15. | Audio device inventory passed. The en-US speech helper reported `unsupported` as expected. Mac QA must check real system output, mic, denied access and retry. |
| 02, 03 | macOS 13–14 | Unavailable for live testing here. The deployment target remains macOS 13. | Mac QA must check system audio and the explanation for the unavailable microphone. |

There are no public signed packages for either Mac architecture. Each preview is a separate native build. Only tested, signed packages should be offered. No Windows ARM, 32-bit, Linux or universal Mac release is claimed. A compiled preview does not count as a signed download. Availability of the operating system and the language model are separate checks.

### Mac previews

Each job verifies the native architecture of all three executables, the bundle signature, the packaged Cursor SDK and the absence of the room executable. The [desktop exercise](../../rust/e2e/macos_desktop.py) launches the packaged app with an empty profile, exercises the overlay, menu, settings persistence and stealth mode, then quits. The audio inventory test checks the response format without exercising hardware. These packages are locally signed for testing only.

| Native build | App SHA-256 | Audio helper SHA-256 | Speech helper SHA-256 |
| --- | --- | --- | --- |
| 26.7.3 Apple silicon | `7a10f8e4af15519e86c84bfb705d21ebb39326ddc8f7afb904a9fd43c8aac930` | `487648d7050b0e626083858dab8e515794359a0991e3a6e454c0854f2f5c7fc8` | `96543539b036444afca156b29912864f7f6e028eafecc14bd8e67e42e25eb60b` |
| 26.7.3 Intel | `a4ec4ca3854f9bcb08b22c1b09cc56d6613b84280265c52bdf9ed262a7cef8e0` | `d1c6c2d969e897a54706862dfa6581d12e36279a348abb7f105eeb9c0c616c3e` | `7a0864ab5aa8e83e2bb9989ef9598e64db6b34486897de626865cf5516b9d55d` |
| 15.8.3 Apple silicon | `bfc118b9c32ba87ed50c3e58130fe912a5ad2bc4326d0262335d73d688a09ccd` | `6c252895d3b90a96a600557bcde4ff37c80a164e880040b37881819889f38ceb` | `7ad24a5a017100f13b20e0186de2361307924bebd332e5211ed1001de68d007a` |

### Windows preview

The [clean installation job](https://github.com/gabrielmendes98/commit-bird/actions/runs/51628527411/job/159587859216) and local download both identified the original version 0.1.0 setup with SHA-256 `69e10c93b90b3478329920a14321622920262aeb4862a012da0a897e9a53c297`. The downloaded GitHub artifact ZIP matched the service's SHA-256 `5e674a142a798dca1a59a8a3bc8b6fcfe8718514c5565f9c7b021c9c4d6ca743`. This is an unsigned preview. There is no production publisher attestation.

On Windows 10, the extracted x64 executable passed 16 separate checks in a disposable profile. The OS installation was left alone. The checks covered the PE machine type, presence of the licensed Node helper, absence of the room binary, ignoring stale room and agent settings, explicit OpenAI selection with a dummy key, release notes, rejection of a debug feed by the release executable, listening availability, two clean exits and reopening the prior sample without changing its bytes. Release builds disable synthetic inputs. The recorded sample was created in the debug build.

### Reproduce the fresh-profile test

1. Use an empty OS account for the real key store, or the disposable environment in [the Windows exercise](../../rust/e2e/hidden_desktop_updates.py) for a mock provider. Record the OS build, CPU, package hash, input and output device names, provider and language. Keep API keys and transcript text out of the report.
2. Reproduce a busy global shortcut. On Windows without a transcription key, confirm **Set up transcription** leads to Transcription and Quick check stays available. Select a provider, enter the test key and save. The existing shortcut conflict must leave setup usable. Explicitly assigning a conflicting shortcut must still fail.
3. Start listening, capture a known sample, pause, resume and end. Wait for the recap, quit normally, relaunch, open Saved meetings and select the item. Compare the title, transcript and notes. The test key must be resupplied on restart with the in-memory test keyring.
4. Observed on Windows 10 during the interactive check, the shortcut conflict originally replaced the empty meeting with an error and blocked saving. After the fix, setup succeeded with the conflict held. The sample produced 177 transcript characters and 1,405 notes characters. The complete meeting JSON had SHA-256 `AA04D75DA78EC19BD52048780A6AC43EBEB793C85A076F41FC9F42B844788AE8` before and after reopening. The test checks the last flushed chunk as well as the initial live transcript.

### Transcription choices · APP-03

The macOS native bridge reads the OS version once. A Mac below 15 offers system audio and explains the microphone limit. Local Apple speech requires macOS 26 or newer, a supported device and locale, and the speech helper. The read-only model probe runs without authorizing or recording. A downloadable model is explained before starting. A missing helper, unsupported locale or timeout keeps local capture off. Change the language or explicitly choose OpenAI or Groq. The permission check retries the probe. On Windows a missing key leads directly to setup and a successful save enables listening. Retrying never substitutes another service for a failed local selection.

The [language list](../../rust/crates/core/src/settings.rs) contains English, Brazilian Portuguese, Spanish, French, German, Italian, Japanese, Korean and Mandarin Chinese. Provider support is checked independently. For Mac acceptance, repeat with an installed model, a supported missing model, an unavailable language and a disabled network. Check both the meeting button and the capture shortcut. See [Apple’s speech model inventory](https://developer.apple.com/documentation/speech/speechtranscriber/installedlocales) and [ScreenCaptureKit](https://developer.apple.com/documentation/screencapturekit/capturing-screen-content-in-macos).

### Included transcription · APP-03

The [free beta service and desktop flow](account-evidence.md) now support account-based transcription. Repeat the following on Windows and both Mac architectures against a configured deployment.

1. Start with an empty profile, no provider credentials or CLI, and no installed speech model. Sign into a free test account. Confirm that included transcription is offered and that the app explains where audio goes before the first transfer.
2. Record a known sample over the included service. End and reopen it, compare the transcript and confirm one usage charge against the correct account.
3. Repeat with an expired session, unavailable network, exhausted allowance and revoked session. Check the recovery action, the absence of automatic personal charges and that switching accounts cannot reuse the previous allowance.
4. Repeat with a personal provider. Require an explicit selection before transmitting data. A paid plan must never silently start sending audio to a saved personal key.

## Standard package

**APP-04, APP-05 and WORK-09.** Windows and Mac exclude voice rooms and unattended agents. Stale helper files and provider keys cannot opt users in. No join, send or provider setup action belongs on the standard meeting screen, onboarding, settings or tray. Local listening, saved history, the AI assistant and optional board tickets remain available. On Windows, [agent checks](../../rust/e2e/hidden_desktop_agent.py) exercise a stale key and stale send command. [Tray checks](../../rust/e2e/hidden_desktop_listener.py) exercise start, pause, resume and end. [Site render tests](../../site/scripts/test-downloads.mjs) cover the release and fallback pages. The Mac package check rejects a bundled room helper and checks agent availability after launch.

The optional `voice-rooms` and `meeting-agent` features compile together. Before offering either, integration QA must verify the exact packaged helper and service, including a two-user reconnect test for rooms. See [room constraints](../../rust/docs/ROOMS.md). No unattended service or room deployment was tested.

## GitHub issue review · APP-06

All eight tracker issues were open at review. The following table separates repeatable checks from the acceptance work still needed. Ownership is by engineering role. No issue is proposed for closure. Use the case names below with [the Windows runner](../../rust/e2e/run_regression.py). The hosted Windows desktop job uses repository test doubles. Running a test command never grants access to a live GitHub organization.

| Issue | WORK | Reproduction and observed coverage | Gap owner and next test |
| --- | --- | --- | --- |
| [#1 Meeting to PR](https://github.com/gabrielmendes98/commit-bird/issues/1) | 01, 02, 05, 07 | `recovery notes recap direct isolated` cover recap retry, user edits, project sessions and worktrees. Manual approval still applies to work started from a ticket. | Desktop integration QA · take one saved meeting through a two-repo draft and review. Distinguish explicit local worktree integration from a remote PR merge. Verify neither publication nor remote merge is automatic. |
| [#2 Projects and board](https://github.com/gabrielmendes98/commit-bird/issues/2) | 01–03 | `projects recovery workbench` exercise exclusive local/GitHub sources, workspace ownership, optional ticket drafts and board operations. | Workbench maintainer · repeat after a forced exit during draft generation and confirm one draft per item, readable older meetings and no lost edits. |
| [#3 GitHub workspaces](https://github.com/gabrielmendes98/commit-bird/issues/3) | 03, 08 | `github projects direct` exercise workspace switching and return to Personal. The public avatar CDN check returned usable test images for a user and an organization. | GitHub integration QA · use two disposable accounts across two organizations, remove one repository permission and confirm retry never switches the active CLI login. |
| [#4 Shared board](https://github.com/gabrielmendes98/commit-bird/issues/4) | 04, 08 | `shared` and the core sharing tests exercise synchronization and author restrictions with fixtures. | Board maintainer · test two users on a private disposable board, concurrent starts, a public destination warning, cancellation and a lost response without duplicate issues. |
| [#5 People](https://github.com/gabrielmendes98/commit-bird/issues/5) | 04, 08 | `people` exercises mocked role and confirmation paths. No invitation was sent. | Organization admin and integration QA · compare owner and member views in a spare org. Review role, team and seat disclosure and cancel before submission. A real invitation requires separate authorization. |
| [#6 Embedded Code](https://github.com/gabrielmendes98/commit-bird/issues/6) | 05, 08 | `direct subsessions isolated codex terminal speed` exercise both CLIs with test executables, ticket-free launches, shared and isolated sessions, conflicts and load. | Terminal maintainer · repeat on approved real CLI accounts with permission prompts, Meeting focus and two heavy sessions. Measure overlay and first-answer latency against the agreed limit. |
| [#7 Pull requests](https://github.com/gabrielmendes98/commit-bird/issues/7) | 06–08 | `pulls` plus core PR tests exercise multi-repository state, changes and checks. The local core PR suite passed 21 checks. | PR maintainer · with approved sandbox writes, lose the response to a draft, retry, inspect outgoing text, then confirm DONE only after both repositories resolve. |
| [#8 Auto-review](https://github.com/gabrielmendes98/commit-bird/issues/8) | 06–08 | `pulls code` and the reviewer selection test exercise structured reviews. The test requiring a different reviewer passed locally. | Review maintainer · swap Codex and Claude Code as author and reviewer, move the head during review, retry, then cancel posting and verify no comment or merge occurred. |

### Hosted Windows desktop follow-up

**[Final run on Windows Server 2025](https://github.com/gabrielmendes98/commit-bird/actions/runs/51637027804/job/159610150004) · 1,866 checks passed across all 28 scenarios.** The final snapshot `5e527cd` tested the same app sources with display sizing and shell-title diagnostics. Both title assertions confirmed the elevated-shell prefix. All seven previously failing scenarios passed. The temporary remote QA branch was removed after all jobs finished. These are workflow results, separate from hardware validation or a live GitHub write.

The [unchanged main run](https://github.com/gabrielmendes98/commit-bird/actions/runs/51621140317/job/159556999699) and [first candidate run](https://github.com/gabrielmendes98/commit-bird/actions/runs/51624579688/job/159568571370) both passed 20 of 27 scenarios. The same seven names failed. The [diagnostic run](https://github.com/gabrielmendes98/commit-bird/actions/runs/51631656070/job/159592187067) measured a 1024×768 hosted display with a maximum window tracking size of 1044×788. That prevents the 1280 and 1500 pixel layouts from being exercised. The Windows job now uses a 1920×1080 display on the disposable hosted VM only. Test failure logs include assertion names without dumping profile contents.

| Cases | Earlier hosted result | After resizing the hosted display |
| --- | --- | --- |
| `pulls`, `code` | Neither found `codeCreatePull`. The PR run showed `codeShowChanges`. | `pulls` passed 196/196. `code` reached all 191 checks. Only the two shell title assertions failed. |
| `shared` | Both runs passed 74 and failed three checks. | 77/77 passed. |
| `layout`, `workbench` | 36/37 and 209/212 on both runs. | 37/37 and 212/212 passed, matching local results. |
| `stage` | 47/48 on main, 46/48 on the candidate. | 48/48 passed, matching the local result. |
| `home` | Both runs stopped at `saveReply`. | 71/71 passed, matching the idle local result. |
| `updates` | Added after the first run. | All 25 fresh-profile, update and recovery checks passed. |

The terminal check compares the exact short and long titles. On an elevated Windows host it allows the OS-provided `Administrator: ` prefix, which stays visible in the app. The same test still verifies that changing the title never shifts adjacent tabs or their close buttons. See [Microsoft’s explanation of elevated console titles](https://learn.microsoft.com/windows/powertoys/administrator).

## Update path · APP-07 and APP-08

Read the [manual release procedure](../desktop-updates.md) before publishing. The desktop test uses a one-use Ed25519 key and inert files. It verifies installed version, release notes action, current and newer versions, offline and wrong-architecture states, altered metadata, partial bytes, retry, withdrawal before handoff and attempted replay. The Rust tests also cover incorrect keys, expiry, same-sequence substitution, staged-file modification, alternate native targets and preservation of previous files.

The [Windows two-build exercise](../../rust/e2e/windows_recovery.py) passed 9/9 on Windows 10. I built `d979e15` from an isolated archive, created a meeting there, renamed it and edited the notes. The extracted candidate opened the legacy profile and created the version marker. After returning to the previous app with its matching backup, the full meeting still had the same SHA-256. The candidate profile was kept separately during restoration.

| Windows recovery item | SHA-256 |
| --- | --- |
| Previous executable · `d979e15` debug | `6202a64207e6f9ebf7959ba70a955cbd14cb9ee5aaa546f45993c4766841208b` |
| Candidate executable · `992d416` packaged preview | `cd8cfe4e2b8e87ae9e52ed59a21b82259dde7c375089f8dc4e2762abd6f22d83` |
| Edited meeting across all three launches | `99488a4af5c4939f4806f2d2a3098d6a59eca660852ac7b11afc42a96eb956c0` |

Release engineering still needs DIST-02 and DIST-04 evidence for authentic installed upgrades. Use a populated profile, interrupt installation, recover the last working binary or matching snapshot and recheck history. No user profile should be used for this drill.

## Mac test suites

The [Intel run](https://github.com/gabrielmendes98/commit-bird/actions/runs/51628170490/job/159580579334) and [Apple silicon run](https://github.com/gabrielmendes98/commit-bird/actions/runs/51628170490/job/159608038337) each passed 997 Rust tests, Clippy, the Node suite and native helper compilation. Each reported one ignored app test. The first Mac run had exposed a fixture that assumed local speech was always available on Macs. The revised test exercises checking, missing, installed and unsupported model states.

## Local results

- **885 Rust tests passed** across the Windows runs. The workspace command passed 832 tests with the mock package and PR group filtered. Separate runs passed 24 mock library tests, 21 core PR tests, seven independent app PR tests and the public avatar check. A repeat of the 301 app tests also passed after adding explicit model states. Windows Defender quarantined the fake GitHub CLI. No security setting was changed. The [Windows Server 2025 tests](https://github.com/gabrielmendes98/commit-bird/actions/runs/51624584498/job/159568586743) passed 1,000 Rust tests on `11506a0`, including all 17 affected app PR checks. This covers per-repository drafts, multi-repo completion, stale reviews and comments that never become an approval. The local and hosted results overlap.
- **810 checks passed across 20 local Windows desktop cases** using the final passing run of each case. Run `updates agent onboarding listener audio interview recovery notes recap projects direct subsessions isolated codex workbench home terminal speed layout stage`. Two 50 ms home-screen timing checks failed under concurrent build and dependency installation load. A clean rerun passed 71/71, without threshold changes. Under two printing terminals all 32 speed checks passed. Median synthetic meeting segment latency moved from 8.6 to 8.7 ms and first answer from 6.1 to 6.4 ms. These figures exclude real provider latency.
- **25 desktop update and recovery checks passed** (included in the desktop totals) with normal first-run provider selection, an occupied keyboard shortcut, an interrupted transfer, a withdrawal after staging and the attempted replay of an earlier catalog. A simulated future profile was refused with every file unchanged. Restoring the complete saved profile brought back the recorded meeting with the same digest.
- **Nine Node tests passed**, including independent verification of a signed three-platform catalog. The site build and download rendering checks passed. The source fallback and both build guides point to `main`. Clippy completed across the workspace and all targets with warnings in existing code. The optional room and meeting-agent feature combination compiled.
- The Windows preview workflow now verifies the SHA-256 of the [official Node archive](https://nodejs.org/dist/v22.24.0/SHASUMS256.txt) and includes its license. A clean local install from the lockfile loaded the packaged Cursor SDK without credentials.

## Repeat the checks

From the project root, use an approved development host with Rust, Python and Node. The full Windows runner needs the mock GitHub CLI. If endpoint protection blocks a test double, keep protection enabled and use the hosted Windows job for those checks.

```powershell
npm.cmd test
npm.cmd --prefix site run test:downloads
npm.cmd --prefix site run build
Set-Location rust
cargo build --workspace --locked
cargo test --workspace --locked --no-fail-fast
cargo clippy --workspace --locked --all-targets
cargo check --locked -p commit-bird --features meeting-agent,voice-rooms
python e2e/run_regression.py target/debug target/desktop-check
```

For native Mac builds run **Rust desktop validation** twice. Select the Intel input for one run. Use `mac_package_only` to retry bundle checks without rerunning the test matrix. For the macOS 15 package check also select `macos_15_package` and leave the Intel input off. The launch check opens only on the hosted Mac desktop. Use a real Mac for permission and microphone tests.

## Earlier Windows baseline

For historical comparison, these development results predate the release checks above. The [desktop suite](../../rust/TESTING.md) uses disposable profiles and local doubles. The [room gate](../../rust/docs/ROOMS.md#the-gate) uses synthetic audio.

### Windows results on 2026-12-21

| Scope | Result |
| --- | --- |
| Rust workspace | 965 passed, 0 failed. The separately enabled public GitHub user and organization avatar check also passed. |
| Desktop regression | 1,783 checks passed across 23 scripts, including 212 Workbench, 48 Stage, 71 Home and 32 Speed checks. |
| Context imports | Two isolated Home runs passed all 71 checks each. The longest observed pauses during import were 18 and 22 ms against the unchanged 50 ms limit. The desktop total counts Home once. |
| Terminal load | With two terminals printing during a meeting, the synthetic transcript segment measured 8.0 ms with and without load. The local mock measures app responsiveness, not cloud response times. |
| Room helper | 30 of 30 checks passed on each of three runs against a local LiveKit server using generated audio. |

### Focused results

- Two complete Code runs passed 189 checks each. The title test changes the second terminal from a one-character title to an overflowing one and compares both tabs, their close buttons and Add.
- The direct project tests passed 30 checks. Pull requests passed 196, including both reviewer directions, cancellation, malformed output, missing authors, stale findings, the three-round pause and local commits newer than the open pull request.
- All 80 starts with a fresh process and repeated hard stops of the same disposable profile succeeded. The slowest took 1.98 seconds. No cause was established for the earlier isolated startup failure. Repeat with `python e2e/hidden_desktop_restart.py target/debug/commit-bird.exe target/debug/commit-bird-mock.exe target/new-restart 80`.
- Each of three local room runs passed all 30 checks. The third speaker scored 0.999, 0.983 and 0.992. The test now collects enough reference audio for the original five-second comparison. This change concerns the test's recording window.


For current release gates see [desktop compatibility](01-desktop.md), [meeting qualification](06-meetings.md) and [external integrations](07-workspaces.md).
