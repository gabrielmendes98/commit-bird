# LIVE · Live transcript

[Technical launch plan](README.md#meeting-experience) · [Launch checklist](../../TODO.md#improve-the-meeting-experience) · P0 · Phase 1

## Starting point

A reader should be able to find a decision, copy the exact words and catch up without pausing the call. Extend the existing transcript list and its follow control. Keep [archive search](15-recent-meetings.md) separate. This work needs no new speech provider or stored transcript format.

## Acceptance criteria

- [x] **LIVE-01 · Find in this meeting** — Open Find from the visible transcript or with Ctrl+F on Windows and Cmd+F on macOS. Scope the shortcut to the transcript, including its split view. Leave text editors, Code terminals and archive shortcuts alone. Search all confirmed passages locally, including rows outside the viewport.
- [x] **LIVE-02 · Navigate matches** — Match literal text regardless of case. Highlight the current match, announce its position and total, and offer Previous and Next. Enter advances and Shift+Enter reverses, wrapping at either end. Show an explicit empty result and recover when matching speech arrives. Escape closes Find and restores focus.
- [x] **LIVE-03 · Keep the reader’s place** — Scrolling up, selecting text or opening a match suspends automatic scrolling. Anchor the viewport and match to a passage and text offset across new speech, wrapping, resizing and returning from the overlay. If a correction removes a match, refresh the count and tell the reader. Never jump silently to a different passage.
- [x] **LIVE-04 · Copy a passage** — Preserve a multi-line selection across incoming speech and scrolling. Standard Copy copies only selected words in reading order, excluding timestamps, status markers and controls. Keep Copy transcript as a distinct explicit action. With no selection, the keyboard shortcut leaves the clipboard unchanged.
- [x] **LIVE-05 · Return to live** — Count newly confirmed transcript rows while the reader is away from the end. Ignore partial updates, retries, pauses and status events. Return to live scrolls to the latest words, clears the count and resumes following. After End, offer the last line without implying capture is running. Reset search and selection when changing meetings or profiles.
- [x] **LIVE-06 · Readable status** — Show the [listening states and interruption markers](20-listening-intelligence.md) without moving the selected passage. Distinguish speech from events with text and icons. Keep focus visible, results readable in both themes and controls reachable by keyboard in narrow windows. Find, copy and navigation must cause zero additional provider requests.

## How to verify

On Windows and macOS, replay the same disposable transcript twice, first untouched and then with Find open. Put “staging” in three confirmed rows, including one off screen. Select result 2, append four confirmed rows including a fourth match, send a duplicate and resize. Expect the same words highlighted, “2 of 4” and four new lines. Copy across two rows, dismiss Find and return to live. Check exact clipboard text and compare request counts with the untouched run.

Repeat with an empty transcript, punctuation, accented words, a source gap, an ended meeting and a second profile. Use temporary passage IDs before [durable turns](21-speech-and-speakers.md) arrive. Do not store search queries in diagnostics.

## Implementation references

[Transcript](../../rust/crates/app/src/ui/home/transcript.rs) · [Chat and follow behavior](../../rust/crates/app/src/ui/home/chat.rs) · [Windows Home checks](../../rust/e2e/hidden_desktop_home.py) · [Mac desktop checks](../../rust/e2e/macos_desktop.py)

## Evidence

| ID | Owner | State | Commit | Environment | Result | Report |
| --- | --- | --- | --- | --- | --- | --- |
| LIVE-01–06 | Codex | Verified | [b0cdc54](https://github.com/gabrielmendes98/commit-bird/commit/b0cdc54a0a10627b11653a7cbf54f68139f30297) | Windows 10 Pro 19045, macOS 26 | Local replay and packaged Mac checks | [Windows and Intel Mac](https://github.com/gabrielmendes98/commit-bird/actions/runs/52168629835) · [Apple Silicon](https://github.com/gabrielmendes98/commit-bird/actions/runs/52168626957) |
| LIVE-01–06 | Codex | Verified | [2cc2043](https://github.com/gabrielmendes98/commit-bird/commit/2cc2043721d6c66384c8235a1ff1ad9ae2457460) | Windows and macOS | Repeated with paid answers and persistent terminals | [Windows and Apple Silicon](https://github.com/gabrielmendes98/commit-bird/actions/runs/52174166374) · [Intel Mac](https://github.com/gabrielmendes98/commit-bird/actions/runs/52174169152) |

- [Shared desktop replay](../../rust/e2e/live_transcript.py) searched 55 passages. Result 2 of 3 stayed selected as four lines arrived, including a fourth match. Replaying the same update left the count at four. Two selected rows copied as `STAGING.` and `Passage 17.` with a single newline. Search matched accented letters and literal punctuation. A corrected match that disappears requires explicit navigation.
- [Windows reader](../../rust/e2e/hidden_desktop_live.py) passed 27 checks, including Ctrl+F during capture and Escape during pause. The local mock saw zero extra requests. The [split view replay](../../rust/e2e/hidden_desktop_listening.py) retained the query at wide and compact widths. A separate Windows run with the original and white palettes checked the selection across resize and overlay toggles, whole-transcript copy and an untouched clipboard after clearing the selection.
- An earlier Apple Silicon replay timed out while selecting two rows. The test driver now gets its pointer coordinates from the rendered row. The Intel and Apple Silicon packages each passed 58 desktop checks on macOS 26.7.3, including selection and exact clipboard checks in disposable profiles. The automation clipboard is isolated from the system clipboard.
