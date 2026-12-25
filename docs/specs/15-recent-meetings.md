# REC · Remove Recent meetings from the sidebar

[Technical launch plan](README.md) · [Launch checklist](../../TODO.md#simplify-desktop-navigation-and-first-launch)

## Starting point

The original Home page showed Recent meetings with dated rows or an empty message. Saved meetings already hid the section. The recent list also helped identify existing profiles during setup and supplied meeting details when a search excludes the open record.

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

**REC-03 · 25 December 2026 · Back from a search result.** The [Intel Mac preview on ce0d2e3](https://github.com/gabrielmendes98/commit-bird/actions/runs/51843150549/job/160278355187) passed 44 launch checks including Back, Forward and a missing record. On [Apple Silicon at e296da2](https://github.com/gabrielmendes98/commit-bird/actions/runs/51844391997/job/160282341139) both arrows were available and one search result remained, but the measured controls still showed the detail after Back. The search count alone cannot establish that the list returned.

The [navigation handler](../../rust/crates/app/src/ui/desktop.rs) now clears an unedited selection on the way back to results and requests a fresh frame when restoring the archive. The shared check requires the displayed controls, selected view and arrows to agree. The Mac timeout report includes workspace frame counts and selection flags. All Windows desktop targets compiled. Simulated snapshots rejected stale controls, an incorrect selection, a lost result and a missing arrow. A timeout fixture kept the test title out of diagnostics. Native verification remains open.

**REC-01 to REC-03 · 25 December 2026.** The sidebar no longer maintains an eight-meeting cache. The [archive](../../rust/crates/app/src/ui/home/meetings.rs) uses the open record's timestamps even when a rename removes it from the results. Returning to the archive restores the last search for this session. [Profile detection](../../rust/crates/core/src/history.rs) checks meeting filenames without loading transcripts. The [setup test](../../rust/crates/app/src/ui/onboarding/tests.rs) covers a profile with saved meetings and no keys or settings. OS permission checks remain in place.

On Windows, 240 core tests passed, including preserving twelve records across a rename and reopen. The locked desktop test targets compiled. The [shared fixture](../../rust/e2e/meeting_archive.py) rejected overwrites, missing records and changes to each stored field. The [Apple Silicon preview on `e255a25`](https://github.com/gabrielmendes98/commit-bird/actions/runs/51836746440/job/160257946637) passed all 32 launch checks on macOS 26.7.3. The [Mac launch test](../../rust/e2e/macos_desktop.py) verified search focus, Back and Forward, the rename, a second launch and preservation of all twelve records. The separate Mac Rust job failed a [temporary file check](08-privacy.md#evidence). The [Windows scenario](../../rust/e2e/hidden_desktop_archive.py) passed 19 checks on both [e255a25](https://github.com/gabrielmendes98/commit-bird/actions/runs/51836746440/job/160257946239) and [81c4e0b](https://github.com/gabrielmendes98/commit-bird/actions/runs/51837415992/job/160260068151). The newer missing-record journey passed as part of the [38 Windows archive checks on c28cdcf](https://github.com/gabrielmendes98/commit-bird/actions/runs/51839798475/job/160267693694). Keep the cross-page keyboard, screenshot, upgrade with project links and live permission checks open.

**REC-03 · 25 December 2026 · Regression follow-up.** The [Apple Silicon preview on c28cdcf](https://github.com/gabrielmendes98/commit-bird/actions/runs/51839798475/job/160267693354) opened the oldest record but timed out waiting for Back to restore its search. The [visit history](../../rust/crates/app/src/ui/shell/history.rs) now remembers the committed query even when the next result opens before a repaint. Five isolated history tests passed on Windows, including that sequence. The native cause and fix still need confirmation. The Mac check now reports the result count, available arrows and archive controls on failure without recording search terms or meeting titles.

Record the item ID, build or commit, environment, observed result and a link to the test or redacted report.
