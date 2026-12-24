# Stealth compatibility

The Rust workspace, overlay and companion use the system window-sharing request. On macOS this is the legacy `NSWindow.sharingType` flag. On Windows it is `SetWindowDisplayAffinity` with a monitor-only fallback on older systems. A failed toggle rolls back the affected windows and surfaces the failure. Leaving stealth restores workspace access even after a native error.

A successful flag change proves only that the system accepted the request. A receiver can still see protected content, especially on ScreenCaptureKit. Validate independently for each OS version and sharing application. The AppKit diagnostic in [probe_appkit.m](../rust/crates/platform/examples/probe_appkit.m) checks window state without recording any pixels.

## Receiver checks

Use a disposable meeting and synthetic content. Watch from a second computer. Repeat each combination for the Windows and macOS builds under test. Mark unavailable sharing targets as unavailable and leave untested results blank.

| Sharing app | Full display | Application window | Browser tab |
| --- | --- | --- | --- |
| Google Meet | | | |
| Slack | | | |
| Microsoft Teams | | | |

1. Record the OS, client or browser version, app build and sharing target. Verify that the receiver can see the intended shared content.
2. Compare the workspace, overlay and companion with stealth off and on. Observe a streaming answer, movement, opacity changes and hide or show commands. Record which surfaces remain visible and whether any blank areas appear.
3. Exit stealth and confirm the workspace is reachable. Repeat after changing displays or sharing targets.

Native permission prompts and system selection tools are outside the app's window controls. A check on one sharing target cannot establish what another receiver sees. See [desktop tests](../rust/TESTING.md) for the other hardware checks.
