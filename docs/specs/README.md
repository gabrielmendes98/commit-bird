# Technical launch plan

**Draft for review on `main`.** Start with the [support matrix](01-desktop.md), then prove one complete meeting on Windows and macOS. In parallel, agree on the [account and access contract](02-backend.md) so the desktop, payment service and site can use the same examples.

Use the [launch checklist](../../TODO.md) for product decisions and launch sign-off. These specs cover 174 technical acceptance checks across 25 areas. The [Commit Bird identity](18-brand.md#identity) applies to the desktop app, company website and releases.

## Current verification

| Area | Evidence | Next step |
| --- | --- | --- |
| Accounts and transcription | [Development results](account-evidence.md) and [API, restore and browser checks](https://github.com/gabrielmendes98/commit-bird/actions/runs/51811115719) | Configure staging, verify email and real speech, measure usage and agree funding. |
| Desktop and packaging | [Windows and Mac results](desktop-evidence.md) | Check the runtime license entries, physical devices, native credentials, signatures and notarization on the release builds. |
| Desktop experience | [Navigation, appearance and permission tests](ux-evidence.md) and [meeting recovery](delivery-evidence.md) | Exercise installed upgrades and real provider access with disposable profiles. |
| Website | [Download verification](09-website.md#evidence) | Check public signed downloads and account activation once hosting and release artifacts exist. |
| Paid access | [Plan rules](04-billing.md#plans) and [Stripe Connect](stripe-connect.md) | Confirm the paid offering separately. The free beta disables purchases. |

Keep the tested source revisions and package hashes with their individual reports. The checks above come from different commits. Repeat the release matrix on one final candidate.

## Work tracker

Open the relevant spec to claim a task and record its evidence. The counts below describe scope. An unchecked item may already have working code and still need a test on the release build.

From the repository root, list open tasks across all specs with ripgrep.

```sh
rg --no-heading '^- \[ \] \*\*' docs/specs
```

| Spec | Checks | Suggested starting point |
| --- | ---: | --- |
| [APP · Desktop compatibility and updates](01-desktop.md) | 8 | APP-01 and APP-02. Record platform results. |
| [API · Backend and infrastructure](02-backend.md) | 7 | API-05. Draft account and access examples. |
| [AUTH · Product accounts and local profiles](03-accounts.md) | 7 | AUTH-05. Exercise existing profiles with test identities. |
| [PAY · Subscription and billing integration](04-billing.md) · [Stripe Connect seller payments](stripe-connect.md) | 8 | PAY-03. Model duplicate and delayed events. |
| [DIST · Trusted Windows and macOS distribution](05-distribution.md) | 7 | DIST-05. Inventory what each package contains. |
| [MEET · Meeting capture and reliability](06-meetings.md) | 9 | MEET-01. Measure independent audio sources. |
| [WORK · Saved work, GitHub and coding sessions](07-workspaces.md) | 9 | WORK-02. Check the ticket destination after recovery. |
| [SEC · Security, privacy and data isolation](08-privacy.md) | 7 | SEC-01. Map current data flows. |
| [WEB · Website integration and downloads](09-website.md) | 6 | WEB-02. Test download metadata with fixtures. |
| [OPS · Continuous integration and release operations](10-release.md) | 10 | OPS-01. Audit which changes trigger checks. |
| [DOC · Repository maintenance and documentation](11-maintenance.md) | 5 | DOC-01. Trace remaining dependencies. |
| [NAV · Back and Forward](12-navigation.md) | 6 | NAV-02. Trace visits to pages, details and Settings. |
| [FLAT · Remove workspaces](13-workspace-removal.md) | 8 | FLAT-02. Inventory linked records in a populated profile. |
| [SIDE · One sidebar](14-sidebar.md) | 6 | SIDE-01. Verify all nine destinations on a fresh profile. |
| [REC · Remove Recent meetings](15-recent-meetings.md) | 3 | REC-03. Check other uses of the recent-meetings list. |
| [THEME · Light, Dark and Auto](16-appearance.md) | 7 | THEME-02. Verify existing preferences before migration. |
| [PERM · Required permissions at launch](17-permission-onboarding.md) | 7 | PERM-01. Check required grants on each supported OS. |
| [BRAND · Commit Bird identity and migration](18-brand.md) | 8 | BRAND-01. Audit the new names and verify the repository rename. |
| [LIVE · Live transcript](19-live-transcript.md) | 6 | LIVE-01. Find a passage while new speech arrives. |
| [LISTEN · Listening intelligence](20-listening-intelligence.md) | 7 | LISTEN-02. Disconnect one input during a call. |
| [TURN · Speech and speakers](21-speech-and-speakers.md) | 7 | TURN-01. Replay reordered speech with stable turn IDs. |
| [PEOPLE · Meeting participants](22-meeting-participants.md) | 5 | PEOPLE-01. Add a listener who never speaks. |
| [EDIT · Transcript editing and private notes](23-transcript-editing.md) | 7 | EDIT-01. Correct a line while the next one arrives. |
| [TRACE · Traceable meeting actions](24-traceable-actions.md) | 6 | TRACE-01. Connect one proposed action to two supporting turns. |
| [DESK · Mouse navigation, card actions and saved meetings by project](28-desktop-navigation-and-actions.md) | 8 | DESK-01. Connect mouse side buttons to page history. |

## Meeting experience

These proposals adapt the Wispr Flow meeting review to Commit Bird. The four phases describe an implementation sequence for the [meeting backlog](../../TODO.md#improve-the-meeting-experience). Decide which phases to ship when setting the release scope. The existing MEET, WORK and SEC checks still apply.

| Phase | Priority and scope | Evidence before expanding |
| --- | --- | --- |
| 1. Read back during a call | P0 · LIVE and LISTEN together | A reader can find, copy and return to live speech during a source interruption. Search adds no speech requests. |
| 2. Preserve each passage | P1 · TURN | Existing meetings still open. Turn IDs and timing survive retries. Measure separate audio streams before changing the mixed default. |
| 3. Review and recover | P1 · PEOPLE and EDIT together, using TURN records | Corrections survive a crash, silent listeners stay unassigned and private notes stay out of default requests and exports. |
| 4. Trace meeting outcomes | P2 · TRACE using TURN references and EDIT revisions | A changed source triggers review. Retrying a confirmed action produces one ticket in the intended project. |

Use the same disposable meeting on Windows and macOS across phases. Include two overlapping voices, a silent listener, a headset disconnect, a private note and the [conditional release example](24-traceable-actions.md#example-review). Record simulated and physical-device results separately. General dictation, cross-app voice commands, calendar integration, automatic voice identification and cloud sharing are outside this sequence.

## Delivery order

| Stage | Work that can proceed together | Evidence to move forward |
| --- | --- | --- |
| 1. Establish the baseline | APP platform checks, MEET and WORK regression tests, SEC data inventory, DOC audit and OPS triggers. Draft the API contract. Inventory existing profile data, routes, theme choices, permission checks and BRAND identifiers. | Candidate matrix with explicit gaps, one meeting and one project workflow traced end to end, and API request and response examples. |
| 2. Build the service and packages | API and AUTH integration. Implement FLAT migration with SIDE and REC. Develop NAV, THEME and PERM in parallel. Rehearse DIST packaging and APP updates. Use fixtures for PAY and WEB. | Two test accounts remain isolated. An upgraded profile retains its linked work. A new user completes required permissions, navigates in both directions and can change appearance. |
| 3. Connect the paid journey | PAY lifecycle, WEB activation, SEC deletion and OPS staging. Finalize DIST signing and test each artifact. | A staging user can buy, activate on a second device, manage billing and cancel. Each installer passes clean installation and upgrade tests. |
| 4. Qualify the release | Repeat MEET, WORK, SEC and the six desktop changes on the actual candidates. Verify the BRAND reset and company website. Run the OPS recovery drill, beta and DOC walkthrough. | A release report ties the exact artifacts to their results, rollback target, known limitations and owner decision. |

Start independent work at any stage. A missing decision blocks only its affected integration or release claim. Use synthetic data and test services while waiting.

## Decisions

Record the decision, owner and date or link a decision record in the last column. The team can fill these in as it decides what to ship.

| ID | Input needed | Affected work | Decision record |
| --- | --- | --- | --- |
| D1 | [Desktop matrix](desktop-evidence.md). Windows x64 and native Mac candidates, explicit cloud choice and capability checks. Standard builds exclude rooms and unattended agents. | APP, MEET, WORK, DIST, WEB | Scope set, hardware gates pending |
| D2 | Hosting, database, identity provider, regions and environment owners | API provisioning and AUTH integration | Axum, Supabase Auth and PostgreSQL, Railway deployment configuration. Environment owners and regions pending. |
| D3 | When sign-in is required, how local profiles are associated and how switching users works | AUTH, SEC, WEB | Sign-in is optional for local work and required for included speech. [Profile association](account-evidence.md) is explicit. |
| D4 | Billing owner, plan identifiers, prices, billing intervals, Plus and Pro allowances, trial rules, offline grace, cancellation and post-plan access | API, PAY, AUTH, WEB | [Personal subscription required for code changes](04-billing.md#plans). Free app and transcription during beta. Plus and Pro will include transcription and AI answers. [Transcription limits per plan](../../service/README.md#included-transcription-per-plan) and [AI answers per plan](../../service/README.md#ai-answers) are built and off by default. Final prices, limits, AI provider and funding pending. |
| D5 | [Manual updates and recovery](../desktop-updates.md). Release maintainer owns the signed catalog. The current policy covers profile format 1. Review it before any incompatible [workspace migration](13-workspace-removal.md). Restore the previous verified app with its matching profile for rollback. | APP, DIST, OPS, FLAT | Policy set, signing identities pending |
| D6 | Retention, deletion, recovery copies, diagnostic consent and approved support access | SEC, AUTH, API, OPS | Open |
| D7 | Performance budgets, service alert thresholds, incident owner, beta exit criteria and accepted exceptions | MEET, OPS and release sign-off | Open |
| D8 | Default appearance and mapping of legacy theme choices | THEME, FLAT | [Proposed migration](16-appearance.md#how-to-verify) |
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

Start with the [existing readiness report](../rust-app-readiness.md) and [desktop test guide](../../rust/TESTING.md). For each candidate, collect test results by OS and architecture, installer hashes, upgrade and rollback results, staging billing tests, recovery drill, beta feedback and known limitations. Keep private data and credentials out of reports.

The baseline for these drafts is [the launch checklist on main](https://github.com/gabrielmendes98/commit-bird/blob/e258e97d459749e544767d5dea5bb64b401bef4c/TODO.md). The source links in individual specs refer to its original line numbers.
