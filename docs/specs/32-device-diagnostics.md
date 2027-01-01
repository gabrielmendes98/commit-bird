# 32 · Guided diagnostics

Provide a permanent self-paced alternative to the separate test window. Use Settings → Diagnostics on either desktop.

## Acceptance

- [x] **DIAG-01** Run a local readiness check without starting capture or contacting a provider. Show independent microphone and output availability, configured speech and assistant state, and detection status. Distinguish configuration from live verification.
- [x] **DIAG-02** Provide an explicit local headset test with independent level readings, guided disconnect, countdown, reconnect and speech confirmation. Stop on cancel, timeout, navigation, capture start or dismissal. Discard frames. Do not write a meeting.
- [x] **DIAG-03** Provide a focused mouse check for Back, Forward, secondary click and dismissal. Show progress and prevent test clicks from navigating away or changing user data. Stop intercepting events when the test ends.
- [x] **DIAG-04** Offer a preview and manual local export using a fixed set of safe categories. Exclude device names and IDs, user or project details, URLs, keys, audio, meeting text, and raw errors. Preserve the existing support report.

## Verification

Exercise both success and incomplete states. Leave Settings mid-check. Verify an exported report contains only previewed fields, and a failed test never claims a pass. Physical mouse and headset validation is separate.

## Evidence

| ID | Owner | State | Build | Environment | Result |
| --- | --- | --- | --- | --- | --- |
| DIAG-01–04 | Codex | Verified | [6dd1989 and de78c41](readiness-evidence.md) | Windows and macOS, development | The [Windows diagnostics suite](../../rust/e2e/hidden_desktop_diagnostics.py) passed 29/29 across specs 30, 32 and 33, including early exit, mouse capture and report export. [Guide tests](../../rust/crates/app/src/ui/settings/checks/headset.rs) checked the full countdown, early return, missing playback, timeout and fresh speech. The packaged Mac desktop exercised inventory and simulated mouse input. |

The [installed-device round](../../rust/TESTING.md#before-the-hardware-round) remains open for release sign-off.
