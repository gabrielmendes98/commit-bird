# AUTH · Product accounts and local profiles

[Technical launch plan](README.md) · [Source checklist](https://github.com/gabrielmendes98/commit-bird/blob/e258e97d459749e544767d5dea5bb64b401bef4c/TODO.md#L39-L43)

## Starting point

The desktop already supports local data, GitHub identities, AI keys and CLI sessions. A product account adds a separate identity. Signing in must never silently claim local meetings or change a GitHub account.

Coordinate the API-05 contract and D3 profile rules before connecting a real provider. Use disposable accounts and profiles for testing.

## Acceptance criteria

- [ ] **AUTH-01 · Account lifecycle** — Verify signup, address verification, sign-in, sign-out and password or account recovery. A reused or expired link fails safely and can be replaced. Sign-out clears access on this device.
- [ ] **AUTH-02 · Native sign-in** — Open the system browser using authorization code with PKCE. Bind the callback to its initiating request and app instance. Reject wrong state and replay. Test cancel, timeout, app restart and a second concurrent sign-in.
- [ ] **AUTH-03 · Secret storage** — Refresh credentials persist only in Windows Credential Manager or macOS Keychain. Test unavailable storage, a locked vault and restart. No token appears in settings, command lines, URLs retained in logs or diagnostics.
- [ ] **AUTH-04 · Refresh and revoke** — Handle expired sessions, network loss and revocation. Concurrent actions share a refresh. Revocation prevents further hosted access and the app explains how to sign back in.
- [ ] **AUTH-05 · Existing profiles** — Offer a clear choice to keep an existing profile separate or associate it. Cancel leaves files and credentials intact. Switching accounts or returning to the first account restores only the intended history, settings and projects. Repeat with a [migrated profile](13-workspace-removal.md).
- [ ] **AUTH-06 · Account deletion** — Preview consequences for subscription, hosted data and local files. Cancel has no effect. Confirming follows the agreed retention policy, revokes sessions on all devices and reports any incomplete steps. Repeat requests are safe.
- [ ] **AUTH-07 · Onboarding and Settings** — Apply [required permission checks](17-permission-onboarding.md) before opening the sample or normal app screens. Explain when sign-in, a plan or provider keys are needed. Show the product identity separately from GitHub, Codex and other providers.

## How to verify

Run the same sequence on both operating systems with an empty profile, an existing local profile and a shared machine. Start as A, cancel adoption, sign in as B, restart, then return as A. Check local data and billing ownership after every transition. Repeat with expired credentials. Use disposable OS accounts for native vault tests because a test data-directory override bypasses the real vault.

## Implementation references

[Onboarding](../../docs/commit-bird-onboarding.md) · [Settings](../../rust/crates/app/src/ui/settings/) · [Profile paths](../../rust/crates/core/src/paths.rs) · [Native secrets](../../rust/crates/platform/src/secrets.rs)

## Evidence

**AUTH-05 · Profile compatibility.** The [account round trip](13-workspace-removal.md#evidence) exercises legacy desktop data with separate account and guest folders. An unavailable destination, changed owner, damaged ownership record or incompatible target version stops activation before the saved login changes. Existing markers survive competing creation attempts. See the [client tests](../../rust/crates/app/src/account/client/tests.rs) and [format tests](../../rust/crates/app/src/profile.rs).

**AUTH-05 · 25 December 2026.** Settings and onboarding check for unsaved edits when you confirm a profile choice, sign out or delete the account. [Account controls](../../rust/crates/app/src/account.rs) wait for meetings, agents, notes, file imports, terminal startup, worktree changes, queued ticket moves, invitations, writes and reviews. While the request runs, the desktop hides the old profile and blocks new work. A failed request releases the lock and requires fresh confirmation for deletion. A usage refresh leaves the desktop available.

Five [transition tests](../../rust/crates/app/src/account/transition_tests.rs) passed in an isolated Windows harness using the production guards and test doubles for the window and services. All desktop targets passed Cargo check and Clippy completed with existing warnings. Keep the full application, account round trip, unsaved form and native vault checks open on both systems.

**AUTH-04 · Windows development build.** Eight [desktop account tests](../../rust/crates/app/src/account/client/tests.rs) passed, including dropped connections, revocation, a late reply after sign-out and locked credential cleanup. The opt-in desktop session check runs with the [API contract](../../service/tests/contract.py) to verify simultaneous refresh and included speech. [Sign-in recovery](../troubleshooting.md#i-cant-sign-in-or-the-code-expired) covers reconnection and expired credentials. Repeat with the hosted service and native stores on both platforms.

[Free beta accounts and transcription](account-evidence.md) records local verification, data handling and remaining hosted checks.

Record the item ID, build or commit, environment, observed result and a link to the test or redacted report.
