# Technical launch plan

The [launch checklist](../../TODO.md) tracks product decisions and sign-off. The numbered specs describe acceptance criteria. An open item can have working code and still need release evidence. For current behavior start with [the desktop](../../rust/README.md), [service](../../service/README.md) or [site](../../site/README.md).

## Current verification

| Area | Evidence | Next step |
| --- | --- | --- |
| Beta deployment, account lifecycle and cost protection | [Specs 35–37](beta-evidence.md) | Confirm independent hosted deployments, real email, credential stores and funded speech. |
| Accounts and transcription | [Development results](account-evidence.md) and [API, restore and browser checks](https://github.com/gabrielmendes98/commit-bird/actions/runs/51811115719) | Configure staging, verify email and real speech, measure usage and agree funding. |
| Desktop and packaging | [Windows and Mac results](desktop-evidence.md) | Check the runtime license entries, physical devices, native credentials, signatures and notarization on the release builds. |
| Meeting recorder and floating voice dock | [Windows, Mac and Codex results](recorder-evidence.md#current-validation) and [Chrome lobby check](recorder-evidence.md#browser-confirmation) | Verify physical devices, Mac browser controls, focus and wake, native clipboard and receiver-side screen sharing on installed builds. |
| Audio readiness and recording health | [Specs 30–34 on Windows and Mac](readiness-evidence.md) | Repeat the [installed-device checks](../../rust/TESTING.md#before-the-hardware-round) with physical inputs and a private call. |
| Mouse navigation and card actions | [Windows and Mac results](28-desktop-navigation-and-actions.md#evidence-for-desk-01-through-desk-08) | Verify physical mouse buttons on both systems and a Mac trackpad. |
| Desktop experience | [Navigation, appearance and permission tests](ux-evidence.md) and [meeting recovery](delivery-evidence.md) | Exercise installed upgrades and real provider access with disposable profiles. |
| Website | [Download verification](09-website.md#evidence) | Check public signed downloads and account activation once hosting and release artifacts exist. |
| Paid access | [Plan rules](04-billing.md#plans) and [Stripe Connect](stripe-connect.md) | Confirm the paid offering separately. The free beta disables purchases. |

Keep the tested source revisions and package hashes with their individual reports. The checks above come from different commits. Repeat the release matrix on one final candidate.

## Work tracker

Choose a spec below, check its evidence and run this from the repository root to list unverified items.

```sh
rg --no-heading '^- \[ \] \*\*' docs/specs
```

| Area | Acceptance criteria |
| --- | --- |
| 01 | [APP · Desktop compatibility and updates](01-desktop.md) |
| 02 | [API · Backend and infrastructure](02-backend.md) |
| 03 | [AUTH · Product accounts and local profiles](03-accounts.md) |
| 04 | [PAY · Subscription and billing integration](04-billing.md) · [Stripe Connect seller payments](stripe-connect.md) |
| 05 | [DIST · Trusted Windows and macOS distribution](05-distribution.md) |
| 06 | [MEET · Meeting capture and reliability](06-meetings.md) |
| 07 | [WORK · Saved work, GitHub and coding sessions](07-workspaces.md) |
| 08 | [SEC · Security, privacy and data isolation](08-privacy.md) |
| 09 | [WEB · Website integration and downloads](09-website.md) |
| 10 | [OPS · Continuous integration and release operations](10-release.md) |
| 11 | [DOC · Repository maintenance and documentation](11-maintenance.md) |
| 12 | [NAV · Back and Forward](12-navigation.md) |
| 13 | [FLAT · Remove workspaces](13-workspace-removal.md) |
| 14 | [SIDE · One sidebar](14-sidebar.md) |
| 15 | [REC · Remove Recent meetings](15-recent-meetings.md) |
| 16 | [THEME · Light, Dark and Auto](16-appearance.md) |
| 17 | [PERM · Required permissions at launch](17-permission-onboarding.md) |
| 18 | [BRAND · Commit Bird identity and migration](18-brand.md) |
| 19 | [LIVE · Live transcript](19-live-transcript.md) |
| 20 | [LISTEN · Listening intelligence](20-listening-intelligence.md) |
| 21 | [TURN · Speech and speakers](21-speech-and-speakers.md) |
| 22 | [PEOPLE · Meeting participants](22-meeting-participants.md) |
| 23 | [EDIT · Transcript editing and private notes](23-transcript-editing.md) |
| 24 | [TRACE · Traceable meeting actions](24-traceable-actions.md) |
| 25 | [INVITE · Meeting invitation and compact controls](25-meeting-invitation.md) |
| 26 | [NOTE · Meeting recorder](26-meeting-recorder.md) |
| 27 | [TOOLS · Recorder tools](27-recorder-tools.md) |
| 28 | [DESK · Mouse navigation, card actions and saved meetings by project](28-desktop-navigation-and-actions.md) |
| 29 | [DOCK · Floating voice dock](29-floating-voice-dock.md) |
| 30 | [CHECK · Transcription provider validation](30-transcription-validation.md) |
| 31 | [ROUTE · Device changes and microphone recovery](31-audio-recovery.md) |
| 32 | [DIAG · Guided diagnostics (retired)](32-device-diagnostics.md) |
| 33 | [HINT · Meeting detection controls](33-meeting-detection-controls.md) |
| 34 | [HEALTH · Recording health across windows](34-recording-health.md) |
| 35 | [ENV · Production environments and deployment](35-deployment.md) |
| 36 | [LOGIN · Production authentication and account lifecycle](36-account-lifecycle.md) |
| 37 | [BUDGET · Transcription provisioning and cost protection](37-speech-budget.md) |
| 38 | [SHIP · Trusted Windows and Mac distribution](38-trusted-installers.md) |
| 39 | [UPDATE · Update discovery and rollback](39-update-discovery.md) |
| 40 | [PUBLIC · Production website and download integration](40-public-downloads.md) |
| 41 | [DATA · Privacy, consent and retention](41-consent-retention.md) |
| 42 | [OPSREADY · Monitoring, crash reporting and incident recovery](42-operations.md) |
| 43 | [RC · Release candidate verification](43-release-candidate.md) |
| 44 | [BETA · Private beta rollout and feedback](44-private-beta.md) |

## Meeting experience

| Phase | Priority and scope | Evidence before expanding |
| --- | --- | --- |
| 1. Read back during a call | P0 · LIVE and LISTEN together | A reader can find, copy and return to live speech during a source interruption. Search adds no speech requests. |
| 2. Preserve each passage | P1 · TURN | Existing meetings still open. Turn IDs and timing survive retries. Measure separate audio streams before changing the mixed default. |
| 3. Review and recover | P1 · PEOPLE and EDIT together, using TURN records | Corrections survive a crash, silent listeners stay unassigned and private notes stay out of default requests and exports. |
| 4. Trace meeting outcomes | P2 · TRACE using TURN references and EDIT revisions | A changed source triggers review. Retrying a confirmed action produces one ticket in the intended project. |
| 5. Join from another window | P1 · INVITE and NOTE | One click starts the existing listener and opens the same session in a separate window. |
| 6. Work beside the call | P1 · TOOLS | Questions and translation use confirmed speech and respect private notes. |
| 7. Prepare and monitor | CHECK, ROUTE, HINT and HEALTH | [Run the device checks](../../rust/TESTING.md#before-the-hardware-round), verify the provider and confirm recovery across windows. |

Use the same disposable meeting on Windows and macOS across phases. Include two overlapping voices, a silent listener, a headset disconnect, a private note and the [conditional release example](24-traceable-actions.md#example-review). Record simulated and physical-device results separately. General dictation, cross-app voice commands, calendar integration, automatic voice identification and cloud sharing are outside this sequence.

[Recorder test results](recorder-evidence.md) separate the Windows and Mac replays from outstanding real-device checks.

## Delivery order

Qualify the desktop and data boundaries first. Verify the hosted account and billing path in staging, then test the signed installers, public site and rollback together. An open decision blocks the affected release claim only.

## Decisions

Record the decision, owner and date or link a decision record in the last column. The team can fill these in as it decides what to ship.

| ID | Input needed | Affected work | Decision record |
| --- | --- | --- | --- |
| D1 | [Desktop matrix](desktop-evidence.md). Windows x64 and native Mac candidates, explicit cloud choice and capability checks. Standard builds exclude rooms and unattended agents. | APP, MEET, WORK, DIST, WEB | Scope set, hardware gates pending |
| D2 | Hosting, database, identity provider, regions and environment owners | API provisioning and AUTH integration | Axum, Supabase Auth and PostgreSQL, Railway deployment configuration. Environment owners and regions pending. |
| D3 | When sign-in is required, how local profiles are associated and how switching users works | AUTH, SEC, WEB | Sign-in is optional for local work and required for included speech or answers. [Profile association](account-evidence.md) is explicit. |
| D4 | Billing owner, plan identifiers, prices, billing intervals, Plus and Pro allowances, trial rules, offline grace, cancellation and post-plan access | API, PAY, AUTH, WEB | [Personal subscription required for code changes](04-billing.md#plans). Free app and transcription during beta. Plus and Pro will include transcription and AI answers. [Transcription limits per plan](../../service/README.md#included-transcription-per-plan) and [AI answers per plan](../../service/README.md#ai-answers) are built and off by default. Final prices, limits, AI provider and funding pending. |
| D5 | [Manual updates and recovery](../desktop-updates.md). Release maintainer owns the signed catalog. The current policy covers profile format 1. Review it before any incompatible [workspace migration](13-workspace-removal.md). Restore the previous verified app with its matching profile for rollback. | APP, DIST, OPS, FLAT | Policy set, signing identities pending |
| D6 | Retention, deletion, recovery copies, diagnostic consent and approved support access | SEC, AUTH, API, OPS | Open |
| D7 | Performance budgets, service alert thresholds, incident owner, beta exit criteria and accepted exceptions | MEET, OPS and release sign-off | Open |
| D8 | Default appearance and mapping of legacy theme choices | THEME, FLAT | [Dark by default, Light or Auto by choice](16-appearance.md#how-to-verify) |
| D9 | Public company and product name, official website and visual identity | BRAND, APP, AUTH, PAY, DIST, WEB | [Commit Bird · commitbird.com](18-brand.md#identity). Keep the bird and gold palette. |

## How to track work

1. Pick an ID such as `MEET-01`. Search existing issues first. In the spec’s Evidence section, record the owner, current state and issue or PR link. Keep related changes in one reviewable unit.
2. Verify the current behavior before implementing anything. If a check fails, record expected and observed behavior, make the smallest relevant change, then repeat that check and adjacent regressions.
3. Use **In progress**, **Blocked** or **Verified**. A blank entry means unclaimed. A blocked entry names the missing input or failed test. A checked box means the acceptance criteria have evidence. Mock results cannot close a physical-device check.
4. For a feature excluded from the release, link the scope decision and verify its absence wherever specified. Record remaining work explicitly. A skipped test is not a pass.
5. When the technical checks for a launch item pass, link the evidence from [TODO.md](../../TODO.md). Leave the launch item open until its other commitments are met.

Copy this line under **Evidence** in the relevant spec. Replace the placeholders and update the same entry as work progresses.

```text
ID | Owner | State | Commit or build | Environment | Result or blocker | Issue, PR or report
```

For example, if the Windows meter test passes and the Mac is unavailable, keep MEET-01 unchecked. Attach the Windows result and record the missing Mac run. No second copy of the checklist is needed.

## Release evidence

Start with the [platform matrix](desktop-evidence.md#platform-matrix) and [desktop test guide](../../rust/TESTING.md). For each candidate, collect test results by OS and architecture, installer hashes, upgrade and rollback results, staging billing tests, recovery drill, beta feedback and known limitations. Keep private data and credentials out of reports.
