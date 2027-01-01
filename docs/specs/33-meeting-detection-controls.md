# 33 · Meeting detection controls

Help people understand why there is no invitation, and let them temporarily or permanently mute suggestions.

## Acceptance

- [x] **HINT-01** Explain detection status locally, including off, snoozed, no signal, browser preview or unavailable controls, confirmation, dismissal and active session. Offer macOS Accessibility guidance without generating a system prompt.
- [x] **HINT-02** Provide a one-hour snooze and immediate resume. Snoozing withdraws the current offer, invalidates pending scans and never pauses or starts a meeting. Resume requires fresh confirmation.
- [x] **HINT-03** Save per-client exclusions with the local settings, preserve them on partial saves, and apply them before selecting a candidate. Excluding a browser covers its windows, not individual sites.
- [x] **HINT-04** Consider multiple eligible windows and browsers. An unconfirmed preview or excluded client cannot hide another confirmed call. Preserve the existing opt-out, privacy and rearm behavior.

## Verification

Replay mixed clients, preview and join, mute, dismissal, exclusions across restart, snooze and resume, and unavailable access. Verify no URL, page text, meeting title or participant data enters reports.

## Evidence

| ID | Owner | State | Build | Environment | Result |
| --- | --- | --- | --- | --- | --- |
| HINT-01–04 | Codex | Verified | [6dd1989 and de78c41](readiness-evidence.md) | Windows and macOS, development | [Detection checks](../../rust/e2e/hidden_desktop_detection.py) passed 22/22 on Windows. [Fixture checks](../../rust/e2e/hidden_desktop_diagnostics.py) verified fresh confirmation after snooze, a saved Chrome exclusion after restart and another eligible app. [Candidate tests](../../rust/crates/platform/src/meeting.rs) covered a mix of excluded, preview and joined windows. Mac packages exercised the lobby, join, snooze and resume. |

The [installed-device round](../../rust/TESTING.md#before-the-hardware-round) remains open for release sign-off.
