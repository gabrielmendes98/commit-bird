# Audio readiness and recording health verification

Specs [30](30-transcription-validation.md), [31](31-audio-recovery.md), [32](32-device-diagnostics.md), [33](33-meeting-detection-controls.md) and [34](34-recording-health.md) were tested together on [6dd1989](https://github.com/gabrielmendes98/commit-bird/commit/6dd1989e42d27a61031ce0c078a57c46f8824fb7). The [updated test driver](https://github.com/gabrielmendes98/commit-bird/commit/8f244a2) waits for the inventory result to render. The [final app change](https://github.com/gabrielmendes98/commit-bird/commit/de78c415482990189fcdb948bfc530d6b6987759) wakes a visible Mac Settings window after a state change. This code runs only on macOS. The [Windows test adjustment](https://github.com/gabrielmendes98/commit-bird/commit/cf231f09e74991df13639e7050af0910c3f13771) changed the scroll target in the desktop driver.

## Development runs

| Environment | Coverage | Result |
| --- | --- | --- |
| Windows desktop | Rust workspace and mock services | 1,196 passed on 6dd1989. All three opt-in cases also passed separately using the public GitHub avatar service, a temporary database and an offline assistant rehearsal. |
| Windows desktop | [Hidden desktop checks](../../rust/e2e/run_regression.py) | All 42 suites and 2,526 checks passed on de78c41 without retries. The nine focused suites passed 353 checks and the other 33 passed 2,173 checks. Both batches used the same executable. The recorder rehearsal also passed separately. |
| [Final Windows revision](https://github.com/gabrielmendes98/commit-bird/actions/runs/53053063046/job/164279816352) | Clean checkout on Windows Server 2025, Rust and JavaScript | 1,196 Rust and 32 JavaScript tests passed on de78c41. Three opt-in Rust cases were skipped. |
| [Combined desktop validation](https://github.com/gabrielmendes98/commit-bird/actions/runs/53058312560) | Clean checkouts on Windows and macOS, Rust, JavaScript, site builds, hidden desktop and recorder rehearsal | Passed on cf231f0. Windows passed all 42 suites and 2,526 desktop checks, including 194/194 in Code and 59.21 frames per second in the rendering check. Both platforms passed the Rust and JavaScript suites and built the site. Mac recorder recovery and the native package passed. |
| [macOS 26 on Apple silicon](https://github.com/gabrielmendes98/commit-bird/actions/runs/53040349901/job/164238017831) | Rust workspace, JavaScript tests, site build, native helpers and live recorder rehearsal | 1,197 Rust and 32 JavaScript tests passed. Three opt-in Rust cases were skipped. The build, helpers and recorder passed. The [final Mac revision](https://github.com/gabrielmendes98/commit-bird/actions/runs/53053063046/job/164279816720) repeated the Rust and JavaScript suites with the same results. |
| Native packages on [macOS 15 Apple silicon](https://github.com/gabrielmendes98/commit-bird/actions/runs/53053059792), [macOS 26 Apple silicon](https://github.com/gabrielmendes98/commit-bird/actions/runs/53053063046) and [macOS 26 Intel](https://github.com/gabrielmendes98/commit-bird/actions/runs/53053065859) | Architecture, app launch, audio inventory, local speech capability, diagnostics, meeting controls and quit | All three packages passed 133 desktop checks each on the final revision, including Settings navigation, inventory updates and the mouse sequence. All three runners returned `unsupported` for local speech. |

### Tested executables

The local Windows builds used the development profile. The Mac hashes identify the executable inside each native app bundle. These are validation builds.

| Platform | Revision | Executable SHA-256 |
| --- | --- | --- |
| Windows | 6dd1989 | `a8781d52957257f9a9954962ebe55e7a8511d45bf22f136f10ab6e90a17335a3` |
| Windows | de78c41 | `b7d6c3d25f95cb13a264efea807f9f89f9638886cfcfaa62eebac4f867a88777` |
| macOS 15.8.3 Apple silicon | de78c41 | `3e991ea78e5a492946cdd4a456e3cd331b3248b7251f019f0326a27e611c1c57` |
| macOS 26.7.3 Apple silicon | de78c41 | `6014992e5d74060f5859c4656df024efcdd6b05f861aea3b04f1bff7d46e62af` |
| macOS 26.7.3 Intel | de78c41 | `bf53ea2a758e42d1b6c2457aad94fdae1a195bce1dc76acc82270d50779716e8` |

[Recording examples](34-recording-health.md#visual-reference) were captured with a separate instrumented renderer and synthetic signals.

The [recorder rehearsal](../../rust/e2e/recorder_live.py) ran on Windows and macOS 26 using synthetic speech and a local server. During a 12-second microphone interruption, system audio continued and the meeting recorded one recovered interruption. Speech appeared once. The rehearsal also verified private draft recovery, translation, questions, the saved summary and a Markdown copy containing only the original speech.

## Retest notes

- Windows initially missed a board refresh and keyboard navigation on an earlier build. The final app passed the pull request checks (222/222) and workbench checks (216/216). After misses in a concurrent desktop run, the shortcut and terminal suites passed with one worker (276/276 and 194/194). Both also passed together on the first hosted Windows run and on the rebuilt de78c41 desktop.
- The [first hosted Windows run](https://github.com/gabrielmendes98/commit-bird/actions/runs/53040349901/job/164238017963) measured 46.46 frames per second against a target above 50. The paused display clock measured 44.45 Hz. The same app measured 165.02 frames per second locally. The [hosted rerun](https://github.com/gabrielmendes98/commit-bird/actions/runs/53040349901/job/164273897405) passed the original threshold at 52.68 frames per second.
- The same rerun missed the last file in the Code changes list and its subsequent dialog. The driver used the pull request button as the scroll boundary, which could leave a file behind the fixed summary. The driver now scrolls the whole row above the footer before clicking. A local run then exposed the same timing problem on the return to Copy branch. The [updated driver](https://github.com/gabrielmendes98/commit-bird/commit/880b43f99e3f520c910eaf97b94397102245da01) checks both bounds and waits for closed tabs to disappear. It passed 194/194 twice on Windows with the de78c41 app.
- The [first macOS 15 package](https://github.com/gabrielmendes98/commit-bird/actions/runs/53040356917/job/164238041866) timed out starting the mouse check after inventory finished. The driver now waits for the workspace to render the result before sending one click. It never forces a frame or retries a click.
- A [second macOS 15 run](https://github.com/gabrielmendes98/commit-bird/actions/runs/53051510266/job/164274789848) stopped when opening Diagnostics. The workspace stayed on frame 50 for the full 20 seconds with a refresh pending. Settings now requests one AppKit display pass when the visible view changes, including background check results. The three native packages passed with this change.

## Installed-device round

On [aa05194](https://github.com/gabrielmendes98/commit-bird/commit/aa0519443f397df860234f18812f531d46e2e57c), the Windows local check showed the microphone and output as available and the assistant and transcription as configured. The user reported both physical checks passed. The [guided page](32-device-diagnostics.md) was retired after this round.

- [x] Windows guided mouse sequence with Back, Forward, right-click and Escape (user reported).
- [x] Windows guided headset recovery (user reported).

### Release follow-up

Follow the [hardware guide](../../rust/TESTING.md#before-the-hardware-round) on each system. Record observations against the installed build and preserve the [earlier recorder evidence](recorder-evidence.md#device-checks).

- [ ] Verify headset recovery in a live meeting with independent playback, early reconnection and a change to the default device.
- [ ] Check normal navigation and menus on both platforms with physical buttons and a Mac trackpad.
- [ ] Compare a real browser lobby and joined meeting, then test snooze, resume and exclusion after restart.
- [ ] Inspect the tray, dock, recorder, overlay and main window during screen sharing from a second participant’s view.
- [ ] Check local speech recognition on a Mac with a supported language and installed model.
- [ ] Verify an authorized real provider account. The optional one-second silent sample may incur a charge. Development tests used loopback servers for cloud speech.
