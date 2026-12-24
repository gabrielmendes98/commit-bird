# BRAND · Commit Bird identity and migration

[Technical launch plan](README.md) · [Launch checklist](../../TODO.md#decide-what-the-first-paid-release-promises)

## Identity

| Surface | Name |
| --- | --- |
| Product and company in text, window titles, permissions and the wordmark | **Commit Bird** |
| Release assets, macOS bundles and component names | `CommitBird`, `CommitBird.app`, `CommitBird Speech.app` |
| Packages, binaries, directories and web assets | `commit-bird`, `commit-bird.exe`, `commit-bird-mock` |
| Rust names and environment variables | `commit_bird_*` and `COMMIT_BIRD_*` |
| Website and canonical origin | [commitbird.com](https://commitbird.com) and `https://commitbird.com` |

Keep the bird silhouette and gold palette. Use the verified legal entity and publisher where required. The current repository is [gabrielmendes98/meeting-copilot](https://github.com/gabrielmendes98/meeting-copilot). Change repository URLs only when the new location and release assets are available.

## Tracker

The source baseline is `4adae13`. Use the acceptance IDs for launch sign-off. Record dated evidence for the build or revision tested, then check the matching criterion once its remaining checks pass.

| Task | Scope | State | Evidence or next check |
| --- | --- | --- | --- |
| BRAND-01 | Inventory and naming | In progress | Source and filename audit complete. Company owner to confirm the launch-market name review. |
| BRAND-02 | Artwork and exports | In progress | Reviewed the [wordmark and palette](../../brand/commit-bird/identity.png) and [social preview](../../site/public/commit-bird.png). All three theme captures refreshed. Verify tray rendering on each OS. |
| BRAND-03 | Desktop and helpers | In progress | Windows and Mac debug builds run. Check installed windows, permissions and tray on both platforms. |
| BRAND-04 | Site and product tour | In progress | Local production build, downloads, type check and browser checks passed with the new screenshots. Verify published destinations. |
| BRAND-05 | Distribution and updates | In progress | Local catalog and filename tests passed. Exercise the signed installer, package and download paths for old and new clients. |
| BRAND-06 | Domain and email | Open | Confirm domain ownership, production routing and support mail. |
| BRAND-07 | Existing installations | In progress | Both previous Windows executables passed the profile recovery drill. Verify installed upgrades, credentials and rollback on both platforms. |
| BRAND-08 | Guides, automation and audit | In progress | Local links, scripts and artwork paths checked. Re-run the packaged desktop suites and compare the published site and guides. |

## Acceptance criteria

- [ ] **BRAND-01 · Name inventory** — Find every use of Meeting Copilot, MeetingCopilot, meeting-copilot, Copilot, Commitbird, Commitbit and Kite. Classify each as public copy, artwork, a compatibility identifier, a third-party name or historical evidence. Record the intended change or reason to retain it. Confirm the launch-market name review with the company owner.
- [ ] **BRAND-02 · Wordmark and icon** — Replace the outlined lettering in the [wordmarks and logo combinations](../../brand/commit-bird/README.md). Check the bird at small tray sizes, the full logo on light and dark surfaces and both appearances in [Auto](16-appearance.md). Verify accessible names, favicon and sharing artwork.
- [ ] **BRAND-03 · Desktop app** — Show Commit Bird in onboarding, permissions, title bar, Settings, tray, floating overlay, notifications, exported templates and error messages on Windows and macOS. Preserve user-authored meeting titles, transcripts, notes, repository names and terminal output verbatim.
- [ ] **BRAND-04 · Company website** — Update the [landing page](../../site/src/LandingPage.tsx), prerendered HTML, page titles, descriptions, canonical links, sharing previews and product screenshots. Test signed-out visits on desktop and mobile, including a visit without JavaScript. Confirm links to support, sign-in, billing and downloads reach the intended destinations.
- [ ] **BRAND-05 · Packages and updates** — Use Commit Bird for display names and shortcuts. Use CommitBird for release filenames. Coordinate executable names, helper paths, release assets and update catalogs. Prove an existing client can reach a verified upgrade and a new client can verify its next release. Keep compatible filenames during the transition where older clients require them.
- [ ] **BRAND-06 · Domain and email** — Confirm control of `commitbird.com`, renewal responsibility and access recovery. Verify DNS and HTTPS. Redirect HTTP and `www` to the canonical origin while preserving paths and query strings. Test the published support address in both directions. Exercise sign-in, verification, recovery and billing returns with exact approved destinations and separate staging settings. Cross-check [WEB-04](09-website.md).
- [ ] **BRAND-07 · Existing installations** — Upgrade populated profiles from both previous names on Windows and macOS. Verify saved meetings, edits, settings, projects, ticket links, provider credentials and permission state. Interrupt migration, retry and restore a compatible backup. Repeating the upgrade must produce one usable profile, with no duplicate data or cross-account access. Coordinate with [profile migration](13-workspace-removal.md) and [permission onboarding](17-permission-onboarding.md).
- [ ] **BRAND-08 · Release audit** — Update current guides, support templates, tests, CI, build scripts and download instructions. Run the name inventory again and explain any retained legacy identifiers. Check links from an installed app and the public site. Record the tested builds, website revision, outcomes and rollback instructions.

## Compatibility and verification

| Retained reference | Reason and verification |
| --- | --- |
| `Meeting Copilot` and `Commitbird` profiles and session folders | [Profile lookup](../../rust/crates/core/src/paths.rs) checks the current name first, then the compact name, then the original name. Test each separately. Keep existing folders in place, including for rollback. |
| `Meeting Copilot` credential service and login item, `MeetingCopilot` lock and uninstall key | Preserve access to existing secrets, startup settings and single-instance protection. [Platform constants](../../rust/crates/platform/src/lib.rs) · [Windows installer](../../scripts/commit-bird.nsi) |
| macOS bundle IDs under `dev.gabrielocc.meeting-copilot` | Keep the app and helpers associated with their existing permission identities. Confirm permissions on signed upgrades. [Mac packager](../../scripts/package-rust-mac.cjs) |
| `COPILOT_*` and `MEETING_COPILOT_*` | Accept prior configuration and signing inputs. New names take precedence. Exclude all three prefixes from child terminals. [Configuration](../../rust/crates/core/src/config.rs) · [Terminal environment](../../rust/crates/term/src/environment.rs) |
| GitHub issue labels and markers, `copilot/session-*`, room IDs, guest passes and protocol topic | Preserve compatibility with shared boards, existing checkouts and connected clients. [Board protocol](../../rust/crates/core/src/workbench/sharing.rs) · [Room tokens](../../rust/crates/rooms/src/token.rs) |
| Historical reports and repository links | Keep existing evidence and URLs resolvable. Preserve user-created content verbatim. |

1. Search tracked and new source files and filenames for the previous names. Review generated artwork and screenshots visually as well as searching text. Check the inventory above against every remaining match.
2. Run the Rust workspace tests, root Node tests, site build and download tests. Verify the installer, [updater](../../rust/crates/app/src/updates/catalog.rs), [catalog signer](../../scripts/sign-desktop-release.cjs), [Windows connector](../../scripts/connect-windows-release.ps1) and [site](../../site/src/lib/env.ts) agree on each filename and hash.
3. Publish identical bytes under the legacy artifact names when serving older clients. Test the old and new download paths with the [update procedure](../desktop-updates.md). A case-insensitive filesystem may need separate staging folders for the two capitalizations.
4. On Windows x64, Intel Mac and Apple silicon, use separate disposable profiles for clean install, upgrades and rollback. Check edited meetings, credentials, startup, permissions and project links. Attach [distribution evidence](05-distribution.md) and [website checks](09-website.md#how-to-verify).

## Evidence

### Current rename · 24 December 2026

- **Desktop** · On macOS, `cargo test --locked --workspace --offline --no-fail-fast` from `rust/` passed 999 tests with one ignored. The debug executable built and the Swift helpers passed signature verification with local ad-hoc signing. macOS read the new 1024 px icon. The [Mac packager](../../scripts/package-rust-mac.cjs) now uses the same checked-in PNGs for both bundles.
- **Distribution** · `npm test` passed all nine tests. The [desktop updater tests](../../rust/crates/app/src/updates/tests.rs) check the exact Windows and both Mac download names. The Windows installer keeps the registered executable path for legacy login items. Verify repeated upgrades and shortcut cleanup in a disposable account.
- **Site** · `node site/scripts/check-facts.mjs` passed. A direct check of the [release configuration](../../site/src/lib/env.ts) covered the signed download URL, source fallback, preview override and invalid metadata. The Windows follow-up below used the installed site dependencies.
- **Screenshots** · The original scan found old names in 37 of 49 screenshots. The Windows follow-up replaces the affected images.

### Windows x64 follow-up on 8b12ddf · 24 December 2026

- **Desktop** · The terminal crate now declares its dependency on the shared environment reader on every platform. The locked debug build of `commit-bird` and `commit-bird-mock` passed. The desktop fixtures ran on a separate Windows desktop with synthetic data.
- **Images** · Recaptured the [site tour](../../site/README.md), [guide screens](../commit-bird-workspace.md), [wide layouts](../active-meeting-layouts.md#wide-layout-references), stopped overlay and [theme samples](../../brand/commit-bird/screens/). The capture harness used the fixture window's client area on a hidden desktop. Reviewed the resulting images and checked dimensions before copying. Windows OCR found no prior product spelling across all 49 PNGs in the site tour, desktop guides and theme samples.
- **Site** · All nine root Node tests passed. From `site/`, `npm run test:downloads` and `npm run build` passed, including the fact checks, static rendering and TypeScript. Local Chromium exercised the Commit Bird title, canonical URL, tour controls, decision highlights, motion preferences and replay at 390, 1280 and 1440 px. A 390 px visit with JavaScript disabled showed the rendered answer.
- **Profile recovery** · The [Windows drill](../../rust/e2e/windows_recovery.py) passes both environment prefixes to keep the old and new executables on the same disposable data folder and loopback provider. Ran `meeting-copilot.exe` → `commit-bird.exe` → rollback and `commitbird.exe` → `commit-bird.exe` → rollback. Both passed 9/9, including byte-for-byte comparisons of edited meetings. [Windows update simulations](../../rust/e2e/hidden_desktop_updates.py) passed 25/25.
- **Still open** · No eligible Windows code-signing certificate was available on the test host and the repository offered no signed release candidates. These tests cover debug executables and synthetic update feeds. Signed Windows installer upgrades, notarized Mac upgrades on both architectures, installed credentials, domain control, production links and live support mail still require release evidence.

### Previous implementation · 4adae13

The owner selected the product name and domain on 24 December 2026. The earlier results cover that revision only.

| Scope | Implementation and evidence |
| --- | --- |
| BRAND-01, BRAND-08 | The desktop, site, release scripts and guides used the compact spelling. That version kept the existing GitHub URLs, board labels and issue markers, environment variables, bundle IDs, single-instance locks, startup registration, credential service and installer upgrade key. These connect existing installs, clients and repositories. Historical test records retain their original artifact names. Kite was still the artwork name at that revision. |
| BRAND-02, BRAND-03 | Checked the [previous wordmark and icon sizes](https://github.com/gabrielmendes98/meeting-copilot/blob/4adae13/brand/kite/identity.png), the three [themes](../../brand/commit-bird/screens/) and the [Windows workspace](../commit-bird-workspace.md) with fictional data. The app, core, AI and platform test runs passed 742 tests. The pull request test group was filtered on this host and one app test was ignored. |
| BRAND-04 | The site build, type check, download tests and formatting checks for the changed files passed. Local Chromium checks covered 390, 1280 and 1440 px widths, reduced motion, replay, the gallery, decision trail and a script-free visit. The [demo](../../site/src/components/Cinema.tsx) keeps its gold background without the payment cards. |
| BRAND-05, BRAND-07 | Nine Node tests and 25 [Windows update checks](../../rust/e2e/hidden_desktop_updates.py) passed. The [recovery test](../../rust/e2e/windows_recovery.py) passed 9 checks with disposable data, including opening edited notes with the renamed executable and rolling back. The profile and session path tests cover existing folders separately. The installer script compiled with a test payload. |

Use the [rollback procedure](../desktop-updates.md) if the earlier build needs to be restored.
