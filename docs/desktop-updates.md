# Desktop updates and recovery

[D5 decision](specs/README.md#decisions) · [Desktop evidence](specs/desktop-evidence.md) · [Distribution gates](specs/05-distribution.md)

## What users can do

Open **Settings → Updates**. The page identifies the installed version and platform. **Release notes** opens the project's public releases. **Check for updates** contacts GitHub when requested. The application never starts a downloaded program, replaces its running executable, or changes a meeting during an update check.

1. Read the signed notes and check the platform on **Download**. A missing, expired or invalid catalog leaves the installed copy alone. A build without a trusted release key reports this explicitly.
2. Download while continuing to work. The app checks the byte count and SHA-256, and checks the release again before handing off the file. If the connection fails, select **Check for updates** again, then **Download**. A retry starts from byte zero.
3. Choose **Show in folder**. This checks the catalog and file again. If a release was withdrawn, discard any copies you saved elsewhere. A previously copied file cannot be recalled.
4. Finish the meeting, save edits, close terminal sessions and quit. Back up the profile as described below. Verify the publisher in Windows or use the signed and notarized Mac app. Cancel if the publisher differs, the system warns, or the release has been withdrawn.

## Release procedure

The release maintainer owns the feed and rollback drill. Use the approved signing identities and packages from DIST-01 through DIST-04. Until those identities and a release public key are provisioned, source builds can read release notes but cannot install from the feed. Never ship debug fixture settings or use a test key in a release.

1. Keep the Ed25519 private key in the release signing environment, outside the repository. Pin the corresponding 32-byte raw public key as 64 hex digits in `COMMIT_BIRD_UPDATE_PUBLIC_KEY` **when compiling the app that will check for updates**. For rotation, distribute a transition build verified with the old key before switching the feed. If the signing key is compromised, stop the channel and distribute a replacement through an independently verified platform release.
2. Build stable `major.minor.patch` packages. Verify the actual installed architecture and publisher on the matching OS. Reconcile each digest with the installation report before signing the catalog. The Windows setup bootstrapper can differ from the installed executable in architecture. On Mac check the app, audio helper and speech helper with `lipo` and verify the stapled ticket. A signed target binds the exact tested bytes to the named platform.
3. Put the exact tested files beside `release.json`. Windows x64 uses `CommitBird-VERSION-Setup.exe`. Mac uses `CommitBird-VERSION-macos-aarch64.zip` or `CommitBird-VERSION-macos-x86_64.zip`. For clients built before the rename, also publish byte-identical aliases with the previous `MeetingCopilot-` and `Commitbird-` prefixes. Check each download against the same signed hash. Preserve the notarized app bundle in the archive. Include only targets that passed independent testing.
4. Supply a strictly increasing positive sequence across all releases and corrections, an expiry in UTC Unix seconds within 31 days, the version, plain-text notes, a withdrawal flag and the list of tested targets. The following example uses an illustrative expiry. Set a fresh expiry for each publication.

```json
{
  "sequence": 42,
  "expires": 1800000000,
  "version": "1.2.3",
  "withdrawn": false,
  "notes": "Fixes a problem reopening saved meetings.",
  "targets": ["windows-x86_64"]
}
```

5. Run `node scripts/sign-desktop-release.cjs /staging/release.json /secure/release-key.pem` in the offline signing environment. The tool reads the files in full, writes a new `desktop.json` without overwriting an existing one, and prints the public key. Verify that it matches the key in the installed release. Never upload the private key or local test files.
6. The stable GitHub release tag must be `vVERSION`. Upload packages first and the catalog last, then designate that stable release as latest. No installer URL comes from arbitrary feed text. Check the previous installed app against the published release on each supported machine. Refresh metadata with a new sequence before expiry even if the version stays the same.
7. Keep an authenticated prior installer for each platform. The app remembers the highest accepted sequence and payload fingerprint per profile. It rejects replay, altered metadata at the same sequence, unknown targets, wrong hashes, truncated transfers, future profile formats and downgrades. Downloaded installers remain in private storage under `updates`. Interrupted transfers leave no launchable partial package.

## Urgent fix and withdrawal

Pause promotion and notify the release owner. Publish a new signed catalog with a higher sequence, the affected version, `"withdrawn": true`, `"targets": []` and plain-text recovery instructions. Keep that metadata reachable via the latest release. Withdrawing just by deleting a GitHub asset can leave older metadata discoverable. Remove the bad package and any site download pin. Test a new check, a download in progress and a staged file before handoff. Publish the repaired build at a higher version and sequence after repeating the platform gates. The desktop has no background polling. Use the established release announcement channel to reach already affected users.

## Rollback drill

Use a disposable OS profile and a populated meeting history. Keep a record of version, publisher, package hash and profile format before and after the drill.

1. Quit completely. Preserve a private copy of the data folder, including hidden files. Windows uses `%APPDATA%\Commit Bird`. Mac uses `~/Library/Application Support/Commit Bird`. For upgrades, back up the active folder. If `Commit Bird` is absent, the app looks for `Commitbird` and then `Meeting Copilot`. Keep project checkouts and worktrees separately. Profile copies can contain transcripts and notes. Keep them local and protected. Credentials stay in the OS key store.
2. Save a named meeting with edited notes. Interrupt a download, reopen the installed version and compare the meeting and notes. Retry with the complete package. Check current, offline, wrong CPU, tampering, withdrawal and replay.
3. After a failed install, quit both versions. Preserve the affected profile separately. Use the last verified installer matching the old profile. If the format changed, restore the complete matching snapshot into a fresh data folder. Keep the newest verified update sequence when restoring an older snapshot. Never edit the marker to force an older build to start. Reconcile any edits since the snapshot from the preserved copy.
4. Launch, reopen the sample, verify notes and test the listening controls. A legacy profile without a marker has format 1. Builds with the guard stop on unreadable, unknown or newer markers before opening any stores. Older releases predating this guard cannot enforce it. Always pair a legacy rollback with its own backup.
5. Record both installer results and the comparison. A debug test using inert bytes exercises the verification path only. Release sign-off still requires the signed installation and recovery drill.

### Windows profile rehearsal

From `rust/`, run the [two-build test](../rust/e2e/windows_recovery.py) with a previous executable, a candidate executable and a local mock. Use two builds that support the desktop test interface. The test creates, edits and reopens a meeting on a hidden desktop. It uses a temporary profile and a local mock provider. It preserves the candidate folder separately during rollback, compares the complete meeting bytes and removes only temporary test data on exit. It does not run either installer.

```powershell
python -B e2e/windows_recovery.py previous/commitbird.exe candidate/commit-bird.exe target/debug/commit-bird-mock.exe
```

## Reference material

The design draws on [TUF metadata](https://theupdateframework.io/docs/metadata/) for signed target hashes, freshness and rollback checks. This is a single pinned-key design and implements no TUF root rotation or signature threshold. Platform sign-off follows [Microsoft signature verification](https://learn.microsoft.com/windows/win32/seccrypto/using-signtool-to-verify-a-file-signature) and [Apple notarization](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution).
