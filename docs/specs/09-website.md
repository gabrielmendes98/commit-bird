# WEB · Website integration and downloads

[Technical launch plan](README.md) · [Source checklist](https://github.com/gabrielmendes98/commit-bird/blob/e258e97d459749e544767d5dea5bb64b401bef4c/TODO.md#L87-L90)

## Starting point

The existing site is prerendered. Its build checks app facts and its download flow supports a source fallback. Keep that behavior in preview until verified release files exist. Work here concerns functionality only.

The official company website is `https://commitbird.com`. Follow the [Commit Bird identity and migration spec](18-brand.md) for branding and domain setup. Build against test fixtures first. Authentication and checkout depend on AUTH and PAY. Release links need DIST evidence and staging needs an approved host.

## Acceptance criteria

- [ ] **WEB-01 · Account and checkout links** — Connect sign-in, selection of an approved plan, hosted checkout, account management and support. Ensure the active identity and prerequisites are clear. An interrupted purchase can resume without a duplicate subscription.
- [ ] **WEB-02 · Verified downloads** — Use the existing Windows release connector and equivalent macOS metadata. Each primary production download points to a tested installer with version, file size, checksum, release notes and instructions. Reject untested or missing files.
- [ ] **WEB-03 · Platform selection** — Offer the correct default download plus manual choices for every supported OS and architecture. Test unsupported, unidentified and incorrectly detected devices. Never silently select an incompatible package.
- [ ] **WEB-04 · Production routing** — Check HTTPS, DNS, canonical URLs, redirects, sharing previews and approved sign-in callbacks in staging and production. Reject unexpected return destinations. No staging URL or test checkout is reachable through production actions.
- [ ] **WEB-05 · Activation** — In a clean browser buy a test plan, install, complete [permission onboarding](17-permission-onboarding.md), sign in and verify access. Repeat with installation first. Cancel the browser return or open a second device and confirm that verified state is restored. Check that the site tour and screenshots match the [single sidebar](14-sidebar.md) and [direct project access](13-workspace-removal.md).
- [ ] **WEB-06 · Accessibility and recovery** — Test signed-out downloads even with a private source repository. Check phone and desktop widths, keyboard navigation, focus, reduced motion, zoom, broken links and retry states. Without JavaScript the public content and direct download instructions remain usable.

## How to verify

Run from `site/` in a clean checkout with the supported Node version.

```sh
npm ci
npm run build
npm run test:downloads
npm run test:browser
npm run format:check
```

The build includes fact checks, prerendering and TypeScript. Record signed-out response status, artifact hash and the observed activation result for each supported installer. Production endpoints and purchases require a separate release action.

## Implementation references

[Site guide](../../site/README.md) · [Links](../../site/src/lib/links.ts) · [Download behavior](../../site/src/download.ts) · [Windows metadata](../../site/src/content/windows-release.json) · [Release connector](../../scripts/connect-windows-release.ps1)

## Evidence

**WEB-01 · Account links, local checks only.** With `VITE_ACCOUNT_URL` set, the site links to the service's [account page](../../service/README.md#account-page) for sign-in, plans and billing. Without it, or with anything but a plain HTTPS address, there are no such links or the build stops. The [site browser check](../../site/scripts/test-browser.mjs) followed them by keyboard and pointer at 320, 768 and 1440 px and saw no request before a click. The [service browser check](../../service/tests/account.cjs) created an account and signed in at 320 px, bought a plan from a simulated Stripe, went back, signed in again and reached the same payment page. It also covered Manage billing, paid and shared accounts, sign-out, refused purchases, an unsafe Stripe link and a desktop session that stayed signed in after a web sign-in. Still open: a public address for the service, Stripe sandbox purchases, final plans and prices (D4) and a support channel (BRAND-06).

The [download checks](../../site/scripts/test-downloads.mjs) exercise WEB-02 and WEB-03 using temporary server bundles. They cover one or both Mac architectures, invalid or duplicate metadata, Windows and Mac checksums, preview isolation and unknown, conflicting or mobile platform hints. The [Mac connector](../../scripts/connect-mac-release.cjs) checks the signed catalog and public file against the operator’s report for each architecture. [Offline tests](../../tests/connect-mac-release.test.cjs) exercise stale catalogs, incomplete evidence and mismatched bytes.

The [built-site browser checks](../../site/scripts/test-browser.mjs) cover WEB-06 at 320 px without JavaScript and at 375 and 1440 px with it. A fourth case uses a 320 × 205 CSS pixel viewport at scale 4 to simulate the layout of a 1280 × 820 window at 400% zoom. All four passed in headless Chrome on Windows. Tab and Enter reach the platform and installation links. The test verifies accessible link names, focus outlines, bounds, browser Back, pointer navigation, reduced motion and the retry URL. Manual screen-reader and browser zoom checks, verified public downloads, native installs and signed-out access on production hosts remain open. No Mac release is pinned.
