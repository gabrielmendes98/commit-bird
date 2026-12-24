# Meeting Copilot production launch

The release is ready when someone can download a trusted installer on either supported platform, sign in, buy a plan, complete a real meeting, reopen its notes, and manage or cancel their subscription. The release team must also be able to diagnose a failed payment or install, restore service, and ship a fix.

For implementation and verification, use the [technical launch plan](docs/specs/README.md). Track individual engineering checks in the linked specs and keep launch decisions here.

## Starting point · 2026-12-24

- [x] Integrate `landing-page` into `main`. GitHub reports zero commits ahead and 236 behind at `main` commit `4fde18c`. The production site work belongs in the existing `site/` directory. [Branch comparison](https://github.com/gabrielmendes98/meeting-copilot/compare/main...landing-page)
- Both platforms have a native Rust/GPUI implementation. Windows has an NSIS packager, signing scripts and a clean-install test. macOS has a bundle packager and Swift helpers. GitHub Actions already tests the desktop and builds a macOS preview. [Desktop guide](README.md) · [Desktop workflow](.github/workflows/rust-validation.yml) · [Installer workflow](.github/workflows/windows-installer.yml)
- The shipped design uses local profiles, user-supplied provider credentials and optional CLI sign-ins. The repository still needs a product account, billing service and paid-access model. The site currently falls back to a Windows source ZIP and offers macOS build instructions. [Desktop architecture](rust/docs/ARCHITECTURE.md) · [Site download links](site/src/lib/links.ts)

## Decide what the first paid release promises

- [ ] **Choose a memorable product name and domain, then rename the app after approval.**
  - [ ] Explore alternatives to Meeting Copilot and Kite. The domain `kite.ai` is already taken. Shortlist names that are easy to remember, pronounce and spell, and check for confusingly similar products and trademarks in the launch markets.
  - [ ] Verify that each finalist has a matching `.com` or `.ai` available to register. Record the registrar, date checked, registration and renewal prices, and any premium fees.
  - [ ] Present the shortlist with the exact domains, costs and a recommendation. **Ask the team to approve one name and domain and wait for an explicit yes before renaming anything.** If the team declines or the domain becomes unavailable, repeat the search and approval step.
  - [ ] Recheck the approved domain and coordinate registration with the owner. Use it for the site, support email and sign-in callbacks.
  - [ ] Rename all project files and directories that use the old brand, including Meeting Copilot, `meeting-copilot`, `copilot` and Kite variants. Update references, package and executable names, assets, UI text, site copy, docs, tests, CI, installer scripts and download links. Check the repository for stale names and broken paths.
  - [ ] Plan compatibility for existing profiles, credentials, bundle IDs and installer identities. Test a fresh install and an upgrade from the old name on both platforms. Verify that saved meetings, settings, provider keys and permissions still work. [Local profile paths](rust/crates/core/src/paths.rs) · [Credential storage](rust/crates/platform/src/secrets.rs)

- [ ] **Set the launch scope and support matrix.**
  - [ ] Name the release owner. List each advertised feature, supported OS version, CPU architecture and provider combination. Decide which Windows 10/11 x64, Apple Silicon and Intel configurations the team can build, test and support.
  - [ ] Start from the documented macOS limits of 13+ for the app, 15+ for microphone capture and 26+ for on-device transcription. Specify the fallback and user-facing explanation at each boundary. Choose and test a working transcription setup for a fresh Windows profile. [Platform requirements](README.md)
  - [ ] Decide whether voice rooms ship on each OS. The Windows installer currently omits the helper and macOS packaging makes it optional. Keep unattended meeting agents outside the standard release unless explicitly selected and validated. Reflect those decisions in the binary, onboarding and site. [Voice rooms](rust/docs/ROOMS.md) · [Meeting sources](rust/docs/MEETINGS.md)
  - [ ] Reconcile open GitHub issues #1–8 with the implemented Board, Code, PR, People and review workflows. Close verified items with evidence and carry specific gaps into the launch backlog. [Open issues](https://github.com/gabrielmendes98/meeting-copilot/issues)

- [ ] **Define plans and what customers pay for.**
  - [ ] Use the [billing spec](docs/specs/04-billing.md) for the site, checkout, backend and app. Offer a substantially cheaper plan for customers using their own CLI, subscriptions or API keys. Include app-funded AI and transcription on Plus and Pro, with a higher allowance on Pro.
  - [ ] Set prices, currencies, billing intervals and usage limits. Decide who owns the subscription and whether to offer a trial or free tier. Verify that Plus and Pro cover costs at full usage and enforce their limits on the server.
  - [ ] Define upgrade, downgrade, proration, renewal, cancellation, refund and failed-payment behavior. Specify offline access, device changes, and what happens to existing local history and exports when a plan ends.

## Simplify desktop navigation and first launch

- [ ] **Add browser-style Back and Forward arrows to the app header.** [Navigation spec](docs/specs/12-navigation.md)
  - [ ] Track visits across all screens, including details and Settings. Restore the previous view and clear the forward path when a user takes a new route.
  - [ ] Preserve drafts and active meetings when navigating. Test keyboard access, unavailable destinations and the start and end of history.

- [ ] **Remove workspaces from the app.** [Workspace removal spec](docs/specs/13-workspace-removal.md)
  - [ ] Let users work directly with meetings, projects and repositories. Remove workspace creation, selection and switching from every entry point.
  - [ ] Migrate existing data without losing links, mixing accounts or changing GitHub permissions. Test upgrades, interrupted migration and recovery.

- [ ] **Replace the workspace sidebar with one sidebar.** [Sidebar spec](docs/specs/14-sidebar.md)
  - [ ] Group Board, Pull requests, Projects and Code with the existing navigation items. Keep the current page and relevant project easy to identify.
  - [ ] Verify every destination from the expanded and collapsed sidebar, including on narrow windows.

- [ ] **Remove Recent meetings from the sidebar.** [Recent meetings spec](docs/specs/15-recent-meetings.md)
  - [ ] Remove the section and its rows. Verify that users can still find, search and reopen their meetings in Saved meetings.

- [ ] **Offer Light, Dark and Auto appearance modes.** [Appearance spec](docs/specs/16-appearance.md)
  - [ ] Follow the operating system in Auto and update the whole app when its appearance changes. Preserve explicit choices across restarts.
  - [ ] Migrate existing theme preferences and check readability across windows, overlays and terminals on Windows and macOS.

- [ ] **Require all necessary permissions at launch.** [Onboarding spec](docs/specs/17-permission-onboarding.md)
  - [ ] Guide users through each required permission before they can use the app. Explain its purpose, check the actual grant and provide a path back from system settings.
  - [ ] Test denial, partial grants, relaunch, revocation and OS-specific requirements. Keep normal app entry points locked until all required checks pass.

## Build accounts and billing

- [ ] **Provision the production service and data store.**
  - [ ] Select hosting, database and identity provider. Provision separate staging and production environments, domains, HTTPS, secrets and transactional email. Assign owners for the accounts and recovery access.
  - [ ] Model stable product account IDs, billing owners, Stripe customer and subscription IDs, plan access, and processed billing events. Add uniqueness constraints, versioned migrations and a tested restore path. Keep meeting content on the device unless an enabled feature specifically needs it elsewhere.
  - [ ] Define the desktop API for session, plan and billing operations. Authorize each request against its account, limit costly operations and support older installed client versions across backend deployments.

- [ ] **Add product sign-in on Windows and macOS.**
  - [ ] Implement signup, verification, sign-in, account recovery, sign-out and deletion. Use the system browser and a native-app authorization flow with PKCE. Test the return to the correct app instance after cancellation, expiry, restart or a second sign-in attempt. [Native app authorization guidance](https://www.rfc-editor.org/rfc/rfc8252)
  - [ ] Store refresh credentials in Windows Credential Manager or macOS Keychain. Implement expiry, refresh and revocation. Show which product account is active alongside the separately configured GitHub, Codex and provider identities.
  - [ ] Decide how an existing installation adopts an account. Test shared machines, switching users, signing back in, and opening old meetings. Require an explicit choice before associating an existing local profile with a new account.
  - [ ] Connect sign-in to the sample meeting, guided setup and Settings after the required permission checks. Explain when an account, payment method or provider key is needed. [Permission onboarding](docs/specs/17-permission-onboarding.md)

- [ ] **Connect Stripe Checkout and payment methods.**
  - [ ] Activate the merchant account with the seller's verified details and payout destination. Configure products, prices, supported payment methods, currencies, tax settings, receipts and statement descriptor for each launch market. Record separate test and live IDs.
  - [ ] Start hosted Checkout from the site and desktop through an authenticated backend. Resolve the allowed price and customer on the server. Keep Stripe secret keys there. Repeated clicks or an interrupted return must resolve to the same purchase.
  - [ ] Add **Manage billing** using a Customer Portal session for the signed-in billing owner. Test updating a card, viewing invoices, changing plans, canceling and returning to the app. [Stripe customer portal](https://docs.stripe.com/customer-management)

- [ ] **Keep paid access in sync with Stripe.**
  - [ ] Verify incoming webhook signatures, record each event durably, and process retries, duplicates and out-of-order delivery. Reconcile discrepancies against Stripe and give support a way to retry a failed update. [Stripe subscription webhooks](https://docs.stripe.com/billing/subscriptions/webhooks)
  - [ ] Map checkout, trial, renewal, payment failure, recovery and cancellation to the agreed access rules. Enforce hosted features on the server. Define how the desktop refreshes and expires any cached access for local features.
  - [ ] Show plan, limits, renewal or end date, payment-pending status and a recovery action in Settings. Returning from Checkout should refresh verified access. Test buying on one device while another is open.
  - [ ] Exercise successful and declined payments, extra card authentication, abandoned checkout, duplicate subscriptions, delayed webhooks, renewals, refunds and cancellation in Stripe's test environment. Check access, invoice and customer email after each transition.

## Distribute an app customers can install and update

- [ ] **Enroll with Apple and ship a notarized Mac download.** Start enrollment while account and billing work proceeds.
  - [ ] Have the publisher choose individual or organization enrollment, complete verification, pay for Apple Developer Program membership, and assign renewal and credential recovery owners. Confirm the public publisher name and stable bundle identifier. [Apple enrollment](https://developer.apple.com/programs/enroll/)
  - [ ] Obtain a Developer ID Application certificate and notarization credentials for direct distribution. Make the release packager require that identity. Apply hardened runtime, appropriate entitlements and timestamps to the app and bundled Swift, Node/Cursor and optional room helpers. [Current packager](scripts/package-rust-mac.cjs)
  - [ ] Package each supported architecture, submit with `notarytool`, staple the ticket and verify Gatekeeper acceptance. Open the browser-downloaded artifact on a clean Mac, including an offline launch, and exercise capture permissions, Keychain, login items and helpers. [Apple notarization guide](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution)

- [ ] **Ship a trusted Windows installer.**
  - [ ] Obtain a trusted code-signing identity and provision a signing environment compatible with the existing scripts. Confirm publisher, version and timestamps on the desktop executable, embedded uninstaller and final setup. Verify bundled runtimes and their licenses. [Windows release procedure](docs/windows-release.md)
  - [ ] Run the existing clean-VM test on the exact signed candidate, retain its `.tested.json` report and check the actual browser download as a standard user. Test install, launch, upgrade, repair or reinstall, uninstall and user-data behavior on supported Windows versions. Record any SmartScreen or endpoint-protection friction.

- [ ] **Define updates and recovery for existing installs.**
  - [ ] Choose a signed manual update path or an automatic updater. Expose installed version, release notes, update availability and the correct architecture download. Define how users receive urgent fixes.
  - [ ] Test upgrading a populated profile and an older installation with settings, credentials, transcripts and boards. Interrupt an upgrade, retry it and verify recovery. Document how to withdraw a bad build and which earlier binary can safely open upgraded data.

## Verify the release candidate

- [ ] **Qualify a full meeting on both operating systems.**
  - [ ] Run the Rust workspace, bridge and packaging tests, Windows hidden-desktop regression suite, and macOS desktop smoke checks against the release commit. Record OS, hardware, package hash and failures. The existing Windows results are a baseline for comparison. [Test guide](rust/TESTING.md) · [Readiness report](docs/rust-app-readiness.md)
  - [ ] On physical devices, run onboarding through first saved recap. Exercise system audio, microphone and both together, permissions denied and restored, silence, overlapping speech, device changes, sleep/wake, pause/resume and a long call. Measure time to first transcript, answer latency, resource use and recovery from network loss.
  - [ ] Use consenting testers and working credentials for OpenAI, Groq, Cursor, Codex CLI and macOS on-device speech wherever supported. Check missing keys, missing CLIs or speech models, exhausted quota, timeouts, cancellation and retry. Verify the promised input and output languages.
  - [ ] Test floating layouts, global hotkeys and conflicts, Interview mode and auto-answer, region/full screenshots, clipboard, tray/menu bar, single-instance behavior, multiple monitors and display scaling. Verify keyboard navigation, readable contrast and accessibility on each platform.
  - [ ] Complete the screen-sharing matrix from a second device for each advertised client and target. Record what the receiver sees for display, window and tab sharing and publish the observed limitations. [Receiver checklist](docs/stealth-compatibility.md)

- [ ] **Verify saved work and external integrations.**
  - [ ] Follow a meeting through transcript, notes, editable recap, follow-up draft, board ticket and export. Check context document and transcript imports, modes, search, rename, deletion and recovery after a forced quit. Verify the correct account and project and one copy of each ticket after a retry.
  - [ ] In disposable projects, test account and organization switching, GitHub Issues boards, people and invitations, direct and ticket-based terminals, worktrees, Claude Code/Codex pair review and PR creation. Check permission denial, explicit approvals for external writes, and recovery when Git, `gh` or a coding CLI is missing. [Workbench](rust/docs/WORKBENCH.md) · [Code panel](rust/docs/CODE_PANEL.md) · [Pull requests](rust/docs/PULL_REQUESTS.md)
  - [ ] For each enabled optional integration, test the packaged helper and real service. For rooms, use two devices, speakers and headphones, guest passes, participant consent, reconnection and one recorder. If unattended agents are selected, verify admission, recall, attribution, remote deletion and costs. Confirm excluded features are absent from customer offers.

## Finish the site, policies and documentation

- [ ] **Turn the landing page into the purchase and download path.**
  - [ ] Replace account-free and obsolete provider claims with approved pricing, prerequisites, OS requirements and screenshots from the shipping app. Add sign-in, plan selection, support and account-management destinations. Keep the prerendered public page usable with JavaScript disabled. [Site conventions](site/README.md) · [Landing page scope](site/docs/landing.md)
  - [ ] Pin the verified Windows artifact using the existing release connector. Add equivalent macOS release metadata and architecture selection. Replace production source/build calls to action with installers, sizes, versions, install steps and release notes. Verify downloads from a signed-out browser, including if the source repository is private. [Windows release metadata](site/src/content/windows-release.json) · [Release connector](scripts/connect-windows-release.ps1)
  - [ ] Configure the production domain, DNS, HTTPS, redirects, canonical URL and sharing preview. Check mobile and desktop layouts, keyboard focus, reduced motion, broken links, fallback and retry links. Exercise pricing → checkout → app activation and download → install → sign-in on both platforms.

- [ ] **Publish the privacy, commercial and support commitments.**
  - [ ] Map what leaves the device for each enabled feature. Cover audio, screenshots, context documents, transcripts, AI providers, GitHub, optional room servers, product identity and Stripe. Review recording consent, indicators, retention and deletion for the launch markets. Make in-app prompts and public copy match observed behavior.
  - [ ] Publish privacy and terms pages, payment and refund terms, cancellation instructions, seller details and a monitored support address. Review the rights to distribute third-party runtimes, SDKs, models, fonts and promotional marks. Resolve the project's license text and ship required notices.
  - [ ] Review access to accounts, hosted data, secrets and signing keys. Check local file access, temporary audio/screenshots, exported diagnostics and log redaction. Exercise account deletion with an active subscription and document which local, hosted or billing records remain and why.

- [ ] **Finish the cleanup and consolidate documentation.**
  - [ ] Audit the Rust migration leftovers with reference searches, packaging manifests and clean builds. Review stale Electron environment comments, obsolete branch instructions, duplicate screenshots and unused dependencies. Keep fixtures, vendored site assets and installer tooling that still have callers.
  - [ ] Make the root README the index for install, first meeting, account and billing help, contributor setup, testing and release operations. Consolidate duplicate guides, correct conflicting platform claims and check all links and commands from a fresh checkout.
  - [ ] Publish short troubleshooting paths for permissions, silent capture, provider errors, failed checkout, missing access and install warnings. Include a way to report the build version and redacted diagnostics.

## Automate releases and operate the service

- [ ] **Extend CI to cover every shipping component.**
  - [ ] Build on the existing Windows/macOS Actions jobs. Cover changes to root tests, site, backend, lockfiles and workflows in PR triggers. Require relevant checks on `main`. Pin release toolchains and verify clean, locked dependency installs.
  - [ ] Add site build, type, format, fact and download checks, plus backend migrations, auth, account isolation, billing lifecycle and desktop/API contract tests. Run the full desktop regressions and chosen architectures before tagging. Keep production credentials out of PR jobs. [Current workflows](.github/workflows)

- [ ] **Automate staging, signing and production deployment.**
  - [ ] Deploy backend migrations, API and site to staging. Exercise the public URLs, auth callbacks and Stripe test endpoint. Define a compatible deployment order for old and new desktop clients and rehearse a rollback.
  - [ ] Create a protected, version-tagged release workflow. Build from one commit, sign on restricted runners, notarize macOS, run clean-install checks and retain checksums, reports and release notes. Promote the exact tested files and deploy site metadata only after both downloads are reachable.
  - [ ] Separate preview and stable channels, restrict publishing permissions and test recovery from a failed signing job, partial upload or failed site deploy. Keep the previous stable downloads available during recovery.

- [ ] **Prepare support, monitoring and the launch decision.**
  - [ ] Monitor site/download availability, sign-in, checkout, webhook lag and errors, plan activation and any hosted provider costs. Define acceptable failure rates, alert destinations and an owner for incidents. Use redacted logs and a consent-aware desktop crash-reporting path.
  - [ ] Rehearse database restore, Stripe reconciliation, credential rotation and release withdrawal. Give support a way to diagnose “paid but still locked” using account and event IDs without requesting a transcript or payment details.
  - [ ] Run a small beta with first-time Windows and Mac users. Have them install from staging, sign in, activate a test plan, complete a meeting, retrieve notes and cancel. Fix blockers, record known limitations and repeat affected journeys on the final artifacts.
  - [ ] Before opening sales, verify live Stripe configuration, payout readiness, customer emails, domain, public downloads and support links. Have the owner check the first authorized live purchase, activation and billing management. Monitor the first installs and renewals and assign follow-up for failures.
