# APP · Desktop compatibility and updates

[Technical launch plan](README.md) · [Source checklist](https://github.com/gabrielmendes98/commit-bird/blob/e258e97d459749e544767d5dea5bb64b401bef4c/TODO.md#L21-L25)

## Starting point

The native apps share a Rust workspace. Existing packaging and preview builds establish a starting point. The first release needs a tested support matrix and a way to recover from a bad update.

Start with APP-01 and APP-06. Record platform choices in D1 and update policy in D5 in the [decision table](README.md#decisions). Use the signed builds from DIST-02 and DIST-04 for final update tests.

## Acceptance criteria

- [ ] **APP-01 · Windows support** — Record the Windows 10 and 11 x64 builds tested. On a fresh profile, open the app, configure transcription, capture a sample, save and reopen it. Document exclusions and any blocked environments.
- [x] **APP-02 · Mac architectures** — For Apple Silicon and Intel, record native build, launch and helper results separately. Document the app minimum of macOS 13 and which architectures are actually offered.
- [ ] **APP-03 · Transcription fallback**
  - [x] On macOS below 15, explain the microphone limitation. Below 26 or without a local speech model, show supported choices before capture. On Windows with no keys, offer setup and retry for customers using their own providers. Switching to a cloud provider requires an explicit selection.
  - [ ] Test the proposed free transcription path on both platforms without a coding subscription. See [backend dependencies and tests](desktop-evidence.md#included-transcription--app-03).
- [x] **APP-04 · Room helper** — For each included platform, install the packaged helper and prove two users can join and reconnect. If rooms are excluded, omit the join action and site promise. Link WORK-09 evidence.
- [x] **APP-05 · Unattended agents** — In a standard install, local listening works and there is no way to send an agent from onboarding, settings, meeting controls or tray. Existing meeting history remains readable. Any opt-in distribution needs separate verification.
- [x] **APP-06 · Reconcile issues** — Map each of [issues 1 through 8](https://github.com/gabrielmendes98/commit-bird/issues) to WORK criteria and a reproducible result. For every outstanding gap record its owner and next test. Provide evidence before proposing closure.
- [ ] **APP-07 · Safe updates** — Verify update authenticity and architecture before replacing files. Reject tampered or incompatible packages. Interrupt an upgrade, retry and recover the previous working app or restore a compatible profile. Never silently open newer data with an incompatible binary.
- [x] **APP-08 · Update discovery** — From the app, find the installed version, release notes, update availability and correct download. Test current, newer, offline and withdrawn releases. Document the urgent fix path.

## How to verify

Use a row per platform, OS build, architecture and transcription provider. Record the installer hash, helper versions, devices, result and any unsupported capability. Label unsupported combinations explicitly. Run the same install with a populated profile for the upgrade cases.

| Candidate configuration | First check | What must be explicit |
| --- | --- | --- |
| Windows 10 and 11 x64 | System audio and mic | Provider setup on a clean machine |
| macOS 13–14 | Launch and system audio | Mic and local speech limits |
| macOS 15 | Mic and system audio | Local speech requires macOS 26+ |
| macOS 26+ | Local speech with and without its model | User choice if unavailable |

These are candidate configurations. See the [observed results](desktop-evidence.md) before making platform claims.

## Implementation references

[Desktop prerequisites](../../README.md) · [Platform services](../../rust/crates/platform/src/) · [Transcription](../../rust/crates/ai/src/stt.rs) · [Meeting sources](../../rust/docs/MEETINGS.md) · [Voice rooms](../../rust/docs/ROOMS.md)

## Evidence

[Free beta accounts and transcription](account-evidence.md) records local verification, data handling and remaining hosted checks.

See the [desktop test report and issue map](desktop-evidence.md) and [release and rollback procedure](../desktop-updates.md). Open rows still have an evidence gap.
