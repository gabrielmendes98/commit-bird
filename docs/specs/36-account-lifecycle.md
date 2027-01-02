# 36 · Production authentication and account lifecycle

[Launch plan](README.md) · [accounts](03-accounts.md) · [privacy](08-privacy.md)

Support verified sign-up, recovery, explicit profile linking and revocation on a shared computer. Keep local work accessible when hosted access stops.

## Acceptance

- [ ] **LOGIN-01** From the account page, allow a confirmed sign-out on every device. Cancel leaves all sessions intact. Revoke sessions and outstanding grants atomically, including older pending sign-ins. Leave other accounts and local work untouched.
- [ ] **LOGIN-02** Verify real confirmation and recovery mail, sign-in and switching after restart, locked Windows Credential Manager and Mac Keychain, deletion recovery and a revoked session during transcription.

## Test matrix

| Situation | Expected result |
| --- | --- |
| Fresh installation without a coding subscription | Local work opens. Choosing included transcription leads to browser sign-in. |
| Existing local profile and a confirmed address | Offer separate storage or explicit association. Switching accounts never attaches an old profile automatically. |
| Two devices, one pending login and a second account | Sign out everywhere on the first account. Both sessions, refresh credentials and the pending grant stop working. The other account stays signed in. |
| Pending speech when access ends | The provider result stays out of the revoked session. A later sign-in shows usage once. |
| Lost network during confirmation | Show an uncertain result, allow retry and ask for a new login on expiry. Never claim all devices signed out without confirmation. |
| Real sender and credential stores | Test code expiry, resend, reset, sign-out, interrupted deletion and restart with the native vault locked and unlocked. |

The scope of global sign-out is Commit Bird. It does not delete local history or change a GitHub, Claude Code or Codex login.

## Verification and release decision

Use [account evidence](account-evidence.md) and a pair of disposable accounts. Record the affected device count and observed state, never a token or real address.

Track development checks and external sign-off separately in [beta verification](beta-evidence.md).
