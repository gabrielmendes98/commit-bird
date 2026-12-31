# 26 · Meeting recorder

Keep a narrow, resizable Commit Bird window beside the call. The observed window had All notes, title, date, Add to folder, My thoughts, Transcript, Summary, a running clock, a consent reminder and Stop listening. Use the Kite identity and current theme. Reuse our own meeting store and [review records](23-transcript-editing.md).

## Acceptance

- [x] **NOTE-01** Default to Transcript. Show elapsed time, confirmed speech in order and status through pauses and interruptions. Keep the live edge in view with a way to read back. Empty states distinguish waiting for speech and waiting for a summary.
- [x] **NOTE-02** Let a user set a title before stop, file the note locally and save My thoughts privately. Keep automatic naming for untitled calls. Edits survive the recording checkpoint and archive. Preserve new speech during edits and reject stale note writes.
- [x] **NOTE-03** A single stop finishes the same recording and selects Summary. Show pending, missing and failed recap states honestly. Show the saved result when available. Preserve a clear path to the full meeting, review, rename, delete with confirmation and All notes.
- [ ] **NOTE-04** Opening settings, arranging windows or closing the view never starts or stops the microphone. Clear the view and transient state at profile or privacy boundaries. Keep private notes out of the overlay, default clipboard, assistant and summary.

## Verification

Use disposable speech and a unique private marker. Switch tabs, rename, file, type while speech arrives, reopen, end from another control and restart. Verify the persisted record and that default exports and assistant requests exclude the marker. Check recovery and storage failure. Test narrow layouts in both appearances.

## Evidence

The [current checks](recorder-evidence.md#current-validation) include saving a private edit from the native Mac recorder and verifying that the private marker stays out of copied text. The packaged checks use fictional saved meetings and do not open audio devices.

| ID | Owner | State | Commit or build | Environment | Result or blocker | Report |
| --- | --- | --- | --- | --- | --- | --- |
| NOTE-01–04 | Codex | Desktop replays passed | 77e8dbc | Windows and macOS 26 | Synthetic speech, private checkpoint, end, saved summary and clean copy passed. Saved-note editing also passed in native Intel and Apple silicon packages. Real audio and physical checks remain separate. | [Recorder verification](recorder-evidence.md) |
