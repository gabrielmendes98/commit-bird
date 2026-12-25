# FLAT · Remove workspaces

[Technical launch plan](README.md) · [Launch checklist](../../TODO.md#simplify-desktop-navigation-and-first-launch)

## Starting point

In older profiles the active workspace filters projects, tickets, coding sessions and the meetings that Ask AI can read. Personal is implicit. Each GitHub workspace associates a signed-in account with an organization or repository owner. Removing the switcher alone would strand records and lose the account used for GitHub operations.

Use one set of project and meeting views per local profile. Let users choose a project, repository or GitHub account directly where needed. Preserve [product account isolation](03-accounts.md) and coordinate the navigation changes with the [unified sidebar](14-sidebar.md).

## Acceptance criteria

- [ ] **FLAT-01 · Direct access** — Remove workspace creation, selection, switching and removal from the app. Cover Settings, the rail, commands, meeting setup, imports, Saved meetings and project actions. Open Projects, Board, Pull requests and Code directly. Verify search, filters, counts and recent destinations across former workspaces, including when Meeting focus ends.
- [ ] **FLAT-02 · Profile migration** — Read `workspaces.json`, `meeting-workspaces.json`, `workbench-settings.json`, `projects.json`, tickets and saved sessions together. Preserve stable IDs, links, edits, preferences and GitHub account and owner associations. Keep unassigned meetings and local projects available. Distinguish same-named projects by folder or repository. Never merge records by display name.
- [ ] **FLAT-03 · Safe upgrade** — Check the profile before any store opens. Treat missing markers as format 1. If the new layout is incompatible, update the format guard and release policy together. Stage and validate the complete conversion before switching to it. Test interruption, retry, corrupt files and dangling references. Preserve originals and report unresolved records. A second launch must leave an already migrated profile intact.
- [ ] **FLAT-04 · Meeting destinations** — Select a project or **No tickets** directly. If several previous automatic destinations conflict, ask the user to choose before drafting. An interrupted recap keeps its original project. Change the visible board during capture and retry recovery twice. Verify that notes survive, each accepted ticket appears once and existing tickets stay linked to their original projects.
- [ ] **FLAT-05 · Meeting privacy** — Show which meetings Ask AI will use. A selected meeting supplies only its own content. For a general question, require an explicit scope before including meetings from previously separate groups. Verify the outgoing request with distinct test phrases in each group. Never silently expand the old scope to the entire profile.
- [ ] **FLAT-06 · GitHub identity** — Select the account and owner when adding a repository. Keep the corresponding identity with each connected project and board. Show the account, target and proposed changes before writes. Test repository access, issue sync, member invitations, PRs and pushes with two signed-in accounts. Missing access must prompt recovery without switching the CLI login or substituting another account. Cached roles never authorize a write.
- [ ] **FLAT-07 · Linked work** — Reopen direct and ticket-based Code sessions, worktrees, reviews and PRs by their original project and repository IDs. Recheck the folder before resuming. Test duplicate repository names and the same remote issue visible through two accounts. Keep pending edits distinct and prevent duplicate publication. Migration must never start a terminal or publish to GitHub.
- [ ] **FLAT-08 · Release coverage** — Replace workspace commands, probes and fixtures with direct project and account paths. Update the [workbench checks](07-workspaces.md), help, screenshots, landing page demo and links. Retain legacy fixtures for upgrades. Confirm that standard builds still exclude rooms. If a later build enables them, verify that existing participants can reach the intended project room across devices.

## How to verify

On both packaged platforms, test an empty profile, an older Personal-only profile and a populated profile with two GitHub accounts, two organizations, a shared board and an unfinished recap. Use disposable repositories and test identities. Compare record IDs, links, counts and edited content before and after migration. Check the mock request log for unintended reads or writes. Restore the previous verified app with its matching profile backup.

Run the Rust workspace tests and the Windows regression cases `github`, `people`, `shared`, `projects`, `recovery`, `notes`, `direct`, `code` and `pulls`. Repeat the customer workflows on macOS. Run the site build and verify that the navigation and examples match the app.

## Implementation references

[Workspace records](../../rust/crates/core/src/workbench/workspaces.rs) · [Workbench settings](../../rust/crates/core/src/workbench/settings.rs) · [Profile guard](../../rust/crates/app/src/profile.rs) · [Rollback drill](../desktop-updates.md#rollback-drill) · [GitHub and boards](../../rust/docs/WORKBENCH.md) · [Meeting recovery](../../rust/docs/MEETINGS.md) · [Site example](../../site/src/components/WorkspaceSwitcher.tsx)

## Evidence

**FLAT-06 · 25 December 2026 · Member invitations.** The [confirmation checks](../../rust/crates/app/src/people.rs) require current organization or repository permissions and the same recipient, team, seat warning and visibility. Cancellation rechecks the complete pending row. The [controller](../../rust/crates/app/src/workbench/people.rs) binds the panel and replies to the selected destination and account. A missing, ambiguous or changed saved account stops dispatch.

On Windows, all 249 core tests passed and the locked desktop targets compiled. A separate Rust harness ran 20 GitHub and People unit tests and one scenario against the local fake GitHub CLI. The scenario made 87 simulated API calls across two accounts. It verified four intended writes, no account switch, no duplicate send or cancellation and no write after a role, seat, visibility, pending row or saved account change. The [hidden desktop scenario](../../rust/e2e/hidden_desktop_people.py) and live two-account checks remain open.

**FLAT-04 and FLAT-05 · 25 December 2026 · Retry and restart.** All 248 Windows core checks passed, including a [combined archive and account test](../../rust/crates/core/tests/meeting_history.rs). It blocks a team import while storage is unavailable, retries with the original ID, reopens the saved records, rejects a mixed-account request and prevents a duplicate save.

**FLAT-04 and FLAT-05 · 25 December 2026 · Destination and archive writes.** Selecting a project on Meeting leaves the visible board in place. The capture keeps its chosen account and offers only destinations from that account until it ends. A missing previous destination still allows **No tickets**. Imported and captured transcripts enter search only after the account link is saved. The app checks the saved link before requesting drafts and again before accepting them. A change to the saved owner, a stale link map or an unreadable file blocks the affected operation.

On Windows, 247 core tests passed and all desktop targets compiled. The [recovery scenario](../../rust/e2e/hidden_desktop_recovery.py) now starts on a different board from the selected project and simulates an unavailable ownership file during import. Keep the full desktop run, interrupted capture with board changes, repeated recovery and provider request inspection open.

[Desktop implementation and verification](delivery-evidence.md) separates automated results from outstanding device and service checks.

**FLAT-05 · 25 December 2026 · Windows development checks.** The [source picker](../../rust/crates/app/src/ui/home/scope.rs) requires an explicit selection for mixed profiles. The saved meetings list marks which matching records may be sent, up to eight. The [request builder](../../rust/crates/app/src/workbench/archive.rs) accepts those reviewed IDs or one directly opened meeting. A changed selection, account mismatch, missing record or unreadable [ownership file](../../rust/crates/core/src/workbench/workspaces.rs) stops the group request. A failed ownership file load also blocks replacement of that file.

All 245 core tests passed, including same-named owners with different accounts, malformed links and ownership changes. Two isolated tests of the request builder with the real history and AI libraries passed. Distinct synthetic phrases established which content reached the provider payload. A later arrival was excluded and an unavailable record stopped the request. No network call was made. Windows desktop test targets compiled, all 32 Node tests passed and the 37 Python scripts parsed. The [Windows mock scenario](../../rust/e2e/hidden_desktop_github.py) exercises the picker and outgoing requests. Native execution on both platforms and a signed upgrade still need evidence.

**FLAT-08 · 25 December 2026 · Screenshot fixture.** [S45](../../rust/crates/app/src/shots.rs) now opens the shared [ticket actions](../../rust/crates/app/src/ui/board/card.rs) and shows the board refresh tooltip. The unused workspace menu, its probes and the old rail target were removed. An isolated Windows fixture test using the real core records verified that the card and its project point to the same GitHub board and owner. The desktop all-targets check and all 32 Node tests passed. The rendered image, remaining legacy commands and packaged upgrade journeys still need review.

**FLAT-01 and FLAT-07 · 25 December 2026 · Code navigation.** The [session links](../../rust/crates/app/src/workbench/code/destinations.rs) resolve the original project, repository and folder or a visible ticket with the matching owner, ID and number. The sidebar, command search and visit history recheck the selected destination. A delayed tab selection cannot switch owners. Restarting a terminal also checks the stored destination. No profile files are converted.

Two isolated Rust tests on Windows used real core records with a minimal desktop state. They passed for duplicate project names, moved folders, switching boards with an open session, a hidden issue and mismatched owners. The desktop all-targets check passed. The [direct session](../../rust/e2e/hidden_desktop_direct.py) and [ticket session](../../rust/e2e/hidden_desktop_code.py) scenarios now check the original tab or ticket after leaving its board, including the mock CLI start count. Native execution, replacement of a live worktree, cross-account PRs, product account isolation and signed upgrades still need evidence.

Record the item ID, build or commit, environment, observed result and a link to the test or redacted report.
