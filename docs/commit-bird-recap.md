# Meeting recap

When you end a local meeting with a transcript, **Briefing** opens from Meeting or Transcript. If you’re working elsewhere, using stealth mode, or have unsaved meeting edits, open the recording from **Saved meetings** when you’re ready. Every saved meeting opens in Briefing.

If you choose **End and quit**, reopen the app to finish the recap and any requested draft tickets. **Saved meetings** shows their progress. **Retry tickets** repeats only the failed drafting step. The meeting keeps the workspace shown under **Save to** when listening began, even if you switched boards during the call.

## Briefing

The transcript is saved first. You can read it, ask a question, or write notes while the summary is being prepared. If the provider fails, **Retry** uses the saved transcript. Notes you edited take precedence over a late summary.

![Briefing with the launch decision, rollback rule and next steps](commit-bird-recap/briefing.png)

A time beside a decision opens the matching transcript line. The time must appear in both the decision and the transcript. Meetings without timecodes keep the **Transcript** button. Speaker initials appear only for sources with known speakers.

Check a next step to mark it complete. **Save changes** writes the checkbox to the original Markdown notes. **Reset** discards unsaved changes. **Edit notes** opens the full Markdown editor, including any sections the recap didn’t recognize.

## Action board

Use the pencil on a row to edit the task, owner or due date, or choose **Add task**. Apply your changes, then save the meeting. Owners are suggestions. Adding a name does not assign an issue on GitHub.

![Action board with tasks selected for local ticket drafts](commit-bird-recap/action-board.png)

Checkboxes here choose which unfinished tasks to include in ticket drafts and the follow-up. Select **Draft tickets** to review the list and destination. **Add to Board** creates one local draft per selected item. No extra AI request is made. Publishing requires a separate action. For the existing transcript-based workflow, use **More → Create tickets with AI**.

## Follow-up

Edit the subject or body and choose **Copy email** to paste the result into your mail client. The app never sends the email. **Shorten** keeps selected tasks and trims the overview. **Full draft** restores the longer version.

![Follow-up showing the selected tasks and editable email](commit-bird-recap/follow-up.png)

The subject and message autosave on this PC, separately from the original notes. Return to **Follow-up** after restarting to finish an edited email. **Rebuild draft** asks before replacing the edited body. Deleting the meeting also removes its follow-up and local timing data.

## Work on an action

Use the code file icon on an unfinished item in **Briefing** or **Action board**. The preview includes the task, owner, due date and meeting decisions. You can edit the instructions and copy them, create a local ticket from the original task, or pick an available project folder and launch Codex or Claude Code. **Review and paste** shows the text again before it enters the terminal. Wait for the tool to be ready for a new task. It may act on the text immediately after you confirm. Closing the tab discards the prepared instructions.

Under **Saved meetings**, **Open actions** groups unfinished tasks by meeting. Select a meeting to review its decisions or mark a task complete. Save changes to update the list. Combine the workspace, project and date filters with a text search. A matching passage appears on the card. Project matches include manually linked meetings and meetings with tickets for that project. **Link project** works without a ticket. Asking across the filtered list still uses at most eight matching meetings from the active workspace.

New local transcripts show elapsed times based on when the transcription arrived. These approximate times are grouped to avoid breaking up a phrase on every update. The original transcript is preserved separately. Older meetings remain readable without timing information.

## Reproduce the screens

Run the native stills from the Rust directory after building the app. They use a sample meeting and leave your settings untouched.

```powershell
./target/debug/commit-bird.exe --shot RECAP --size 1280x800 --out target/briefing.png
./target/debug/commit-bird.exe --shot RECAP-BOARD --size 1280x800 --out target/action-board.png
./target/debug/commit-bird.exe --shot RECAP-MAIL --size 1280x800 --out target/follow-up.png
```
