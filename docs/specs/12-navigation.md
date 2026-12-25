# NAV · Back and Forward across app screens

[Technical launch plan](README.md) · [Launch checklist](../../TODO.md#simplify-desktop-navigation-and-first-launch)

## Starting point

The main window opens ten pages. Saved meetings, Board and Pull requests already have detail views with arrows that return to a specific list. Settings uses a separate full-window layout. A visit to a saved meeting currently opens the History page and then the meeting, so recording each action would add an extra stop.

Use one history for the main window after [permission onboarding](17-permission-onboarding.md). Apply the same rules to the [unified sidebar](14-sidebar.md), commands, shortcuts and links between pages.

## Acceptance criteria

- [ ] **NAV-01 · Header controls** — Show Back and Forward arrows in the header on every page, including Settings and detail views. Give each an accessible name and visible keyboard focus. Disable Back at the first visit and Forward at the latest visit. Check that the controls fit alongside page actions in narrow and fullscreen layouts. Label direct links to parent lists by destination.
- [ ] **NAV-02 · Destinations** — Cover Meeting, Transcript, Saved meetings, Context library, Modes, Board, Pull requests, Projects, Code and Settings. Distinguish visits within a page by stable IDs, including saved meetings, Saved answers, tickets, pull requests, projects, Code sessions and Settings sections. Restore the relevant selection, list filter and scroll position where available.
- [ ] **NAV-03 · Visit order** — Record one entry per successful screen change, including a direct link to a detail view. Reopening the same destination, rerendering, switching a layout or dismissing a dialog adds no entry. A blocked transition leaves both directions intact. A new visit after Back discards the forward path.
- [ ] **NAV-04 · Safe return** — Restore the current data for the destination without replaying the action that opened it. Preserve unsaved questions, meeting notes, ticket edits and Settings changes or offer a choice before leaving. Cancel keeps the current view and history position. Verify that navigation never starts or stops capture, submits a prompt, launches another terminal or repeats a GitHub write.
- [ ] **NAV-05 · Unavailable destinations** — Handle deleted records, closed sessions and revoked access without reopening stale content. Skip unavailable entries in the requested direction and explain when a destination is gone. Honor Meeting focus and permission restrictions. Clear history when switching product accounts or profiles.
- [ ] **NAV-06 · Input and window behavior** — Test mouse and keyboard navigation from the header, sidebar, command search and cross-page links. Keep dialogs, shortcut recording and terminal input in control of their keys. Verify that the floating overlay and tray do not create visits just by showing or hiding the window.

## How to verify

Run these journeys in the packaged Windows and macOS apps with disposable meetings and repositories. Record the displayed screen, selected record and enabled arrows at each step.

| Journey | Expected result |
| --- | --- |
| Meeting → Transcript → Settings → Back → Back → Forward | The arrows return to Transcript, then Meeting, then Transcript at its previous position. A new visit to Projects clears Forward. |
| Search Saved meetings → open a result → open a linked ticket → Code | Back returns to that ticket, then the saved meeting, then the filtered list. Forward restores the same session without starting a process. |
| Open a pull request directly from a ticket → Back | The ticket returns in one step. The separate link to all pull requests still opens the list. |
| Navigate during a live meeting, cancel an unsaved edit prompt, then revoke a permission | The session and draft survive ordinary navigation. Cancel leaves the route intact. Back cannot bypass the permission screen. |

## Implementation references

[Page model](../../rust/crates/app/src/model.rs) · [Actions](../../rust/crates/app/src/controller.rs) · [Main window](../../rust/crates/app/src/ui/workspace.rs) · [Header](../../rust/crates/app/src/ui/shell/header.rs) · [Settings layout](../../rust/crates/app/src/ui/settings/mod.rs) · [Desktop tests](../../rust/TESTING.md)

## Evidence

**NAV-01 through NAV-06 · 25 December 2026.** [Navigation](../../rust/crates/app/src/ui/desktop.rs) checks for missing destinations before committing a move and keeps both directions intact when an edit blocks it. The [history](../../rust/crates/app/src/ui/shell/history.rs) stores the scroll position, archive query and filters, Board columns, pull request filter and selected Code tab with each visit. [Session selection](../../rust/crates/app/src/workbench/code.rs) restores an existing session even when it has no terminal. Changing product profiles [restarts the app](../../rust/crates/app/src/account.rs), clearing the in-memory history.

On Windows the locked desktop test targets compiled. Four isolated history tests passed with stand-ins for UI values. They covered the 128-visit bound, independent searches, skipping in both directions and branching after Back. The [shared archive test](../../rust/e2e/meeting_archive.py) now temporarily hides a synthetic record. A local interruption check verified that its cleanup restores that record. The [Windows layout](../../rust/e2e/hidden_desktop_layout.py) and [Code session](../../rust/e2e/hidden_desktop_subsessions.py) scenarios cover shortcuts, Settings, collapsed navigation, session identity and unchanged launch counts. The [Windows run on c28cdcf](https://github.com/gabrielmendes98/commit-bird/actions/runs/51839798475/job/160267693694) passed all 56 layout, 35 session and 38 archive checks, with 1,951 desktop checks and 1,055 Rust tests passing overall. Two opt-in tests were skipped. This build predates the later cross-board session and access recovery changes. Packaged keyboard accessibility, changes to permissions during a meeting and cross-account journeys remain open.

Record the item ID, build or commit, environment, observed result and a link to the test or redacted report.
