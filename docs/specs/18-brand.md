# BRAND · Commitbird identity and migration

[Technical launch plan](README.md) · [Launch checklist](../../TODO.md#decide-what-the-first-paid-release-promises)

## Identity

| Surface | Decision |
| --- | --- |
| Public company and product name | **Commitbird** |
| Official company website | [commitbird.com](https://commitbird.com) |
| Canonical production origin | `https://commitbird.com` |
| Visual identity | Keep the existing [Kite bird](../../brand/kite/bird.svg) and gold palette. Update the wordmark to read **Commitbird**. |

Use **Commitbird** in prose, app labels and page titles. Use **commitbird.com** when displaying the web address. Kite remains the name of the artwork. Use the verified legal entity and publisher details wherever billing, legal documents or code signing require them.

The name and website are decided. Domain control, deployment, email delivery and the software migration each need their own evidence.

## Acceptance criteria

- [ ] **BRAND-01 · Name inventory** — Find every use of Meeting Copilot, MeetingCopilot, meeting-copilot, Copilot, Commitbit and Kite. Classify each as public copy, artwork, a compatibility identifier, a third-party name or historical evidence. Record the intended change or reason to retain it. Confirm the launch-market name review with the company owner.
- [ ] **BRAND-02 · Wordmark and icon** — Replace the outlined lettering in the [wordmarks and logo combinations](../../brand/kite/README.md). Check the bird at small tray sizes, the full logo on light and dark surfaces and both appearances in [Auto](16-appearance.md). Verify accessible names, favicon and sharing artwork.
- [ ] **BRAND-03 · Desktop app** — Show Commitbird in onboarding, permissions, title bar, Settings, tray, floating overlay, notifications, exported templates and error messages on Windows and macOS. Preserve user-authored meeting titles, transcripts, notes, repository names and terminal output verbatim.
- [ ] **BRAND-04 · Company website** — Update the [landing page](../../site/src/LandingPage.tsx), prerendered HTML, page titles, descriptions, canonical links, sharing previews and product screenshots. Test signed-out visits on desktop and mobile, including a visit without JavaScript. Confirm links to support, sign-in, billing and downloads reach the intended destinations.
- [ ] **BRAND-05 · Packages and updates** — Use Commitbird for installed app names, shortcuts, installers and public downloads. Coordinate executable names, helper paths, release assets and update catalogs. Prove an existing client can reach a verified upgrade and a new client can verify its next release. Keep compatible filenames during the transition where older clients require them.
- [ ] **BRAND-06 · Domain and email** — Confirm control of `commitbird.com`, renewal responsibility and access recovery. Verify DNS and HTTPS. Redirect HTTP and `www` to the canonical origin while preserving paths and query strings. Test the published support address in both directions. Exercise sign-in, verification, recovery and billing returns with exact approved destinations and separate staging settings. Cross-check [WEB-04](09-website.md).
- [ ] **BRAND-07 · Existing installations** — Upgrade a populated Meeting Copilot profile on Windows and macOS. Verify saved meetings, edits, settings, projects, ticket links, provider credentials and permission state. Interrupt migration, retry and restore a compatible backup. Repeating the upgrade must produce one usable profile, with no duplicate data or cross-account access. Coordinate with [profile migration](13-workspace-removal.md) and [permission onboarding](17-permission-onboarding.md).
- [ ] **BRAND-08 · Release audit** — Update current guides, support templates, tests, CI, build scripts and download instructions. Run the name inventory again and explain any retained legacy identifiers. Check links from an installed app and the public site. Record the tested builds, website revision, outcomes and rollback instructions.

## Migration and verification

1. **Inventory before renaming.** Start with the search below. Preserve historical commit links and provider names. Keep the existing GitHub repository URLs until a repository move is verified.

   ```sh
   git grep -inE 'meeting[ _-]?copilot|copilot|commitbit|kite' -- .
   ```

2. **Separate labels from stored identifiers.** The [profile path](../../rust/crates/core/src/paths.rs) and [credential service](../../rust/crates/platform/src/secrets.rs) use the old name. Keep them stable unless a tested migration is needed. Check the [Windows installer](../../scripts/commitbird.nsi) and [Mac bundle identifiers](../../scripts/package-rust-mac.cjs) before changing upgrade or permission behavior.
3. **Test the release chain.** The [desktop updater](../../rust/crates/app/src/updates/catalog.rs), [catalog signer](../../scripts/sign-desktop-release.cjs), [Windows release connector](../../scripts/connect-windows-release.ps1) and [site](../../site/src/lib/env.ts) derive filenames independently. Verify the published filename, architecture, byte count and digest agree at each step. Follow the [update and recovery procedure](../desktop-updates.md).
4. **Verify a clean install and an upgrade separately.** Use disposable profiles on Windows x64, Intel Mac and Apple silicon. Compare saved meeting contents before and after upgrade and rollback. Verify credential access without recording secrets. Attach the [distribution results](05-distribution.md) and the [website checks](09-website.md#how-to-verify).

## Evidence

The product owner selected Commitbird and `commitbird.com` on 24 December 2026. [Decision D9](README.md#decisions) records that choice. The checks below apply to the Commitbird implementation following `5cc8166`, version `0.1.0`, on Windows x64. The remaining release checks stay open.

| Scope | Implementation and evidence |
| --- | --- |
| BRAND-01, BRAND-08 | The desktop, site, release scripts and current guides use Commitbird. Keep the existing GitHub URLs, board labels and issue markers, environment variables, bundle IDs, single-instance locks, startup registration, credential service and installer upgrade key. These connect existing installs, clients and repositories. Historical test records retain their original artifact names. Kite still names the artwork. |
| BRAND-02, BRAND-03 | Checked the [wordmark and icon sizes](../../brand/kite/identity.png), the three [themes](../../brand/kite/screens/) and the [Windows workspace](../kite-workspace.md) with fictional data. The app, core, AI and platform test runs passed 742 tests. The pull request test group was filtered on this host and one app test was ignored. |
| BRAND-04 | The site build, type check, download tests and formatting checks for the changed files passed. Local Chromium checks covered 390, 1280 and 1440 px widths, reduced motion, replay, the gallery, decision trail and a script-free visit. The [demo](../../site/src/components/Cinema.tsx) keeps its gold background without the payment cards. |
| BRAND-05, BRAND-07 | Nine Node tests and 25 [Windows update checks](../../rust/e2e/hidden_desktop_updates.py) passed. The [recovery test](../../rust/e2e/windows_recovery.py) passed 9 checks with disposable data, including opening edited notes with the renamed executable and rolling back. The profile and session path tests cover existing folders separately. The installer script compiled with a test payload. |

Before release, verify native macOS packages, signed upgrades on both platforms, live credentials and permissions, company domain control and the published site. Use the [rollback procedure](../desktop-updates.md) if the earlier build needs to be restored.
