# Where meetings come from

Every meeting ends the same way: a transcript in **Saved meetings**, notes, and tickets when you want them. There are four ways to get one.

| Way | Who hears it | Names in the transcript |
| --- | --- | --- |
| Start listening | This PC: its speakers, its microphone, or both | No |
| Send an agent to Google Meet, Teams or Zoom | A bot of a service you have an account with | Yes |
| A voice room (`ROOMS.md`) | The PC of the person who takes the notes | Yes |
| Import a transcript file | Nobody; somebody else wrote it down | Yes, when the file has them |

One recorder for each meeting. While this PC is in a room, it does not listen to its own speakers, or the other voices would be in the transcript twice.

**Consent.** Transcribing a meeting can need the consent of the people in it. Tell them before you start. The agent and the notes of a room do not start without a tick that says you did. In a room only people of the team can take notes, never a guest with a pass. An agent always carries the name you gave it and writes one line in the chat of the meeting, where the service can do that. The app never hides it and never gets around a lobby or a sign-in. A meeting that does not let it in is a normal end, said in words.

## Files

The meeting file keeps the format of the original app. What it has no place for is in `meeting-extras.json`, by meeting id: the source (`agent`, `import`, `room`) and who spoke, with the GitHub login when a room knows it. A meeting that is not in that file was heard by this PC.

What somebody said is a paragraph `Name: what was said` in the transcript. Names and words come from outside, so:

- a name is one short line without a colon, the words are one line, and characters that cannot be seen are taken out;
- a paragraph belongs to a person only when the name is in `meeting-extras.json`. Nobody can write a line for somebody else by saying "Ana: yes".

## Workspace and recovery

**Save to** shows the destination before you start listening. When several workspaces are available, choosing one here also switches the active workspace. A local meeting keeps that choice through pause, resume and changes to the board you are viewing. Imports use the workspace selected when the import begins. Agents remember the workspace at dispatch. Rooms use their own workspace. Meetings stay on this PC.

**End and quit** saves the transcript and records unfinished work locally. When you reopen the app, **Saved meetings** shows progress. An interrupted recap resumes first. Drafts use the project selected when the meeting ended, even if another board is now open. Existing notes and tickets take precedence. A provider failure or a change of AI provider requires **Retry** or **Retry tickets** in the saved meeting. A deliberate stop cancels automatic drafting.

Each unfinished meeting has a small `meeting-recovery/<meeting-id>.json` file with the provider name, project ID and processing states. It is removed after completion or meeting deletion. Existing meetings without a record stay untouched. Recovery begins with an archived transcript and does not restore unsaved audio from a process crash.

## Automatic tickets

On the **Meeting** page, or in the dialog of an agent or a room, choose a project under **When this meeting ends, create tickets for**. Then its end makes draft tickets there. Each workspace remembers its own choice.

| It does | It never does |
| --- | --- |
| Draft tickets on the Board of this PC, all in To do | Approve or move a ticket |
| Name an owner only when somebody in the meeting took the work | Assign anybody on GitHub |
| Wait while Meeting focus is on | Publish an issue, open a terminal or start work |
| Make them once for each meeting | Try again by itself after a failure. It says why, once |

A transcript under 400 characters and the **No tickets** choice both skip automatic drafting. Neither changes the meeting’s workspace.

To check restart recovery on Windows, build `meeting-copilot` and `copilot-mock` and run the following from the Rust directory. The check uses a disposable profile, synthetic audio and a local test provider.

```powershell
python e2e/hidden_desktop_recovery.py target/debug/meeting-copilot.exe target/debug/copilot-mock.exe
```

## The agent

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

**Where the key and the link go.** Only to the address in Settings. `COPILOT_AGENT_BASE_URL` counts only in a run with a data folder of its own (`COPILOT_DATA_DIR`), which is how the tests run: the environment can also come from a `.env` file, and Settings would not show it.

**The live connection** gets no key, and its address comes from an answer of the service. The app opens it only to the same host, or within `skribby.io` for the usual address. Otherwise the log says that it was not opened, and the words come when the app asks again. Skribby's documents do not name the host, so this was not seen with the real service.

### TODO — Meeting Copilot’s own service for unattended meetings

- [ ] Build a Meeting Copilot–hosted agent for meetings the user cannot attend. Keep background listening on this PC as the default for attended calls. Sending an agent must always be an explicit choice.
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
