# EDIT · Transcript editing and private notes

[Technical launch plan](README.md#meeting-experience) · [Launch checklist](../../TODO.md#improve-the-meeting-experience) · P1 · Phase 3

## Starting point

Correct a confirmed line without losing later speech or edits. Keep typed private notes separate from the existing generated recap, editable meeting notes and shared ticket text. Use [stable turn revisions](21-speech-and-speakers.md) and the current checkpoint and recovery flow. Coordinate speaker edits with [PEOPLE](22-meeting-participants.md).

## Acceptance criteria

- [ ] **EDIT-01 · Change one passage** — Edit a confirmed turn in the current or saved meeting. Show original wording, Save and Cancel. Preserve timing, source and turn ID. Keep partial results read-only. New speech cannot steal focus, move the caret or overwrite the draft. Cancel leaves the revision unchanged.
- [ ] **EDIT-02 · Revision and undo** — Commit a text or speaker correction as a new revision. Undo or revert restores prior content in another revision, including a grouped speaker change as one operation. Never reuse an old revision number. Detect stale edits before saving and offer review of both versions. Ignore late recognition results that would overwrite a confirmed correction.
- [ ] **EDIT-03 · Private notes** — Offer a clearly labeled private editor during and after the meeting. Keep the text locally under the original meeting and profile. Show Saving, Saved or a retryable error based on the write result. Switching pages, closing the overlay, pausing and ending must retain the text. Recap regeneration cannot replace it.
- [ ] **EDIT-04 · Explicit inclusion** — Exclude private notes from prompts, summaries, title generation, search previews, sharing, Markdown export, tickets and diagnostics by default. A person can explicitly include a selected passage for one named destination after previewing it. Show what will leave the device. Cancellation, unrelated requests and future exports inherit no permission. Warn that included text can appear in the resulting output.
- [ ] **EDIT-05 · Recovery** — Checkpoint confirmed speech, saved corrections, private notes and interruption events under the original meeting. After a crash restore the latest complete edits exactly once. Identify unsaved drafts separately. A failed write preserves the previous good copy and allows retry. Recovery starts no capture, provider request or GitHub write on its own.
- [ ] **EDIT-06 · Derived content** — Refresh the readable transcript, Find results and saved search after a correction. Mark affected generated recap passages and [linked drafts](24-traceable-actions.md) for review. Preserve manual changes on regeneration and retry. Never change a published ticket as a side effect of editing a transcript.
- [ ] **EDIT-07 · Deletion** — Delete private notes, turn revisions, speaker mappings, search entries, interruption records and recovery copies with the meeting. Prevent late writes from resurrecting it. Keep existing tickets with a clear unavailable-source state. Apply [retention and deletion rules](08-privacy.md) and preserve unrelated meetings.

## How to verify

Type a unique private phrase while receiving new speech, correct a different line and undo a speaker correction. Pause and resume. Force a quit after a confirmed save, then simulate a failed write and repeat recovery twice. Compare IDs, revision numbers, exact text and event counts. Retry a recap after a manual change. Verify plain-text legacy meetings remain readable.

Use mock endpoints to inspect the title, assistant, recap and ticket requests. Search the exported file and test logs for the phrase. Include only a selected fragment once and verify the rest stays private. Delete the meeting, restart and confirm the phrase and the meeting are absent from search and recovery. Repeat on Windows and macOS with disposable data.

## Implementation references

[History](../../rust/crates/core/src/history.rs) · [Checkpoints](../../rust/crates/app/src/meetings/checkpoint.rs) · [Recovery](../../rust/crates/app/src/meetings/recovery.rs) · [Recap](../../rust/crates/app/src/ui/home/recap.rs) · [Notes generation](../../rust/crates/ai/src/notes.rs) · [Recovery checks](../../rust/e2e/hidden_desktop_recovery.py)

## Evidence

Record tested interruption points, saved and recovered revisions, request and export exclusions, and deletion results using the [tracker format](README.md#how-to-track-work). Use synthetic phrases only.
