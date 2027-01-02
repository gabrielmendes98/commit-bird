# 41 · Privacy, consent and retention

[Launch plan](README.md) · [privacy](08-privacy.md) · [accounts](03-accounts.md)

Explain what leaves the device before capture, export or provider use. Align the published policy with the implemented data paths.

## Acceptance

- [ ] **DATA-01** Record purpose, destination, lifetime and deletion behavior for audio, transcripts, prompts, private notes, credentials, billing and backup copies. Preserve explicit start and stop controls.
- [ ] **DATA-02** Test denied permission, canceled upload, opt-out, deletion, redacted logs and recovery copies. Verify receiver-side sharing visibility. Publish reviewed terms, consent guidance and support contact.

## Review procedure

Trace a fictional meeting through capture, recognition, private notes, an AI question, export, account deletion and a restored backup. Compare local speech, a personal cloud provider and included speech. Verify an unselected provider receives no request. Check which material a second participant can see in a screen share.

Compare each observed field with the retention schedule. Record who can access it, what removes it, whether existing exports survive and how deletion is honored after a restore. Hold rollout if published claims contradict observed behavior.

## Verification and release decision

Attach a redacted data-flow review, retention schedule, deletion timing and policy versions.

Pending. Record the owner, candidate, environment, test outcome and any exception before sign-off.
