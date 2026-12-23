# Rust migration tracker

This page tracks integration of the macOS and Windows desktop clients. The reference is the Electron/TypeScript application at `d5c431d`. It and the native helpers remain available until the replacement has passed real desktop validation. Historical [parity](../rust/docs/PARITY.md), [Windows measurements](rust-app-readiness.md) and [capture observations](stealth-compatibility.md) describe earlier builds. They cannot certify changes on this branch.

## Integration order

| Step | Owner and files | Dependencies and acceptance | State |
| --- | --- | --- | --- |
| 1. Baseline | Coordinator, `rust/docs/`, `src/`, `native/` | Map desktop dependencies and preserve original contracts | Reviewed. Shared core, AI, workbench, room protocol and GPUI exist. Windows-specific OS adapters and app assumptions block macOS. |
| 2a. Desktop services | Platform, `rust/crates/platform/src/{hotkeys,tray,permissions,secrets,autostart,single_instance}.rs` | After 1. Main-thread shortcuts and menu, Keychain, privacy panes, one instance per profile, reversible login launch | Implemented. Platform unit tests and cross-process lock probe passed. Interactive OS checks remain |
| 2b. Audio and recognition | Live, `native/audio-capture`, platform audio, AI STT and app services | After 1. Preserve Swift CLI. Feed PCM and levels into Rust. Support local recognition without cloud credentials. Verify helper protocol, termination and errors | Swift typecheck and helper builds passed. Offline process tests added |
| 2c. Windows and capture | Coordinator, platform window/screen and GPUI adapters | After 1. Use official AppKit and Win32 APIs, surface failures, keep display coordinates consistent and test restore on cancellation | Implemented. AppKit probe passed on a logged-in desktop. Capture exclusion from a second device remains |
| 2d. Distribution and providers | Packaging, `scripts/`, workflows, AI/provider adapters | After 1. Ship trusted helper paths and usage strings. Exercise offline provider behavior and clean builds on both OSes | macOS bundle builds, signs ad hoc and verifies strictly. Developer ID signing, notarization and the Windows installer remain |
| 3. Application integration | Coordinator, app controller, settings, onboarding, terminal | Requires 2a–c contracts. Validate shortcuts, permissions, provider labels, terminal and CLI launch, fault recovery | Implemented. Workspace tests and the macOS desktop smoke test pass |
| 4. Independent review | Coordinator and packaging | After integration. Re-run tests, inspect errors, safety, regressions and deployment, record results below | Automated gates on macOS pass. Native Windows, hardware and receiver-side checks remain. See below |

## Architectural decisions

- Keep GPUI, controller, persistence, transport and transcription orchestration in Rust. Use native APIs only at the platform boundary. Keep the Swift ScreenCaptureKit and SpeechAnalyzer helpers where their Swift APIs and privacy attribution are needed.
- Preserve Windows WASAPI, desktop capture, tray and Credential Manager. Use AppKit coordinates in points on macOS, with a top-left origin for the UI. A successful window flag does not guarantee screen-share exclusion. Validate each OS, application and share target from a second device.
- Isolate tests with `COPILOT_DATA_DIR` and local mocks. Do not transfer legacy encrypted keys to plaintext or send real meeting data to providers for tests. Keep the optional LiveKit component separate.

## Integration details

- The AppKit bridge lives in `rust/crates/platform/src/macos/` and is built by `rust/crates/platform/build.rs`. The adapter in `rust/crates/app/src/mac.rs` borrows the GPUI view only to get its window number. The primary and interactive screenshot paths use the same system CLI as Electron. Context capture and resizing run on a worker. The UI does not treat a failed request to change screen-share protection as a successful toggle.
- Audio and speech remain separate native processes. The audio helper adds opt-in `--frames` and `--inventory` modes. Speech runs in the existing `--watch` mode on macOS 26+. Only cloud transcription requires a provider key. The first recognition session can request authorization and download language resources. Switching a live device remains synchronous and can stall while a new device is opening.
- For Cursor, the Rust client starts the official SDK via a bundled Node bridge on demand. In the macOS bundle it lives in `Contents/Resources/cursor-helper`, because `codesign` treats every file in `Contents/Helpers` as code and rejects the SDK's JavaScript. Requests, including the selected API key, travel over stdin. Existing OpenAI and Codex paths remain separate. No authenticated provider request is part of the offline suite.
- The Rust app loads non-secret Electron settings but cannot read Electron safeStorage keys. Re-enter these once in Rust. If `settings.json` contains secret fields or malformed JSON, Rust saves changes in `settings.rust.json` and leaves the original in place. Keychain and Credential Manager hold new keys. The meeting and context stores remain shared, so never run both clients against the same active session.
- Terminal and Git checks revealed macOS-specific differences in login PATH, job control and system aliases for `/private/var`. Disposable shells, process trees and Git worktrees exercised the corrections. Worktree deletion checks consult processes' working directories and account for native identity on macOS.
- The desktop recovery shortcut is global even if the user picks a normally contextual key combination. A failed shortcut registration leaves stealth unavailable. A failing menu setup reports an error instead of presenting a background-only session without an entry point. A failed protection change attempts to restore every affected window. The overlay sizing loop reuses the same display snapshot for position and height.

## Verification record

Run from `rust/` for Cargo commands. Record command, date and observed outcome. Do not count a workflow definition as a completed check.

- Environment on 2026-12-22 is macOS arm64 with Xcode 26.2. Cargo, rustc and the crates cache were unavailable during initial inspection. Rust distribution and registry DNS lookups failed.
- Required gates include `cargo check --workspace --all-targets`, `cargo test --workspace`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets`, release builds, platform probes, packaging and launch checks. Re-run the desktop regression and latency checks from [TESTING.md](../rust/TESTING.md) on Windows. Reconfirm physical devices, permissions, tray, shortcut conflicts, overlay placement and receiver-side sharing on both systems before release.

- Recovered Rust 1.100.1 in a temporary toolchain. The locked arm64 dependency fetch succeeded. `cargo check --workspace --offline --locked --all-targets` passed after fixing a conditional in terminal discovery. `cargo clippy --workspace --offline --locked --all-targets` completed with warnings. The formatting check fails across the original checkout as well. The unmodified baseline emitted 111,766 lines of rustfmt output. Do not treat formatting as a passed gate.
- `npm test` passed 73 tests, including three offline Cursor bridge checks. A first workspace test build found a stream lifetime issue. The next run passed 119 platform tests and 34 terminal unit tests. POSIX shell fixtures had assumed PowerShell syntax. After adapting them, `cargo test --offline --locked -p copilot-term --test shells` passed 7/7. App tests required executable Git hooks, both Cargo build layouts for mock discovery, and new assertions for the supported Cursor provider.
- The `probe_single_instance` executable confirmed a second process signals the first and a new process can take the lock after exit. Three cases remain outside automated runs to avoid changing the machine or using real accounts. These are writes to the login service, real credentials and cloud provider calls.
- A cross-check of all `copilot-platform` and `copilot-term` targets for `x86_64-pc-windows-msvc` passed. The full Windows cross-check stopped at the missing Windows SDK header `windows.h` in `aws-lc-sys`. Native Windows compilation, installer verification and runtime checks are still required.
- Both macOS Swift helpers built and passed ad-hoc `codesign --verify --strict`. The staged Cursor SDK loaded without an account or a paid call. The desktop CI workflow was added for both operating systems. It has not run remotely.
- `clang -fobjc-arc -framework AppKit -Wall -Wextra -Werror crates/platform/examples/probe_appkit.m -o /tmp/copilot-appkit` compiled successfully. Running the diagnostic here returned “No AppKit display available.” The probe checks window positioning, click-through, sharing flags and restore, never actual screenshot pixels. It requires a logged-in macOS desktop.
- The release link caught a compiler runtime reference in the Objective-C activation check. Testing selector support removed that dependency. Both Objective-C files compile with warnings as errors at deployment target 13.0. `nm -u` confirmed the problematic symbol is absent.
- On 2026-12-22, `cargo test --offline --locked --workspace --no-fail-fast` passed 985 tests with one ignored. Two `workbench::pulls` tests had assumed that Git runs non-executable hooks, which is true only on Windows. Their `pre-push` hooks are now made executable on Unix. `cargo build --locked --release -p meeting-copilot` passed.
- `node scripts/package-rust-mac.cjs --temporary-signing` produced `Meeting Copilot.app`. It passes `codesign --verify --deep --strict`, and its bundled Node loads the Cursor SDK. An earlier `iconutil` failure did not reproduce outside the agent sandbox. The script now shows `sips` errors. The bundle is 200 MB, of which 157 MB is the Cursor helper. The installed Electron 0.1.0 app is 395 MB.
- The room-helper workspace had no dev profile, so its signal-processing tests ran unoptimized for minutes. With the main workspace's dev profile, its 5 tests pass in 11 s.
- `cargo clippy --workspace --all-targets` reports 65 warnings, none on lines changed by this migration. `npm test` passed 74. The `x86_64-pc-windows-msvc` check of `copilot-platform`, `copilot-term` and `copilot-core` passed. `copilot-ai` still needs the Windows SDK.
- On a logged-in macOS 26.6.2 desktop, the AppKit probe passed and `e2e/macos_desktop.py` passed 14 of 14 checks against the packaged app. Covered: startup, menu bar item, overlay, Settings, isolated persistence, stealth hide and restore, and quitting.
- `scripts/benchmark-context.cjs`, 100 runs each, median: plain text 0.07 ms Electron and 0.08 ms Rust; DOCX 13.9 ms Electron and 1.2 ms Rust. The packaged Rust app idled at a 121 MB physical footprint, 1% CPU, one process. Electron idle memory was not measured, because it has no isolated profile and would use the real settings and Keychain.
- The isolated macOS smoke test in `rust/e2e/macos_desktop.py` first passed 14 scripted checks with a stand-in process, including a separate timeout cleanup exercise. See [TESTING.md](../rust/TESTING.md) for the opt-in procedure.

## Remaining before release

These need hardware, accounts or another machine. Keep the Electron app and native helpers until they pass.

- Build, test and package natively on Windows, or run `.github/workflows/rust-validation.yml`. Run the Windows desktop regression and the installer test.
- Check stealth from a second device for each meeting app and share target in [the compatibility matrix](stealth-compatibility.md).
- With consent, record microphone and system audio, switch devices, deny and restore permissions, and test local transcription on macOS 26+.
- Sign with Developer ID and notarize. Test Keychain and login items in a disposable account. Make one authenticated call to each provider.
- Measure Electron idle memory in a disposable macOS account for the comparison.
