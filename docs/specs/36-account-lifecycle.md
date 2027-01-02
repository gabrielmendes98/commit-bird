# 36 · Production authentication and account lifecycle

[Launch plan](README.md) · [accounts](03-accounts.md) · [privacy](08-privacy.md)

Support verified sign-up, recovery, explicit profile linking and revocation on a shared computer. Keep local work accessible when hosted access stops.

## Acceptance

- [ ] **LOGIN-01** From the account page, allow a confirmed sign-out on every device. Cancel leaves all sessions intact. Revoke sessions and outstanding grants atomically, including older pending sign-ins. Leave other accounts and local work untouched.
- [ ] **LOGIN-02** Verify real confirmation and recovery mail, sign-in and switching after restart, locked Windows Credential Manager and Mac Keychain, deletion recovery and a revoked session during transcription.

## Verification and release decision

Use [account evidence](account-evidence.md) and a pair of disposable accounts. Record the affected device count and observed state, never a token or real address.

Track development checks and external sign-off separately in [beta verification](beta-evidence.md).
