# Commit Bird production launch

Use this checklist for launch decisions and sign-off. Track implementation, test results and failures against the [numbered engineering specs](docs/specs/README.md#work-tracker). Development results alone do not qualify a release candidate.

## Decide what the first paid release promises

- [x] **Use Commit Bird as the public company and product name and [commitbird.com](https://commitbird.com) as the official company website.** Keep the bird icon and gold palette. [Brand decision](docs/specs/18-brand.md#identity)
- [ ] Verify the [brand rollout](docs/specs/18-brand.md) across signed packages, domain ownership, support email and launch markets.
- [ ] Assign a release owner. Confirm the [support matrix and open hardware checks](docs/specs/desktop-evidence.md#platform-matrix) and review the [issue map](docs/specs/01-desktop.md#evidence) before closing issues. Standard builds exclude rooms and unattended agents.
- [ ] Confirm [pricing and usage limits](docs/specs/04-billing.md#plans), currencies, billing periods, trial and offline policy, proration, renewal, cancellation, refunds and funding. Keep personal coding subscriptions separate from included speech and answers.

## Simplify desktop navigation and first launch

- [ ] Validate [navigation](docs/specs/12-navigation.md), [project migration](docs/specs/13-workspace-removal.md), [sidebar](docs/specs/14-sidebar.md) and [saved meetings](docs/specs/15-recent-meetings.md) with populated profiles.
- [ ] Test [appearance](docs/specs/16-appearance.md) and [permission recovery](docs/specs/17-permission-onboarding.md) on installed builds.

- [x] **Navigate with the mouse and manage tickets and saved meetings directly from their cards.** [Desktop interaction plan](docs/specs/28-desktop-navigation-and-actions.md)
  - [x] Connect mouse Back and Forward to the existing page history.
  - [x] Add right-click editing and confirmed deletion to Board tickets.
  - [x] Add right-click renaming, note editing, project changes and confirmed deletion to saved meetings.
  - [x] Group Saved meetings by project and retain the chronological view, filters and Ask AI selection.

- [ ] Verify normal page navigation and context menus on Windows and macOS after the [Windows button check](docs/specs/readiness-evidence.md#installed-device-round). [Input verification](docs/specs/28-desktop-navigation-and-actions.md#evidence-for-desk-01-through-desk-08)

## Improve the meeting experience

### Before the next hardware round

- [x] [Transcription provider validation](docs/specs/30-transcription-validation.md)
- [x] [Device changes and microphone recovery](docs/specs/31-audio-recovery.md)
- [x] [Guided diagnostics completed and retired](docs/specs/32-device-diagnostics.md)
- [x] [Meeting detection controls](docs/specs/33-meeting-detection-controls.md)
- [x] [Recording health across windows](docs/specs/34-recording-health.md)

[Windows and Mac development results](docs/specs/readiness-evidence.md) cover the implementation. Complete the [installed-device checks](rust/TESTING.md#before-the-hardware-round) separately.

### Meeting workflows

Follow the [meeting verification sequence](docs/specs/README.md#meeting-experience) and record real-device results separately from replays.

- [x] **P0 · Search a live transcript.** Find, select and copy earlier speech, see new lines and return to live. [Windows and Mac verification](docs/specs/19-live-transcript.md#evidence)
- [ ] **P0 · Explain listening status.** Show which input stopped, what still works and where speech may be missing. Separate capture problems from recognition delays. [Listening checks and remaining headset tests](docs/specs/20-listening-intelligence.md#evidence)
- [x] **P1 · Preserve speech timing and source.** Keep stable turn IDs, verified audio labels and a mixed fallback. Measure the cost and quality of separate streams. [Speech and speakers](docs/specs/21-speech-and-speakers.md)
- [x] **P1 · Review participants and speakers.** Support silent listeners and corrections scoped to the meeting. [Meeting participants](docs/specs/22-meeting-participants.md)
- [x] **P1 · Correct the transcript and keep private notes.** Support undo and crash recovery. Verify private text stays out of default exports and AI requests. [Transcript editing](docs/specs/23-transcript-editing.md)
- [x] **P2 · Trace decisions and tickets to the conversation.** Review supporting words, owner and destination. Recheck changed sources and prevent duplicate tickets. [Traceable actions](docs/specs/24-traceable-actions.md)
- [ ] **P1 · Start from a detected call.** [Invitation and compact controls](docs/specs/25-meeting-invitation.md)
- [ ] **P1 · Take private thoughts alongside a live transcript.** [Meeting recorder](docs/specs/26-meeting-recorder.md)
- [ ] **P1 · Search, translate, ask and share locally.** [Recorder tools](docs/specs/27-recorder-tools.md)
- [ ] **P1 · Start and control a transcript from the edge of the display.** [Floating voice dock](docs/specs/29-floating-voice-dock.md)

[Recorder verification](docs/specs/recorder-evidence.md#current-validation) tracks real output switching, Codex and desktop runs. Use the [device checklist](docs/specs/recorder-evidence.md#device-checks) for physical unplug, Meet, sharing, mouse and display checks.

## Prepare the private beta

Use [the release specs](docs/specs/README.md#work-tracker) to collect sign-off on one candidate. Keep purchases disabled during the free beta.

- [x] [ENV · Production environments and deployment](docs/specs/35-deployment.md) · Deployment controls implemented.
- [x] [LOGIN · Production authentication and account lifecycle](docs/specs/36-account-lifecycle.md) · Account lifecycle controls implemented.
- [x] [BUDGET · Transcription provisioning and cost protection](docs/specs/37-speech-budget.md) · Shared speech limits implemented.
- [ ] Complete [live activation for specs 35–37](docs/specs/beta-evidence.md#external-sign-off) after hosting, identity and funding approval.
- [ ] [SHIP · Trusted Windows and Mac distribution](docs/specs/38-trusted-installers.md)
- [ ] [UPDATE · Update discovery and rollback](docs/specs/39-update-discovery.md)
- [ ] [PUBLIC · Production website and download integration](docs/specs/40-public-downloads.md)
- [ ] [DATA · Privacy, consent and retention](docs/specs/41-consent-retention.md)
- [ ] [OPSREADY · Monitoring, crash reporting and incident recovery](docs/specs/42-operations.md)
- [ ] [RC · Release candidate verification](docs/specs/43-release-candidate.md)
- [ ] [BETA · Private beta rollout and feedback](docs/specs/44-private-beta.md)

## Build accounts and billing

- [ ] Provision independent staging and production environments. Confirm owners, regions, recovery access and backups for the [API and database](docs/specs/02-backend.md).
- [ ] Verify [account lifecycle and isolation](docs/specs/03-accounts.md) in the browser and both desktop apps, including profile association, account switching, recovery, deletion and revocation.
- [ ] Exercise [subscription billing](docs/specs/04-billing.md) through checkout, management, webhook replay and reconciliation. Keep [seller payments](docs/specs/stripe-connect.md) separate.

## Distribute an app customers can install and update

- [ ] Confirm [publisher accounts](docs/specs/provider-accounts.md), sign the [Windows installer](docs/windows-release.md), sign and notarize both Mac artifacts and verify the [exact distribution files](docs/specs/05-distribution.md).
- [ ] Test clean installation, populated profile upgrades, signed update discovery, withdrawal and [rollback](docs/desktop-updates.md) for every advertised architecture.

## Verify the release candidate

- [ ] Run [desktop tests](rust/TESTING.md) and [meeting checks](docs/specs/06-meetings.md) on each supported OS. Include real devices, interruption recovery, [receiver-side screen sharing](docs/stealth-compatibility.md) and supported providers with consent.
- [ ] Verify [saved work and external integrations](docs/specs/07-workspaces.md) with disposable projects. Separate stand-ins from live GitHub and authenticated CLI results.
- [ ] Record the commit, OS, hardware, artifact hashes, failures, exceptions and owner decision in the [release evidence](docs/specs/README.md#release-evidence).

## Finish the site, policies and documentation

- [ ] Confirm [public website and downloads](docs/specs/09-website.md), DNS, HTTPS, redirects, canonical URLs and mobile previews. Test installation, sign-in and activation from published links.
- [ ] Publish privacy and commercial terms, seller details, refunds, cancellation and a monitored support channel. Review [data flows, deletion, retention and access](docs/specs/08-privacy.md).
- [ ] Have another tester follow [troubleshooting](docs/troubleshooting.md), locate version and diagnostic controls and record the remaining [DOC-05 evidence](docs/specs/11-maintenance.md#acceptance-criteria).

## Automate releases and operate the service

- [ ] Verify [CI coverage and release controls](docs/specs/10-release.md). Rehearse staging migrations, auth callbacks and test payments, then protect production publishing and signing credentials.
- [ ] Test monitoring, restore, credential rotation, billing reconciliation, release withdrawal and incident ownership.
- [ ] Run a first-time user beta on Windows and Mac. Review [open decisions](docs/specs/README.md#decisions) before sales, including live payment configuration, payout readiness, customer email and public downloads.
