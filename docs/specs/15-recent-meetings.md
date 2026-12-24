# REC · Remove Recent meetings from the sidebar

[Technical launch plan](README.md) · [Launch checklist](../../TODO.md#simplify-desktop-navigation-and-first-launch)

## Starting point

Home currently shows Recent meetings with dated rows or an empty message. Saved meetings already hides the section. The recent list also helps identify existing profiles during setup and supplies meeting details when a search excludes the open record.

Remove the sidebar section as part of the [unified sidebar](14-sidebar.md). Preserve access to the full archive through Saved meetings and Find a meeting.

## Acceptance criteria

- [ ] **REC-01 · Sidebar** — Remove the Recent meetings heading, rows, date labels, empty message, separator and unused spacing. Verify the absence of these elements and their keyboard targets on every page for empty and populated profiles, including after a meeting ends.
- [ ] **REC-02 · Discovery** — Keep Saved meetings accessible from the sidebar. Find a meeting opens the archive and focuses search. Search for an older record, open it and return to the same results. Check that a new meeting appears in the archive and that Saved answers and transcript imports remain reachable.
- [ ] **REC-03 · Data and setup** — Preserve existing records, titles, notes and links across an upgrade. If removing the recent-list cache, replace its remaining uses first. Check an open meeting outside the current search results and an existing profile with saved meetings but no provider keys. The profile must retain its history and complete the required [permission checks](17-permission-onboarding.md).

## How to verify

Use an empty profile and one with more than eight saved meetings. Open a recent and an older meeting through Saved meetings, rename one, restart and find it by its new title. Compare record IDs and counts before and after the upgrade.

Replace the Windows Home test’s `recentMeeting0` and `recentMeeting1` waits and clicks with checks for absence and a real search through the archive. Repeat the same steps on macOS. Update the sidebar description and affected screenshots.

## Implementation references

[Sidebar](../../rust/crates/app/src/ui/shell/sidebar.rs) · [Saved meetings](../../rust/crates/app/src/ui/home/meetings.rs) · [History loading](../../rust/crates/app/src/controller.rs) · [Onboarding](../../rust/crates/app/src/ui/onboarding.rs) · [Home test](../../rust/e2e/hidden_desktop_home.py) · [UI guide](../../rust/docs/UI.md)

## Evidence

Record the item ID, build or commit, environment, observed result and a link to the test or redacted report.
