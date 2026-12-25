# SIDE · One sidebar for meeting and project pages

[Technical launch plan](README.md) · [Launch checklist](../../TODO.md#simplify-desktop-navigation-and-first-launch)

## Starting point

The previous rail switched between Home and a workspace. The current sidebar groups meeting and development pages in a single list.

Build the sidebar against the project and repository model in [workspace removal](13-workspace-removal.md). Coordinate the [header history](12-navigation.md) and [removal of Recent meetings](15-recent-meetings.md).

## Acceptance criteria

- [ ] **SIDE-01 · One navigation list** — Keep Meeting, Transcript, Saved meetings, Context library and Modes together. Group Board, Pull requests, Projects and Code with them in the same sidebar. Show all nine destinations once on every ordinary page, including on a fresh profile with no projects or GitHub connection.
- [ ] **SIDE-02 · Remove workspace controls** — Remove the workspace switcher, workspace menu, workspace-specific rail buttons and Add workspace entry. Remove the old switch actions from command search. Preserve access to project creation, repository refresh, people and invitations where supported, GitHub settings and the existing account and session controls.
- [ ] **SIDE-03 · Page and project context** — Highlight the current page when opening it through a row, a deep link, a command or Back and Forward. Show the relevant project or repository for project-specific work. Keep context-file counts, open ticket counts and pull request alerts accurate for the displayed scope. Check two projects with the same name.
- [ ] **SIDE-04 · Working sessions** — Keep direct and ticket-based Code sessions reachable with their running and attention indicators. Open the correct session without launching a duplicate. Preserve the meeting controls, live or paused status and access to Settings when moving between sections.
- [ ] **SIDE-05 · Layout and focus** — Test resizing, scrolling, collapsing, reopening, fullscreen and narrow windows. All rows must be reachable with the keyboard and pointer, including the final row above the session panel. A collapsed sidebar must offer a way to reopen it or reach the same pages. Preserve the separate Meeting focus restriction on work pages and restore them on exit.
- [ ] **SIDE-06 · Entry points** — Verify that the sidebar and commands cannot bypass [permission onboarding](17-permission-onboarding.md). After approval, check that local projects work without GitHub and that switching accounts cannot expose another account’s projects, alerts or session rows.

## How to verify

Start with an empty profile, then repeat with two projects, an active meeting, a running terminal and a pull request that needs attention. From Meeting, open each work page and return to Transcript without changing a workspace. Use the same route by keyboard, then collapse the sidebar and repeat from a narrow window.

Update the Windows `workbench`, `layout`, `subsessions`, `people` and `pulls` checks that rely on the old rail or workspace menu. Repeat on macOS. Check the resize divider and title bar with a maximized window. Refresh the affected UI guide and screenshots.

## Implementation references

[Sidebar](../../rust/crates/app/src/ui/shell/sidebar.rs) · [Project labels](../../rust/crates/app/src/workbench/links.rs) · [Page and session selection](../../rust/crates/app/src/ui/shell/places.rs) · [Command search and layout](../../rust/crates/app/src/ui/desktop.rs) · [Windows layout tests](../../rust/e2e/hidden_desktop_layout.py) · [UI guide](../../rust/docs/UI.md)

## Evidence

**SIDE-06 · 25 December 2026.** A [profile change](03-accounts.md) hides sidebar rows and pauses navigation until restart or failure. Commands and session links check the lock again when clicked. The [transition tests](../../rust/crates/app/src/account/transition_tests.rs) exercise the work lock independently of device approval. Switching between accounts with different alerts and session rows still needs a packaged desktop check.

**SIDE-01 through SIDE-05 · 25 December 2026.** The [Windows archive test](../../rust/e2e/hidden_desktop_archive.py) now opens all nine sidebar rows from an isolated profile without provider keys or projects. [Project labels](../../rust/crates/app/src/workbench/links.rs) distinguish duplicate names in the sidebar, archive, project links, Board and commands. A [test](../../rust/crates/app/src/workbench/tests.rs) covers same-named folders under different private paths. The previous rail name formatter has been removed. The [session test](../../rust/e2e/hidden_desktop_subsessions.py) checks navigation between a running session and an empty one without launching another tool.

The desktop test targets compiled on Windows. The new pointer and keyboard journeys still need native results. Keep narrow layouts, native Mac input, screenshots and account isolation open.

**SIDE-04 · 25 December 2026 · Session links.** The [sidebar](../../rust/crates/app/src/ui/shell/sidebar.rs) and [command palette](../../rust/crates/app/src/ui/desktop.rs) list direct and ticket sessions in the open local profile. Rows use session IDs. Ticket numbers distinguish matching titles. The app checks unsaved edits and the original destination before changing boards. The [Code navigation tests](13-workspace-removal.md#evidence) cover links within a single profile. Keyboard, narrow-window, live terminal and product account switching checks remain open.

Record the item ID, build or commit, environment, observed result and a link to the test or redacted report.
