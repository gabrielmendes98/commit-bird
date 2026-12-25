# DIST · Trusted Windows and macOS distribution

[Technical launch plan](README.md) · [Source checklist](https://github.com/gabrielmendes98/commit-bird/blob/e258e97d459749e544767d5dea5bb64b401bef4c/TODO.md#L56-L69)

## Starting point

Windows already has an NSIS packager, signing scripts and a clean-runner test. macOS has a bundle packager and native helpers. Preview builds are useful rehearsal material. Release evidence must refer to the exact signed files offered for download.

Begin preview packaging alongside APP-01. Final signing depends on D1, D5 and publisher-managed credentials. Keep platform enrollment, purchases and production publishing separate from this draft.

## Acceptance criteria

- [ ] **DIST-01 · Windows signing** — Sign and timestamp the desktop executable, embedded uninstaller and final installer with the approved publisher identity. Verify the publisher, version and signature for all three. A missing or invalid identity stops a release build.
- [ ] **DIST-02 · Windows installation** — Run the signed candidate through the clean Windows workflow and retain the `.tested.json` report. Download through a normal browser as a standard user, install, launch, record warnings, remove and relaunch after reinstall. Match the downloaded file hash to the report.
- [ ] **DIST-03 · Mac signing** — Use the approved Developer ID, stable bundle identity, hardened runtime, entitlements and timestamps. Validate the main app and each bundled executable. A temporary signature cannot pass the release job.
- [ ] **DIST-04 · Mac notarization** — Submit every supported package architecture, staple the ticket and verify Gatekeeper acceptance. Test the browser download on a clean Mac, including offline launch, permission prompts, Keychain and login items.
- [ ] **DIST-05 · Runtime inventory** — Record version, architecture, license and inclusion of Swift, Node, Cursor and optional room helpers. Launch each included helper without development tools installed. Excluded features must not advertise unusable actions.
- [ ] **DIST-06 · Upgrade and removal** — On each supported OS install a prior build, upgrade, interrupt and retry, repair or reinstall, then uninstall. Exercise the rollback documented in APP-07. Record residual data and any user choices.
- [ ] **DIST-07 · User data continuity** — Compare a seeded profile before and after upgrade. Reopen meetings, boards, saved answers and settings. Verify provider access and permission behavior without exporting secrets. Test compatibility before offering a downgrade.

## How to verify

For each build capture commit, version, OS, architecture, public filename, checksum, signing result, clean-machine report and upgrade source. Use the [Windows release procedure](../windows-release.md) and [macOS build guide](../../rust/README.md) with disposable profiles. Keep preview and signed evidence separate. WEB-02 consumes only artifacts that passed these checks.

## Implementation references

[Windows workflow](../../.github/workflows/windows-installer.yml) · [Windows signer](../../scripts/sign-windows.cjs) · [Installer test](../../scripts/test-windows-installer.ps1) · [Mac packaging](../../scripts/package-rust-mac.cjs) · [Swift helpers](../../native/)

## Evidence

**DIST-05 · Partial.** [Helper staging](../../scripts/stage-cursor-helper.cjs) writes `runtime-inventory.json` in the packaged `cursor-helper` directory. [Inventory verification](../../scripts/helper-inventory.cjs) runs with the bundled Node executable during the Windows clean installation and Mac bundle checks. It compares the packaged platform, architecture, Node version, dependency names, nested versions and declared license information, checks for the Node license and verifies the architecture-specific SDK. The `review` list flags missing declarations and missing license notices for manual inspection. A matching inventory does not establish distribution rights.

The [inventory tests](../../tests/helper-inventory.test.cjs) exercise missing notices and runtime licensing, incompatible native package identity, version changes and private manifest fields. Record the Swift toolchain and native helper evidence separately. Review license obligations before publishing signed packages. The [runtime inventory follow-up](desktop-evidence.md#runtime-inventory-follow-up--f725dcd) found one review entry on both Windows and Mac. In the Windows checkout, `@cursor/sdk-win32-x64` 1.0.18 references a missing `LICENSE.md`. The parent `@cursor/sdk` includes a notice. Confirm the applicable terms for each native binary before resolving the finding.

The [preview on c6ae394](https://github.com/gabrielmendes98/commit-bird/actions/runs/51831864320/job/160242330274) stopped at the private file check before the installer test. A Windows reproduction with `npm ci --omit=dev` found a test server key in `node-gyp` 8.4.1 at `test/fixtures/server.key`. Both bundles now [omit that dependency’s test directory](../../tests/helper-inventory.test.cjs) and keep its runtime and license. The preview still rejects key files. On 25 December 2026, staging with the pinned Windows x64 Node 22.24.0 verified 133 packages, the four synthetic SDK files and the preview scan of all 2,920 staged files. The [Apple silicon preview on `83b34ce`](https://github.com/gabrielmendes98/commit-bird/actions/runs/51833179060/job/160246511706) verified the four-file SDK layout, all 133 packages and 15 launch checks. Local speech reported unsupported. The native SDK license review remains open on both platforms.

**DIST-02 · Unsigned baseline.** On `cbc5b2e` the [Windows preview and clean installation](https://github.com/gabrielmendes98/commit-bird/actions/runs/51829699781) passed with SHA-256 `8c0735a7ce2cf5e796cf4b8c0648caf5cec06d11866f9b94a0d270dfa6ba5ad9`. The installed SDK loaded, the inventory found 133 packages and one license review entry, and neither runner changed tracked files. This predates the repair test.

**DIST-06 and DIST-07 · Windows preview.** On a clean account the [installer check](../../scripts/test-windows-installer.ps1) seeds [four synthetic files](../../scripts/windows-profile-fixture.ps1) in the roaming Commit Bird profile. It removes the newly installed icon, runs setup again and verifies that the original icon is restored. It then removes, reinstalls and removes the same version. It checks the four file hashes at each stage and exercises the installed SDK, onboarding, shortcut and registration on both cycles. The [fixture test](../../tests/windows-profile-fixture.ps1) passed on Windows on 25 December 2026, including refusal to overwrite an existing profile and detection of changed and missing settings. The [hosted preview on `83b34ce`](https://github.com/gabrielmendes98/commit-bird/actions/runs/51833152316/job/160252583129) passed this sequence with installer SHA-256 `42cc4733cc4fe3130d83be0cb48fff48bba3e57f66471b3fc7a3d9558b8ae3c0`. Both removals preserved all four files. The [build](https://github.com/gabrielmendes98/commit-bird/actions/runs/51833152316/job/160246428014) checked 2,922 uncompressed inputs, the finished installer and the four synthetic SDK files. Both runners reported zero tracked changes.

This checks preservation of the files on disk. The onboarding screenshot uses sample data. Separate checks remain for reading the seeded data back through the app, upgrades from earlier versions, interrupted upgrades, signed rollback, vault and permission continuity, and macOS.

Record the item ID, build or commit, environment, observed result and a link to the test or redacted report.
