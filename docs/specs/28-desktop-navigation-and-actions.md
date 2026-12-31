# 28 · Mouse navigation, card actions and saved meetings by project

[Technical launch plan](README.md) · [Desktop checklist](../../TODO.md#simplify-desktop-navigation-and-first-launch) · [Navigation rules](12-navigation.md)

Use the mouse side buttons to retrace your visits. Right-click a ticket or saved meeting, or open its **…** menu, to edit or delete it. Saved meetings opens in the **By project** view. Switch to **By date** to see the original chronological list.

## 1. Use the mouse side buttons anywhere in the main window

The desktop framework exposes Back and Forward as mouse events on Windows and macOS. Route both through [the existing navigation handler](../../rust/crates/app/src/ui/desktop.rs) and [visit history](../../rust/crates/app/src/ui/shell/history.rs). Register once at the main window, including the Settings layout.

- [x] **DESK-01** One press of mouse button 4 goes back one visit. Button 5 goes forward one visit. Match the arrows and keyboard shortcuts on pages, detail views and Settings. At either end, stay put. A new destination after Back clears Forward.
- [x] **DESK-02** Restore the selected item, filters, search text and scroll position. Skip deleted records. Respect unsaved edits, dialogs, shortcut recording and terminal input. Leave the current visit intact when blocked. Navigation must never start a terminal, change recording state or repeat a GitHub action.

## 2. Right-click a Board ticket

Extend the [card menu](../../rust/crates/app/src/ui/board/card.rs) and reuse the [ticket editor and confirmation](../../rust/crates/app/src/ui/board/ticket.rs). The target is the individual ticket under the pointer, even when several cards are selected.

- [x] **DESK-03** Right-click anywhere on a ticket to show **Open**, **Edit ticket** and the existing actions, followed by **Delete ticket**. Edit opens the ticket with the title focused and the other fields available. Right-click alone never opens, moves, selects or publishes a ticket.
- [x] **DESK-04** Confirm deletion by ticket number and title. For a shared ticket, explain that the GitHub issue stays on GitHub and Commit Bird stops importing it. Use the existing delete command. Cancel leaves the card unchanged. On success, keep the current column, filter and scroll position where possible.

## 3. Right-click a saved meeting

Apply the same menu behavior to [meeting cards](../../rust/crates/app/src/ui/home/meetings.rs), search results and [meetings with open actions](../../rust/crates/app/src/ui/home/filters.rs). Reuse the [meeting commands](../../rust/crates/app/src/controller.rs) so the list and detail view handle changes consistently.

- [x] **DESK-05** Offer **Open**, **Rename**, **Edit notes**, **Change project** and **Delete meeting**. Rename and Edit notes focus the corresponding field in the existing editor. Change project lists eligible projects and **No project**. Refresh the list after saving and retain the current search and filters.
- [x] **DESK-06** Confirm deletion using the meeting title and date. Explain that the local transcript, notes and private meeting data will be removed. Preserve linked tickets. Prevent late recap or recovery work from restoring the meeting. Keep the item visible if deletion fails and explain how to retry.

**Shared menu behavior** — Right-click and the **…** button open the same actions. Support macOS secondary click, keyboard access, Escape and outside-click dismissal. Keep the menu inside the window and return focus after dismissal. Recheck the record ID, account, access and busy state before acting, including after confirmation. A refresh must never redirect an action to the next row.

## 4. Group Saved meetings by project

- [x] **DESK-07** Default to **By project** with collapsible sections and matching counts. Order projects by latest matching meeting and meetings newest first. Show the project on each card. Offer **By date** for the current flat view. Restore the view, expanded groups and scroll position on Back.
- [x] **DESK-08** Show each meeting once. Apply search, date, project and open-action filters before grouping. Preserve existing ticket-based project matches. Keep [Ask AI](../../rust/crates/app/src/workbench/archive.rs) tied to the same reviewed meeting IDs regardless of section order or collapse state. Keep included meeting counts visible on collapsed sections.

Use [validated project links](../../rust/crates/app/src/workbench/links.rs) and the current account. Grouping is a display change and writes no assignments. Only **Change project** updates the direct link.

| Existing meeting data | Where the meeting appears |
| --- | --- |
| A valid direct project link | Under that project. If a different project filter matches through a ticket, show why it matched. |
| No direct link and one eligible project through tickets | Under that project with a **Via ticket** label. |
| No direct link and several eligible projects through tickets | Once under **Multiple projects**, with project labels and a way to choose a primary project. |
| No eligible links | Under **No project**, with **Change project** available. |
| A saved link is missing or cannot be verified | Under **Review project link**. Keep the meeting accessible without exposing another account's project details. |

Clearing a direct link leaves ticket relationships intact. Explain any **Via ticket** placement in the project picker. Use stable IDs so same-name projects stay separate. Recompute groups after renaming, linking, removing a project or deleting a meeting.

## 5. Verification

| Test journey | Expected result |
| --- | --- |
| Saved meetings → search → meeting → linked ticket → Code → Back twice → Forward | Return to the meeting, then the same ticket. The terminal launch count stays unchanged. Repeat with a draft and with an unavailable record. |
| Right-click one of two selected tickets → Edit → Save → Delete → Cancel → confirm | Only the targeted ticket changes. Repeat with a shared issue and verify no remote deletion. |
| Rename one of two same-title meetings → edit notes → change project → restart | Only that meeting moves. Search and the project count reflect the saved changes. Delete it and verify that linked tickets remain. |
| Mix unassigned, ticket-only, multi-project and stale links → filter → collapse → switch views | Each result appears once. Group counts add up to the result total. The same meeting IDs reach Ask AI. |

The automated checks include unit tests for event routing and group membership, plus [layout](../../rust/e2e/hidden_desktop_layout.py), [Board](../../rust/e2e/hidden_desktop_workbench.py), [shared tickets](../../rust/e2e/hidden_desktop_shared.py), [archive](../../rust/e2e/meeting_archive.py), [card actions](../../rust/e2e/hidden_desktop_card_actions.py) and [Mac desktop](../../rust/e2e/macos_desktop.py) coverage with disposable data. Run the [desktop regression suite](../../rust/TESTING.md). Record physical side-button and secondary-click checks on Windows and macOS separately from simulated input.

## Evidence for DESK-01 through DESK-08

The [latest Windows run](recorder-evidence.md#current-validation) exercised back and forward messages, secondary clicks, cancellation and saved meeting navigation. Record [physical input observations](recorder-evidence.md#device-checks) separately.

The checkboxes track implementation. We tested the final desktop sources at [36b0a45](https://github.com/gabrielmendes98/commit-bird/commit/36b0a4573286389fb51787d1f767fff54789a858) on 29 December 2026.

| Environment | What was verified |
| --- | --- |
| Windows, isolated desktops | The layout test posted mouse side-button messages, including in Settings. The card and archive tests exercised five meetings with identical titles, two projects, overlapping ticket links and a missing link. They verified edits after restart, cancellation and deletion of the intended record. The shared Board test used a simulated GitHub repository. |
| [macOS 15](https://github.com/gabrielmendes98/commit-bird/actions/runs/52610824704) and [macOS 26](https://github.com/gabrielmendes98/commit-bird/actions/runs/52613505570) on Apple silicon, [macOS 26 on Intel](https://github.com/gabrielmendes98/commit-bird/actions/runs/52612227902) | The packaged app passed simulated navigation and secondary-click checks. The date view repainted after a menu selection, and returning to the project view preserved the collapsed group. |
| [Windows](https://github.com/gabrielmendes98/commit-bird/actions/runs/52610699301/job/162799874720) and [macOS](https://github.com/gabrielmendes98/commit-bird/actions/runs/52610699301/job/162799875181) | The Rust validation jobs passed. On Windows, 1,170 workspace tests passed. Three additional checks passed using the public avatar endpoint, a disposable local account service and the simulated AI quality rehearsal. |

All 2,332 Windows checks passed across the local run and one rerun. The recap suite timed out waiting for the ticket confirmation dialog, then passed all 26 checks in isolation. The [hosted Windows job](https://github.com/gabrielmendes98/commit-bird/actions/runs/52607848068/job/162790116593) on the previous revision, `9ba9f28`, passed all 39 suites in one run before the menu redraw fix.

On `ff60127`, the [Windows rerun](recorder-evidence.md#browser-confirmation) passed the layout (64), archive (64) and card (13) suites. These checks simulate input. They do not establish how a particular mouse maps its buttons.

**Physical input remains unverified.** On a Windows PC and a Mac, use a physical five-button mouse with its standard button mapping. Open a sample meeting, press Back, Forward and Back, then right-click the card and dismiss its menu. Repeat the first two journeys, including a secondary click near the window edge. Record the mouse model, any remapping software and the observed result. On a Mac, also verify secondary click using a trackpad.
