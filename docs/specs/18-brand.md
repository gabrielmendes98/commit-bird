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

Keep the bird silhouette and gold palette. Use the verified legal entity and publisher where required. The GitHub repository is [gabrielmendes98/commit-bird](https://github.com/gabrielmendes98/commit-bird). The source, release tools and website use this slug.

## Development reset

The product is still in development. Start with a fresh Commit Bird profile, credentials, OS permissions and shared board. The app reads only the new identifiers. Existing development files stay on disk. Test future upgrades and rollback between builds that use the new identity.

| Surface | Identifier and check |
| --- | --- |
| Local data | `Commit Bird` under AppData or Application Support. Use `Commit Bird/sessions` for default coding sessions. [Paths](../../rust/crates/core/src/paths.rs) |
| Credentials and startup | Use `Commit Bird` for the OS credential service and login item. Check the `CommitBird` instance lock and Windows uninstall entry. [Platform](../../rust/crates/platform/src/lib.rs) · [Installer](../../scripts/commit-bird.nsi) |
| macOS permissions | Use `dev.gabrielocc.commit-bird` for the app and its `.audio-capture` and `.speech` helper IDs. Verify grants on the signed builds. [Packager](../../scripts/package-rust-mac.cjs) |
| Configuration | Use `COMMIT_BIRD_*` for app-specific settings and signing. Exclude these variables from child terminals. [Configuration](../../rust/crates/core/src/config.rs) · [Terminal environment](../../rust/crates/term/src/environment.rs) |
| Shared work | Use `commit-bird` and `commit-bird: <status>` labels, `commit-bird:v1` issue markers, `commit-bird/session-*` branches and the new room IDs, guest passes and topic. [Board protocol](../../rust/crates/core/src/workbench/sharing.rs) · [Room tokens](../../rust/crates/rooms/src/token.rs) |

## Tracker

Record evidence against each acceptance ID. Check the criterion once its remaining checks pass.

| Task | Scope | State | Evidence or next check |
| --- | --- | --- | --- |
| BRAND-01 | Inventory and naming | In progress | Local identifiers and filenames updated. Confirm the launch-market name review. |
| BRAND-02 | Artwork and exports | In progress | Reviewed the [wordmark and palette](../../brand/commit-bird/identity.png) and [social preview](../../site/public/commit-bird.png). All three theme captures refreshed. Verify tray rendering on each OS. |
| BRAND-03 | Desktop and helpers | In progress | Rust tests and Swift helper builds passed. Check the installed windows, permissions and tray on both platforms. |
| BRAND-04 | Site and product tour | In progress | Production build, download tests, type check and browser checks passed with the new screenshots. Verify published destinations. |
| BRAND-05 | Distribution and updates | In progress | Local catalog tests passed and the repository was renamed. Verify the release URLs and signed installers. |
| BRAND-06 | Domain and email | Open | Confirm domain ownership, production routing and support mail. |
| BRAND-07 | Fresh installations | In progress | The app uses only the new profile and credential names. Check OS credentials, permissions and settings after restart on both platforms. |
| BRAND-08 | Guides, automation and audit | In progress | Local links, scripts and artwork paths checked. Repository renamed. Verify release and automation URLs once a release is published. |

## Acceptance criteria

- [ ] **BRAND-01 · Name inventory** — Check source, filenames, package metadata, guides, fixtures and artwork for the new identity. Confirm the launch-market name review with the company owner.
- [ ] **BRAND-02 · Wordmark and icon** — Replace the outlined lettering in the [wordmarks and logo combinations](../../brand/commit-bird/README.md). Check the bird at small tray sizes, the full logo on light and dark surfaces and both appearances in [Auto](16-appearance.md). Verify accessible names, favicon and sharing artwork.
- [ ] **BRAND-03 · Desktop app** — Show Commit Bird in onboarding, permissions, title bar, Settings, tray, floating overlay, notifications, exported templates and error messages on Windows and macOS. Preserve user-authored meeting titles, transcripts, notes, repository names and terminal output verbatim.
- [ ] **BRAND-04 · Company website** — Update the [landing page](../../site/src/LandingPage.tsx), prerendered HTML, page titles, descriptions, canonical links, sharing previews and product screenshots. Test signed-out visits on desktop and mobile, including a visit without JavaScript. Confirm links to support, sign-in, billing and downloads reach the intended destinations.
- [ ] **BRAND-05 · Packages and updates** — Use Commit Bird for display names and shortcuts. Use CommitBird for release filenames. Coordinate executable names, helper paths, release assets and update catalogs. Verify the signed download and upgrade between two builds using the new identity.
- [ ] **BRAND-06 · Domain and email** — Confirm control of `commitbird.com`, renewal responsibility and access recovery. Verify DNS and HTTPS. Redirect HTTP and `www` to the canonical origin while preserving paths and query strings. Test the published support address in both directions. Exercise sign-in, verification, recovery and billing returns with exact approved destinations and separate staging settings. Cross-check [WEB-04](09-website.md).
- [ ] **BRAND-07 · Fresh installations** — Install on Windows and macOS with disposable OS accounts. Verify a fresh profile, credential store, startup entry and permission prompts. Restart with saved meetings, edits, projects and ticket links. Check the data and settings after a second launch.
- [ ] **BRAND-08 · Release audit** — Verify the GitHub repository slug, local Git remote, release links, CI, build scripts, website and guides. Record the tested builds, site revision and outcomes. Check [rollback](../desktop-updates.md) with two Commit Bird builds.

## Verification

1. Run the Rust workspace tests, root Node tests, site build and download tests. Check that the [updater](../../rust/crates/app/src/updates/catalog.rs), [catalog signer](../../scripts/sign-desktop-release.cjs), [Windows connector](../../scripts/connect-windows-release.ps1) and [site](../../site/src/lib/env.ts) agree on filenames and hashes.
2. Check Windows x64, Intel Mac and Apple silicon with clean OS accounts. Attach [distribution evidence](05-distribution.md) and [website checks](09-website.md#how-to-verify).
3. Check that source, release and issue links resolve under `gabrielmendes98/commit-bird`.

## Evidence · 24 December 2026

- **Development reset** · The code and tests now use the new profile, OS service, startup entry, lock, bundle IDs, installer key, board protocol, branch names and room identifiers. On macOS, the Rust workspace passed 997 tests with one ignored, and all nine root Node tests passed. The Mac helpers compiled and passed ad-hoc signature verification.
- **GitHub** · Renamed `gabrielmendes98/meeting-copilot` to `gabrielmendes98/commit-bird`. Repository ID `1341068683` is unchanged, and `git ls-remote` reached the new remote. Teammates should run `git remote set-url origin git@github.com:gabrielmendes98/commit-bird.git`.
- **Site** · On Windows, `npm run test:downloads` and `npm run build` passed from `site/`, including fact checks, static rendering and TypeScript. Local Chromium covered the title, canonical URL, tour, decision highlights, motion preferences and replay at 390, 1280 and 1440 px, plus a script-free visit.
- **Artwork** · The brand preview and social image use the new wordmark. On Windows, the [site tour](../../site/README.md), [desktop guides](../commit-bird-workspace.md), [wide layouts](../active-meeting-layouts.md#wide-layout-references), stopped overlay and [theme samples](../../brand/commit-bird/screens/) were recaptured with synthetic data. OCR found no previous product name across all 49 PNGs.
- **Still open** · No Windows code-signing certificate or signed release candidate was available. Signed Windows installs, notarized Mac builds on both architectures, installed credentials, domain control, production links and support mail still need release evidence.

Earlier results, including the Windows profile recovery drill between the old and new executables, are recorded in Git at `887f57b`.
