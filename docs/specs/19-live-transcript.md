# LIVE · Live transcript

[Technical launch plan](README.md#meeting-experience) · [Launch checklist](../../TODO.md#improve-the-meeting-experience) · P0 · Phase 1

## Starting point

A reader should be able to find a decision, copy the exact words and catch up without pausing the call. Extend the existing transcript list and its follow control. Keep [archive search](15-recent-meetings.md) separate. This work needs no new speech provider or stored transcript format.

## Acceptance criteria

- [ ] **LIVE-01 · Find in this meeting** — Open Find from the visible transcript or with Ctrl+F on Windows and Cmd+F on macOS. Scope the shortcut to the transcript, including its split view. Leave text editors, Code terminals and archive shortcuts alone. Search all confirmed passages locally, including rows outside the viewport.
- [ ] **LIVE-02 · Navigate matches** — Match literal text regardless of case. Highlight the current match, announce its position and total, and offer Previous and Next. Enter advances and Shift+Enter reverses, wrapping at either end. Show an explicit empty result and recover when matching speech arrives. Escape closes Find and restores focus.
- [ ] **LIVE-03 · Keep the reader’s place** — Scrolling up, selecting text or opening a match suspends automatic scrolling. Anchor the viewport and match to a passage and text offset across new speech, wrapping, resizing and returning from the overlay. If a correction removes a match, refresh the count and tell the reader. Never jump silently to a different passage.
- [ ] **LIVE-04 · Copy a passage** — Preserve a multi-line selection across incoming speech and scrolling. Standard Copy copies only selected words in reading order, excluding timestamps, status markers and controls. Keep Copy transcript as a distinct explicit action. With no selection, the keyboard shortcut leaves the clipboard unchanged.
- [ ] **LIVE-05 · Return to live** — Count newly confirmed transcript rows while the reader is away from the end. Ignore partial updates, retries, pauses and status events. Return to live scrolls to the latest words, clears the count and resumes following. After End, offer the last line without implying capture is running. Reset search and selection when changing meetings or profiles.
- [ ] **LIVE-06 · Readable status** — Show the [listening states and interruption markers](20-listening-intelligence.md) without moving the selected passage. Distinguish speech from events with text and icons. Keep focus visible, results readable in both themes and controls reachable by keyboard in narrow windows. Find, copy and navigation must cause zero additional provider requests.

## How to verify

On Windows and macOS, replay the same disposable transcript twice, first untouched and then with Find open. Put “staging” in three confirmed rows, including one off screen. Select result 2, append four confirmed rows including a fourth match, send a duplicate and resize. Expect the same words highlighted, “2 of 4” and four new lines. Copy across two rows, dismiss Find and return to live. Check exact clipboard text and compare request counts with the untouched run.

Repeat with an empty transcript, punctuation, accented words, a source gap, an ended meeting and a second profile. Use temporary passage IDs before [durable turns](21-speech-and-speakers.md) arrive. Do not store search queries in diagnostics.

## Implementation references

[Transcript](../../rust/crates/app/src/ui/home/transcript.rs) · [Chat and follow behavior](../../rust/crates/app/src/ui/home/chat.rs) · [Windows Home checks](../../rust/e2e/hidden_desktop_home.py) · [Mac desktop checks](../../rust/e2e/macos_desktop.py)

## Evidence

Record the build, OS, view, match and new-line counts, clipboard result and request-count comparison using the [tracker format](README.md#how-to-track-work).
