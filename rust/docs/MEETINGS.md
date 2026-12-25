# Where meetings come from

The desktop app supports three ways to get a transcript in **Saved meetings**, with notes and optional tickets.

| Way | Who hears it | Names in the transcript |
| --- | --- | --- |
| Start listening | This PC: its speakers, its microphone, or both | No |
| A voice room (`ROOMS.md`) | The PC of the person who takes the notes | Yes |
| Import a transcript file | Nobody; somebody else wrote it down | Yes, when the file has them |

One recorder for each meeting. While this PC is in a room, it does not listen to its own speakers, or the other voices would be in the transcript twice.

**Consent.** Tell everyone before you start transcribing. In a voice room, a team member must confirm that everyone knows before taking notes. Guests cannot start notes.

## Files

The meeting file keeps the format of the original app. What it has no place for is in `meeting-extras.json`, by meeting id: the source (`agent`, `import`, `room`) and who spoke, with the GitHub login when a room knows it. A meeting that is not in that file was heard by this PC.

What somebody said is a paragraph `Name: what was said` in the transcript. Names and words come from outside, so:

- a name is one short line without a colon, the words are one line, and characters that cannot be seen are taken out;
- a paragraph belongs to a person only when the name is in `meeting-extras.json`. Nobody can write a line for somebody else by saying "Ana: yes".

## Project selection and recovery

Choose a project on **Meeting** before listening, or choose **No tickets**. The account selected at the start stays with that capture through pause, resume and changes to the board you are viewing. During capture you can change the ticket destination within the same account. Imports keep the account selected when the import begins. Rooms keep their own destination. Meetings stay on this PC.

Selecting a project here leaves the board you are viewing unchanged. If the original account cannot be saved, **End** keeps the session open and a transcript import stays out of search. Fix the storage problem and retry **End** or import the file again. If the saved account changes while drafts are being prepared, the app stops before adding tickets. Check the account and project before retrying.

In **Saved meetings**, use **Review project link** to replace a missing project or choose **No project** to clear an old link. Opening an action item suggests a folder only when one destination matches the meeting account and any saved project. Choose a folder or session yourself if several match. Check the account shown next to the project before moving instructions to another account.

Opening Codex or Claude Code checks the saved meeting, account, project and local folder again. A changed destination leaves the instructions available to copy. Save meeting edits before opening Code. You still review the text before pasting it into your own CLI session.

**End and quit** saves the transcript and records unfinished work locally. When you reopen the app, **Saved meetings** shows progress. An interrupted recap resumes first. Drafts use the project selected when the meeting ended, even if another board is now open. Existing notes and tickets take precedence. A provider failure or a change of AI provider requires **Retry** or **Retry tickets** in the saved meeting. A deliberate stop cancels automatic drafting.

If a required device permission is revoked, recording stops. Restore access and resume recording explicitly. Open **Saved meetings** to retry interrupted notes and draft tickets separately. Restoring permissions or reopening the app leaves those requests paused. Completed notes and existing tickets stay in place. A provider might already have received a request before the interruption.

Each unfinished meeting has a small `meeting-recovery/<meeting-id>.json` file with the provider name, project ID and processing states. It is removed after completion or meeting deletion. Existing meetings without a record stay untouched.

During capture the app saves completed transcript segments, timestamps and the destination in the local profile under `interrupted-captures`. After a crash it restores the last written snapshot to **Saved meetings**. Check the transcript and choose **Retry** before generating notes or drafts. The app preserves existing notes and leaves the snapshot out of search if the original account cannot be restored. Recovery cannot reconstruct raw audio or words that had yet to reach disk.

## Automatic tickets

On the **Meeting** page choose a project under **When this meeting ends, create tickets for**. The app remembers this project. If old destinations conflict or the project is missing, automatic drafting waits for a new choice. A voice room keeps its separate preference.

| It does | It never does |
| --- | --- |
| Draft tickets on the Board of this PC, all in To do | Approve or move a ticket |
| Name an owner only when somebody in the meeting took the work | Assign anybody on GitHub |
| Wait while Meeting focus is on | Publish an issue, open a terminal or start work |
| Make them once for each meeting | Try again by itself after a failure. It says why, once |

A transcript under 400 characters and the **No tickets** choice both skip automatic drafting. Neither changes the meeting’s workspace.

To check restart recovery on Windows, build `commit-bird` and `commit-bird-mock` and run the following from the Rust directory. The check uses a disposable profile, synthetic audio and a local test provider.

```powershell
python e2e/hidden_desktop_recovery.py target/debug/commit-bird.exe target/debug/commit-bird-mock.exe
```

## Unattended meetings (paused)

The standard desktop build uses background listening and cannot send a bot. Previously saved meetings remain available. You can still recover a pending transcript or request deletion of a previous service copy.

The provider instructions below apply only to developer builds compiled with `--features meeting-agent`. In those builds, the sender must confirm consent. The agent joins under the supplied name and respects admission and sign-in requirements.

You need an account at one of two services, with a key of your own. The app has no server in between and sends you no bill; the service charges your account there.

| | Skribby | Vexa |
| --- | --- | --- |
| Address | The service | The service, or a copy you run yourself |
| While people speak | Its live connection, and asking again | Asking again every few seconds |
| Line in the chat | Yes | No: its interface has no field for it |

1. **Settings → Meeting agent**: choose the service and enter the key.
2. **Meeting → Send an agent**: paste the link. The link goes to that service once. It is in no file, log or ticket, and neither is a passcode in it.
3. The line on the page says where the agent is, from asking to join to its end. **Call it back** makes it leave.
4. At the end the words are saved here and the service is asked to delete its copy, unless you chose to keep it there.

When the app was closed in between, the Meeting page offers the transcript. Nothing is fetched by itself.

**Where the key and the link go.** Only to the address in Settings. `COMMIT_BIRD_AGENT_BASE_URL` counts only in a run with a data folder of its own (`COMMIT_BIRD_DATA_DIR`), which is how the tests run: the environment can also come from a `.env` file, and Settings would not show it.

**The live connection** gets no key, and its address comes from an answer of the service. The app opens it only to the same host, or within `skribby.io` for the usual address. Otherwise the log says that it was not opened, and the words come when the app asks again. Skribby's documents do not name the host, so this was not seen with the real service.

### TODO — Commit Bird’s own service for unattended meetings

- [ ] Build a Commit Bird–hosted agent for meetings the user cannot attend. Keep background listening on this PC as the default for attended calls. Sending an agent must always be an explicit choice.
- [ ] Reuse the provider interface in `ai/src/meeting_agent.rs` alongside Skribby and Vexa. Support a visible participant name, consent confirmation, lobby refusal, recall and clear failure states. Never send an agent automatically if local audio fails.
- [ ] Verify that a user can close the desktop app after dispatch, reopen it and recover one transcript and recap. Test remote deletion and retry after an interruption. Keep meeting links and passcodes out of logs and saved meeting records.

## Where it is in the code

| File | What |
| --- | --- |
| `core/src/workbench/meetings.rs` | Sources, speakers, the side file |
| `core/src/workbench/transcript_file.rs` | Reading `.vtt`, `.srt`, `.docx` and text files |
| `core/src/workbench/agent_runs.rs` | `agent-runs.json`: runs whose words are not saved yet, without links |
| `ai/src/meeting_agent.rs` | The services behind one trait |
| `ai/src/speakers.rs` | Transcription with one stream for each person |
| `app/src/meetings.rs` | The end of every meeting: save, names, notes, tickets |
| `app/src/agents.rs`, `app/src/rooms.rs` | Agents and rooms |
| `app/src/workbench/auto.rs` | Automatic tickets |
