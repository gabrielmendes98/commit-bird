# 32 · Guided diagnostics

Provide a permanent self-paced alternative to the separate test window. Use Settings → Diagnostics on either desktop.

## Acceptance

- [ ] **DIAG-01** Run a local readiness check without starting capture or contacting a provider. Show independent microphone and output availability, configured speech and assistant state, and detection status. Distinguish configuration from live verification.
- [ ] **DIAG-02** Provide an explicit local headset test with independent level readings, guided disconnect, countdown, reconnect and speech confirmation. Stop on cancel, timeout, navigation, capture start or dismissal. Discard frames. Do not write a meeting.
- [ ] **DIAG-03** Provide a focused mouse check for Back, Forward, secondary click and dismissal. Show progress and prevent test clicks from navigating away or changing user data. Stop intercepting events when the test ends.
- [ ] **DIAG-04** Offer a preview and manual local export using a fixed set of safe categories. Exclude device names and IDs, user or project details, URLs, keys, audio, meeting text, and raw errors. Preserve the existing support report.

## Verification

Exercise both success and incomplete states. Leave Settings mid-check. Verify an exported report contains only previewed fields, and a failed test never claims a pass. Physical mouse and headset validation is separate.
