# PERM · Required permissions at launch

[Technical launch plan](README.md) · [Launch checklist](../../TODO.md#simplify-desktop-navigation-and-first-launch)

## Starting point

Today a new profile opens a sample meeting. **Set up later**, a finished checklist or an existing profile can take the user straight into the app. Settings can check permissions, and the Mac capture helper can request access during startup of a recording. Move the permission checks ahead of the sample, provider setup and all normal app actions. [Current onboarding](../commit-bird-onboarding.md) · [Permission checks](../../rust/crates/platform/src/permissions.rs)

On every launch, verify all permissions required by the installed app on this device. If any are missing, guide the user through granting them before continuing. A device that already has every grant can proceed directly. Keep the existing meeting setup progress separate from OS authorization.

Use Wispr Flow’s guided permission steps as a reference. Show the action the user can take on this platform and resume at the first missing grant after a restart. [Wispr Flow setup guide](https://docs.wisprflow.ai/articles/3152211871-setup-guide)

## Required permissions

Use the supported features in D1 to decide which checks apply. A missing device, unsupported OS feature or absent language model needs its own explanation. [Desktop support matrix](desktop-evidence.md#platform-matrix)

| Platform | Required checks |
| --- | --- |
| Windows 10 and 11 | Verify microphone access for the device, apps and desktop apps. Explain that the desktop setting covers other desktop apps too. Respect administrator restrictions. The current Windows loopback and screenshot paths need no separate permission prompt, and transcription uses a cloud provider. [Windows microphone settings](https://support.microsoft.com/en-us/windows/privacy/turn-on-app-permissions-for-your-microphone-in-windows) |
| macOS 13 and later | Require screen and system audio recording access for screenshots and the ScreenCaptureKit audio helper. Where macOS offers audio-only access, explain why the app also needs screen access. Check the actual signed app and helper identities. [Mac recording settings](https://support.apple.com/guide/mac-help/control-access-screen-system-audio-recording-mchld6aa7d23/mac) |
| macOS 15 and later | Also require microphone access for microphone and mixed capture. On macOS 13–14 explain the system-audio-only limit and omit this request. [Mac microphone settings](https://support.apple.com/guide/mac-help/control-access-to-the-microphone-on-mac-mchla1b1e1fe/mac) |
| macOS 26 and later | Also require Speech Recognition when on-device transcription is supported on this Mac. Check and request access through the bundled speech helper. A downloadable model still needs authorization. Explain unsupported hardware or language separately and recheck when the language changes. [Speech authorization](https://developer.apple.com/documentation/speech/sfspeechrecognizer/requestauthorization(_:)) |

## Acceptance criteria

- [ ] **PERM-01 · Launch check** — Start with access locked until all applicable checks return granted. Test fresh, upgraded, deferred and completed profiles, including saved provider keys and an interrupted meeting. A saved flag or previous grant cannot override the current OS result.
- [ ] **PERM-02 · Guided setup** — Show progress and a clear reason for each permission before asking. Identify the app or helper to allow. Support keyboard navigation and screen readers. Request one permission at a time on user action, skip already granted steps and keep Quit available. No skip or later action opens the app.
- [ ] **PERM-03 · Native requests** — Use the system prompt or open the relevant privacy settings. On macOS, request screen and microphone access without starting a capture session. Use the speech helper’s `--permission-status` and `--request-permission` paths. On Windows, distinguish missing default registry values from unreadable settings. A failed check must never count as a grant.
- [ ] **PERM-04 · Recovery** — Recheck on return from Settings, on explicit retry and after relaunch. Give specific instructions for denial, administrator restrictions, a failed Settings link or a required restart. Keep the UI responsive during helper calls. Ignore stale results and prevent repeat clicks from opening duplicate prompts.
- [ ] **PERM-05 · Entry points** — While locked, test Back and Forward, shortcuts, command search, tray or menu bar, overlay, Start Interview, login launch and a second instance. Each route must keep the user in permission setup. Delay automatic recovery jobs and prevent capture, screenshots, provider calls and external writes until all checks pass.
- [ ] **PERM-06 · Completion** — Recheck the full list before continuing once to the appropriate first-run or returning-user screen. Preserve prior setup and saved work. Provider credentials, product sign-in, billing and optional integrations have their own flows. Permission setup never records a sample, downloads a model or chooses a cloud provider.
- [ ] **PERM-07 · Revocation** — Recheck on return to the app, wake, capability changes and before protected actions. When access is lost, stop affected capture, preserve the transcript and drafts, and return to permission setup. Verify that restored access permits an explicit retry without silently restarting a recording or replaying an action.

## How to verify

Exercise each status with test doubles, then use signed packages and disposable OS accounts on the [supported candidates](01-desktop.md#how-to-verify). Record the OS build, architecture, helper identity, expected grants, observed state and time to recover. Keep simulated results separate from native prompt evidence.

| Scenario | Expected result |
| --- | --- |
| Fresh install with no prior grants | Only required prompts appear. The final verified grant opens the next step once. |
| Grant one permission, deny another, quit and reopen | Previously granted steps stay complete. Normal actions remain locked until the missing grant is verified. |
| Mac with audio-only access or a missing speech helper | Audio-only access fails the screen check. A required helper failure offers recovery and cannot pass as authorized. |
| All grants present, then revoke one during a meeting | Launch needs no prompts. Revocation stops affected capture and leaves saved work recoverable. Restoring access requires an explicit restart of capture. |

Update the existing onboarding and installer checks to distinguish the permission screen from the sample. Use [MEET-02](06-meetings.md#acceptance-criteria) for real capture after setup and [AUTH-07](03-accounts.md#acceptance-criteria) for the account handoff.

## Implementation references

[Startup and hotkeys](../../rust/crates/app/src/main.rs) · [Action dispatch](../../rust/crates/app/src/controller.rs) · [Onboarding state](../../rust/crates/app/src/ui/onboarding.rs) · [Capability checks](../../rust/crates/app/src/readiness.rs) · [Mac audio helper](../../native/audio-capture/main.swift) · [Speech helper](../../native/speech-transcribe/main.swift) · [Windows onboarding test](../../rust/e2e/hidden_desktop_onboarding.py) · [Mac smoke test](../../rust/e2e/macos_desktop.py)

## Evidence

**PERM-01 through PERM-07 · 25 December 2026 · Windows development checks.** The [access checks](../../rust/crates/app/src/access.rs) run before account refresh and meeting recovery. The [setup screen](../../rust/crates/app/src/ui/onboarding/screen.rs) shows progress, settings help, a pending request and Quit. The [Mac microphone request](../../rust/crates/platform/src/macos/services.m) waits for the asynchronous reply on a worker. The app rechecks on activation and after a polling gap of at least ten seconds. The [controller](../../rust/crates/app/src/controller.rs) cancels capture, pending questions and screenshot work on revocation. It preserves confirmed text and requires a new action after access returns. Untranscribed audio may be lost.

The locked Windows desktop test target compiled. Four isolated Rust tests passed for supported steps, failed checks, repeat requests and rechecking earlier grants. A fifth isolated test used the controller's cancellation method, real quiet timer revision and cancellation tokens with a minimal store. All 32 Node tests passed. Native prompts, keyboard and screen reader behavior, signed identities, sleep and wake, real capture revocation, the full entry-point matrix and the complete desktop tests remain open.

**PERM-02, PERM-05 and PERM-07 · 25 December 2026 · Recovery follow-up.** The [dialog stack](../../rust/crates/app/src/ui/kit/layer.rs) holds draft dialogs during a lock and keeps the ordinary quit confirmations available. File drops, meeting search and new GitHub requests are blocked. The app cancels pending GitHub reads and waits for access before starting onboarding’s Codex check. Six isolated Windows Rust tests passed, including repeated locks and restoring drafts under a terminal quit confirmation. The locked Windows desktop build passed the all-targets check.

The [Windows denial scenario](../../rust/e2e/hidden_desktop_permissions.py) covers first launch, existing settings, deferred and completed onboarding, blocked routes, revocation, cancelling quit, retaining words and an explicit resume. It uses synthetic audio and can only withdraw a Windows grant. Running this scenario and verifying the actual OS behavior are separate checks. Both remain open.

**PERM-05 and PERM-07 · 25 December 2026 · Work in flight.** Revocation cancels pending [recap requests](../../rust/crates/ai/src/notes.rs), stops new sections and follow-up ticket drafts, and invalidates earlier file pickers, document imports and repository searches. A late result cannot replace a manual retry. [Meeting progress](../../rust/crates/app/src/meetings/recovery.rs) preserves completed steps and the chosen project. Restoring access or restarting the app leaves interrupted steps waiting for user action. A request that already reached a provider cannot be recalled.

On Windows, 120 AI library tests passed, including denial before the first call, during each transcript section and during combination. Four isolated access tests, a controller cancellation test with a minimal store and four recovery tests passed. Desktop test targets compiled. The [recovery scenario](../../rust/e2e/hidden_desktop_recovery.py) holds mock replies through revocation, restores access and relaunches before retrying notes and tickets separately. Native execution of this scenario, real permission prompts and file-picker checks remain open.

Record the item ID, build or commit, environment, observed result and a link to the test or redacted report.
