# Meeting recap

When you end a local meeting with a transcript, **Briefing** opens from Meeting or Transcript. If you’re working elsewhere, using stealth mode, or have unsaved meeting edits, open the recording from **Saved meetings** when you’re ready. Every saved meeting opens in Briefing.

If you choose **End and quit**, reopen the app to finish the recap and any requested draft tickets. **Saved meetings** shows their progress. **Retry tickets** repeats only the failed drafting step. The meeting keeps the workspace shown under **Save to** when listening began, even if you switched boards during the call.

## Briefing

The transcript is saved first. You can read it, ask a question, or write notes while the summary is being prepared. If the provider fails, **Retry** uses the saved transcript. Notes you edited take precedence over a late summary.

![Briefing with the launch decision, rollback rule and next steps](kite-recap/briefing.png)

A time beside a decision opens the matching transcript line. The time must appear in both the decision and the transcript. Meetings without timecodes keep the **Transcript** button. Speaker initials appear only for sources with known speakers.

Check a next step to mark it complete. **Save changes** writes the checkbox to the original Markdown notes. **Reset** discards unsaved changes. **Edit notes** opens the full Markdown editor, including any sections the recap didn’t recognize.

## Action board

Use the pencil on a row to edit the task, owner or due date, or choose **Add task**. Apply your changes, then save the meeting. Owners are suggestions. Adding a name does not assign an issue on GitHub.

![Action board with tasks selected for local ticket drafts](kite-recap/action-board.png)

Checkboxes here choose which unfinished tasks to include in ticket drafts and the follow-up. Select **Draft tickets** to review the list and destination. **Add to Board** creates one local draft per selected item. No extra AI request is made. Publishing requires a separate action. For the existing transcript-based workflow, use **More → Create tickets with AI**.

## Follow-up

Edit the subject or body and choose **Copy email** to paste the result into your mail client. The app never sends the email. **Shorten** keeps selected tasks and trims the overview. **Full draft** restores the longer version.

![Follow-up showing the selected tasks and editable email](kite-recap/follow-up.png)

Once you edit the message, changing tabs or opening another meeting preserves your draft in this window. **Rebuild draft** asks before replacing your text. Copy anything you want to keep before closing the app.

## Reproduce the screens

Run the native stills from the Rust directory after building the app. They use a sample meeting and leave your settings untouched.

```powershell
./target/debug/meeting-copilot.exe --shot RECAP --size 1280x800 --out target/briefing.png
./target/debug/meeting-copilot.exe --shot RECAP-BOARD --size 1280x800 --out target/action-board.png
./target/debug/meeting-copilot.exe --shot RECAP-MAIL --size 1280x800 --out target/follow-up.png
```
