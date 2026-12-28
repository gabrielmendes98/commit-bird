# EDIT · Transcript editing and private notes

[Technical launch plan](README.md#meeting-experience) · [Launch checklist](../../TODO.md#improve-the-meeting-experience) · P1 · Phase 3

## Starting point

Correct a confirmed line without losing later speech or edits. Keep typed private notes separate from the existing generated recap, editable meeting notes and shared ticket text. Use [stable turn revisions](21-speech-and-speakers.md) and the current checkpoint and recovery flow. Coordinate speaker edits with [PEOPLE](22-meeting-participants.md).

## Acceptance criteria

- [x] **EDIT-01 · Change one passage** — Edit a confirmed turn in the current or saved meeting. Show original wording, Save and Cancel. Preserve timing, source and turn ID. Keep partial results read-only. New speech cannot steal focus, move the caret or overwrite the draft. Cancel leaves the revision unchanged.
- [x] **EDIT-02 · Revision and undo** — Commit a text or speaker correction as a new revision. Undo or revert restores prior content in another revision, including a grouped speaker change as one operation. Never reuse an old revision number. Detect stale edits before saving and offer review of both versions. Ignore late recognition results that would overwrite a confirmed correction.
- [x] **EDIT-03 · Private notes** — Offer a clearly labeled private editor during and after the meeting. Keep the text locally under the original meeting and profile. Show Saving, Saved or a retryable error based on the write result. Switching pages, closing the overlay, pausing and ending must retain the text. Recap regeneration cannot replace it.
- [x] **EDIT-04 · Explicit inclusion** — Exclude private notes from prompts, summaries, title generation, search previews, sharing, Markdown export, tickets and diagnostics by default. A person can explicitly include a selected passage for one named destination after previewing it. Show what will leave the device. Cancellation, unrelated requests and future exports inherit no permission. Warn that included text can appear in the resulting output.
- [x] **EDIT-05 · Recovery** — Checkpoint confirmed speech, saved corrections, private notes and interruption events under the original meeting. After a crash restore the latest complete edits exactly once. Identify unsaved drafts separately. A failed write preserves the previous good copy and allows retry. Recovery starts no capture, provider request or GitHub write on its own.
- [x] **EDIT-06 · Derived content** — Refresh the readable transcript, Find results and saved search after a correction. Mark affected generated recap passages and [linked drafts](24-traceable-actions.md) for review. Preserve manual changes on regeneration and retry. Never change a published ticket as a side effect of editing a transcript.
- [x] **EDIT-07 · Deletion** — Delete private notes, turn revisions, speaker mappings, search entries, interruption records and recovery copies with the meeting. Prevent late writes from resurrecting it. Keep existing tickets with a clear unavailable-source state. Apply [retention and deletion rules](08-privacy.md) and preserve unrelated meetings.

## How to verify

Type a unique private phrase while receiving new speech, correct a different line and undo a speaker correction. Pause and resume. Force a quit after a confirmed save, then simulate a failed write and repeat recovery twice. Compare IDs, revision numbers, exact text and event counts. Retry a recap after a manual change. Verify plain-text legacy meetings remain readable.

Use mock endpoints to inspect the title, assistant, recap and ticket requests. Search the exported file and test logs for the phrase. Include only a selected fragment once and verify the rest stays private. Delete the meeting, restart and confirm the phrase and the meeting are absent from search and recovery. Repeat on Windows and macOS with disposable data.

## Implementation references

[History](../../rust/crates/core/src/history.rs) · [Checkpoints](../../rust/crates/app/src/meetings/checkpoint.rs) · [Recovery](../../rust/crates/app/src/meetings/recovery.rs) · [Recap](../../rust/crates/app/src/ui/home/recap.rs) · [Notes generation](../../rust/crates/ai/src/notes.rs) · [Recovery checks](../../rust/e2e/hidden_desktop_recovery.py)

## Evidence

| ID | Owner | State | Commit or build | Environment | Result or blocker | Issue, PR or report |
| --- | --- | --- | --- | --- | --- | --- |
| EDIT-01–07 | Codex | Verified | [e53c565](https://github.com/gabrielmendes98/commit-bird/commit/e53c56586a8ba760c1d512b900dd4dd0302aa386) | Windows live and saved meeting rehearsals, native Rust and Mac archive checks | Revision safety, local notes, scoped sharing, recovery and deletion | [Platform checks](21-speech-and-speakers.md#platform-checks) |

Open **Review → Edit** on a confirmed passage. **Undo correction** creates a newer revision. A transcript change flags the recap and leaves existing notes intact. **Mark recap reviewed** does not approve changed ticket sources.

**Private notes → Save locally** confirms that the write succeeded. An unsaved draft stays in the running app. Only a confirmed save is recoverable after process termination. In a saved meeting, select part of the saved note and choose **Preview Markdown with selection**. **Copy once** sends the preview to the clipboard. The next export uses the default public fields.

- The [live review rehearsal](../../rust/e2e/hidden_desktop_review.py) types while another passage arrives, corrects speech, pauses and resumes. A blocked checkpoint location leaves the last complete file intact. Retry saves the pending text. Two cold launches recover the same IDs, revisions, events and notes without sending a request.
- The [request rehearsal](../../rust/e2e/hidden_desktop_projection.py) caught an empty result from Ask that could displace confirmed words before End. The corrected flow accepts new passages only from the same recording. All three mock calls contain the spoken fixture. None contains the private text, participant name or local turn ID. Deleting the meeting and restarting removes all three private markers across the test profile and keeps the ticket.
- [Core checks](../../rust/crates/core/tests/review.rs) cover stale saves, search, late speech, manual edits, selection-only copying, subsequent exports and a late write after deletion. [Saved notes checks](../../rust/e2e/hidden_desktop_notes.py) hold the recap until the user has edited the meeting.

The Mac archive exercise covers opening and dismissing the editors. The forced write failure and the live typing sequence used the Windows desktop.
