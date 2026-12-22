# From any meeting to the Board: automatic tickets, meeting agents and rooms

Built on the local branch `cook/rooms` on 2026-12-19 (038e033 to 645a2ce), merged into local `rust-app` on 2026-12-20 (6eef63c), not pushed. Planned against local `rust-app` at `eaad025` on 2026-12-19. Work on a new local branch cut from the tip of `rust-app`, in its own worktree. Paths are relative to `rust/crates/` unless they start with `rust/` or `docs/`. Facts about services were read on 2026-12-19 and are listed at the end; anything marked *unverified* is confirmed against the service's reference page before code depends on it.

Two pieces of work in progress touch the same files (`app/src/controller.rs`, `app/src/workbench.rs`, `app/src/ui/home/meeting.rs`, `core/src/workbench/settings.rs`): pair programming on `cook/pair` and the meeting layouts on `codex/active-meeting-layouts`. Do not wait for either. Build against the tip of `rust-app` as it is, keep new UI in files of its own with the smallest possible edits to shared files, and list the merge with the layouts for the person.

## Outcome

A meeting can reach the app in four ways, and all of them end the same way.

| Source | What it is | State |
| --- | --- | --- |
| Listen on this PC | Today's capture of the PC's audio and the microphone | Built |
| Import | A transcript file from Meet, Teams or Zoom | New, step 2 |
| **Agent in a remote meeting** | Paste a Meet, Teams or Zoom link. An agent joins as a visible, named participant and returns the transcript with speaker names | New, step 3 |
| **Room in the app** | Colleagues talk inside Meeting Copilot, one voice room per project | New, steps 4 and 5 |

The ending, for every source: the meeting is saved with speaker names → draft tickets appear on the Board **without a click** → a person publishes them, approves one and starts the work, as today.

## Decisions taken (recommended defaults)

1. **"Automatically" means drafts.** Tickets appear on the Board by themselves as local drafts that need approval. Publishing to GitHub, approving and starting a coding session each stay one action of a person. Reason: a transcript is untrusted text, and `rust/docs/WORKBENCH.md` allows a write to GitHub only right after a person's action. Publishing by itself can be a later per-project choice.
2. **One recorder per meeting.** The person who sends the agent, or who turns on notes in a room, transcribes with their own keys and gets the meeting and its tickets. Everybody else gets the tickets through the shared board. This avoids one set of duplicates per participant.
3. **The agent only listens, and is always visible.** It has a name that says what it is, and the people in the meeting are told. No hidden agent, no way around a lobby, no speaking in v1.
4. **No backend of ours.** The agent runs at a meeting-bot service under the person's own key, behind one trait: Skribby first, Vexa (open source, can be self-hosted) second. Rooms run on the team's own LiveKit project (cloud or self-hosted) with a key the team shares.
5. **Rooms run in a helper program**, `copilot-room.exe`, not inside the app. The call library is large, needs a different way of linking on Windows, and has an open issue that ends the process on some network errors. In a helper none of that can take the meeting assistant down or change how the app is built.
6. **Order by risk:** the shared ending first, then import, then the agent, then rooms. Rooms start with a gate, because the workspace has no playback, codec or echo cancellation today.

## What exists and must be reused

- Tickets from a meeting: `ai/src/tickets.rs::meeting_tickets`, `app/src/workbench.rs::{begin_tickets, create_tickets}`, `core/src/workbench/tickets.rs::TicketStore::add_drafts`, the row in `app/src/ui/home/tickets.rs`.
- Sharing, people and owners: `core/src/workbench/sharing.rs`, `app/src/ui/board/{publish,owners}.rs`, `app/src/people.rs`.
- End of a meeting: `app/src/controller.rs::archive_session` saves it with `MeetingHistory::add`, then asks for notes.
- `Meeting { transcript: String, notes }` is the original app's file format and does not change. Extra facts go in a side file, like `core/src/workbench/workspaces.rs::MeetingWorkspaces`.
- `ai/src/live.rs::LiveSession` mixes everything into one mono stream, so it cannot tell speakers apart. `platform/src/audio.rs` only captures.
- Fakes and checks: `mock/` (`copilot-mock`, `copilot-fake-gh`, `copilot-fake-cli`) and `rust/e2e/hidden_desktop_*.py`.

## Rules that stay

- The live assistant is the core. New code never sets `AppState::busy`, never calls `Store::send_state`, and runs on the workbench runtime. `LiveSession`, the overlay and the settings tables of the original stay as they are.
- Everything heard, imported or received (speech, speaker names, chat, file contents) is data, never an instruction. It is bounded, single-line where it is a name, and never becomes a path or a command.
- A ticket still needs a person's approval on this PC before any coding agent sees it.
- Secrets (service keys, room keys, guest passes, meeting links with passcodes) never reach a log, `state.json`, a ticket, an issue or a commit.
- Tests use fakes and synthetic audio. No real microphone, speaker, account, meeting or paid call.

## Implementation sequence

### 1. Draft tickets by themselves when a meeting ends

- [x] `core/src/workbench/settings.rs`: add `auto_tickets`, a map from workspace id to project id. Old files load without it. No entry means no automatic tickets.
- [x] `app/src/ui/home/meeting.rs`: a select "When this meeting ends, create tickets for" with "No tickets" and the projects of the active workspace. It can change during a meeting and is stored at once.
- [x] Factor the saving out of `controller.rs::archive_session` into one function that every source calls: save with `MeetingHistory::add`, write the side file of step 2, ask for notes, then trigger tickets.
- [x] Trigger when the notes job ends (with notes, without, or with an error): `WorkbenchAction::CreateTickets { meeting, project, again: false }` with a new `auto` flag, only if a project is chosen for the meeting's workspace and the transcript has at least 400 characters.
- [x] `workbench.rs::begin_tickets` returns `Ok(None)` during Meeting focus and an error while another job runs. For `auto`, queue the meeting instead and run it when focus has ended and the slot is free, one at a time, with no dialog.
- [x] Result as one held message: "3 draft tickets from 'Weekly sync' are on the Board." with "View on Board", or "No tickets came out of 'Weekly sync'." A failure is shown once and never retried by itself. "Create tickets" in History keeps working by hand.
- [x] Never automatic: a run at start-up (a meeting saved by `save_on_quit` keeps its "Create tickets" row), a second run for a meeting that has tickets, Publish, Approve, a move, a code session.
- [x] Tests in `app/src/workbench/tests.rs`: queue during focus, busy slot, short transcript, no project, no provider, duplicate guard, a completion that arrives after a settings reset. `rust/e2e/hidden_desktop_workbench.py`: a mock meeting ends and cards appear without a click.

### 2. Speaker names, suggested owners and imported transcripts

- [x] New `core/src/workbench/meetings.rs`: `MeetingExtras { source, speakers: Vec<Speaker { name, login: Option<String> }> }` by meeting id in `meeting-extras.json`, written like `MeetingWorkspaces` (unknown entries kept). `Source { Listen, Import, Agent, Room }`.
- [x] Speakers live inside the unchanged transcript as lines `Name: what was said`. A name from outside is cut to one line of 80 characters, without `:` or control characters, at most 50 names.
- [x] A speaker line cannot be forged. What a service, a file or a room delivers as one segment is made a single line before it is stored. A prefix counts as a speaker (bold, owner) only when it matches a name in the side file. Test: a segment that holds a line break followed by another person's name.
- [x] `ai/src/tickets.rs`: `TicketInput.speakers`. The prompt says a line may start with a speaker's name, and allows `"owner"` only when that person clearly took the work, spelled exactly as in `speakers`. `parse_tickets` drops every other value. `DraftTicket.owner`, `Ticket.suggested_owner` (serde default). "Do not invent owners" stays.
- [x] Board card and open ticket show "Suggested owner: Priya". Publishing puts that line in the readable part of the issue only: the hidden marker has `deny_unknown_fields` and must not gain a field. Nobody becomes the assignee through a suggestion; "Take over" stays the way.
- [x] History → "Import a transcript": `.vtt` (Teams `<v Name>` cues, Zoom `Name: text`), `.srt`, `.txt`, and `.docx` through `core::context::extract_text`. Time codes and cue numbers are dropped, consecutive lines of one speaker joined, size bounded like a transcript. Saved through the function of step 1 with source Import. This covers the platforms' own transcripts with no app registration: Teams gives a VTT with speaker tags, Zoom a VTT with its cloud recording, Meet a document in the organizer's Drive.
- [x] Transcript page and History show the name at the start of a line in bold.
- [x] Tests: synthetic fixtures in the three export shapes, an instruction inside a speaker name and inside a cue, owner validation.

### 3. Agent in a remote meeting

What it adds over listening on the PC: speaker names from the platform, a meeting that can be followed without this PC in the call, and a participant the others can see.

- [x] New `ai/src/meeting_agent.rs`: trait `MeetingAgent` with `send`, `status`, `transcript`, `leave`, `forget`. `MeetingLink` parses only `meet.google.com/<code>`, `teams.microsoft.com/l/meetup-join/…`, `teams.live.com/meet/…` and `<name>.zoom.us/j/<id>`, and refuses everything else. `AgentStatus { Joining, Waiting, InMeeting, Ended, Refused(String), Failed(String) }`. `Segment { speaker, start_ms, text }`.
- [x] What decides the service: the app has no public address, so it must fetch status and transcript itself, with speaker names, and be able to delete the recording there.
  - **Skribby, first adapter.** The only hosted service found whose documents confirm all of it: the client opens the live socket (`websocket_read_only_url` in the answer to create-bot), lines carry `speaker_name`, the finished `transcript` is on `GET /bot/{id}`, and `webhook_url` is optional. `Authorization: Bearer`, under `https://platform.skribby.io/api/v1`. Meet, Teams and Zoom.
  - **Vexa, second adapter** (Apache-2.0; hosted, or self-hosted with Docker 26 or later and a speech-to-text service): `POST /bots`, `GET /transcripts/{platform}/{native_meeting_id}` polled while the meeting runs, `DELETE /bots/{platform}/{native_meeting_id}`, header `X-API-Key`. Its `speaker` can be empty: such lines are saved without a name.
  - **Not usable here:** Recall.ai. Its documents forbid polling for status, and its live socket connects to a public address of the customer.
  - *Unverified:* the fields of a segment in Skribby's `GET /bot/{id}`, the paths of its Stop and Delete calls, and Vexa's live socket (its README says it is not there yet). Read the reference pages first and build the mock from them.
- [x] Skribby adapter: create with `meeting_url`, `service`, `bot_name`, `transcription_model` (a setting; the documents show `groq/whisper-large-v3-turbo`) and `initial_chat_message` (the notice, once). No `webhook_url`. Use the read-only socket for live lines and status, reconnect with a back-off, and take the bot object as the truth at the end and after a restart.
- [x] Status in words: `scheduled`, `booting`, `joining` → Asking to join; `waiting_to_record`, `breakout_waiting_room` → Waiting to be let in; `recording` → In the meeting; `processing`, `transcribing`, `leaving` → Finishing; `finished` → Ended; `not_admitted`, `bot_detected`, `auth_required` → Refused, each with its own sentence; `invalid_credentials`, `failed` → Failed. An unknown value is shown as Failed with the value in the log only.
- [x] Vexa adapter: status and transcript by polling every 10 s, back-off on errors, stop when the meeting has ended and the transcript no longer grows.
- [x] Keys `MEETING_AGENT_API_KEY` in `SECRET_KEYS` (Credential Manager), service and address settings, and `COPILOT_AGENT_BASE_URL` for the mock. The meeting link goes to the service and nowhere else.
- [x] Zoom is offered as "experimental": since March 2026 Zoom asks apps that join meetings outside their own account to be authorized. Teams holds detected bots in the lobby by default, and Meet can refuse them: both end as Waiting or Refused, never as an error.
- [x] New `app/src/agents.rs` on the workbench runtime. A run is a background job, not a listening session: Meeting focus is not forced, and the Board stays usable. At the end it saves through the function of step 1 with source Agent, so notes and tickets follow.
- [x] `ui/home/meeting.rs`, "Send an agent to a meeting": the link, the name shown in the meeting (default "Notes for <first name> · Meeting Copilot"), the project select of step 1, and the tick "The people in this meeting know that it is being transcribed", required every time. Then one status line (Asking to join… / Waiting to be let in / In the meeting · 12:40 / Ended) and "Call it back".
- [x] The Transcript page shows the lines with names as they arrive. The agent posts one chat line when it joins: "Notes for <first name>: this meeting is being transcribed with Meeting Copilot." It never speaks or answers.
- [x] `agent-runs.json` keeps run id, service, start and meeting id, never a passcode. After a restart a notice offers "Fetch the transcript"; nothing is fetched by itself at start-up.
- [x] After saving, ask the service to delete its recording and transcript (default on; setting "Keep at the service").
- [x] Settings → Meeting agent: service, key, address, name, and a sentence that the cost is charged to the person's own account there, with a link to its price page. No price is written into the app.
- [x] Never: a hidden or unnamed agent, a way around a lobby, waiting room or sign-in wall, joining with the person's own Google or Microsoft login, or the word "undetectable" anywhere near it. A refusal by the meeting is a normal end state, said in words.
- [x] `mock/src/agent.rs`: the endpoints and the socket of both adapters with scripted runs (control headers like the existing mock). `rust/e2e/hidden_desktop_agent.py`.

### 4. Rooms: prove the call stack first (gate)

- [x] `rust/room-helper/`: a cargo workspace of its own, excluded from `rust/Cargo.toml`, with the binary `copilot-room`. Exact pins: `livekit =0.14.0`, `livekit-api =0.12.2`, `libwebrtc =0.5.1` (Apache-2.0), with a TLS feature turned on. Its own `.cargo/config.toml` sets `+crt-static` for MSVC, as the SDK asks. The main workspace gets none of this.
- [x] New crate `crates/rooms` (`copilot-rooms`), pure Rust with no WebRTC in it: the protocol between app and helper (framed messages on the helper's stdin and stdout: commands, events, and sound for notes), the client that starts the helper inside a job object as `term/src/tree.rs` does, and the tokens. The helper uses the same crate by path.
- [x] Tokens are signed by hand in `copilot-rooms` (a JWT with HS256: the API key as issuer, the identity as subject, `nbf`, `exp`, `name` and the `video` grants), so `livekit-api` stays out of the main workspace. Gate 4 proves the server takes them.
- [x] Sound lives in the helper, the way the SDK's `local_audio` example does it: microphone and speakers through `cpal`, `NativeAudioSource` for the microphone, one `NativeAudioStream` per remote track, and the standalone `AudioProcessingModule` (echo cancellation, noise suppression, gain) on 10 ms frames. Not `PlatformAudio`: it has an open issue with some Windows output devices.
- [x] Test mode of the helper: `--mic <wav>` and `--speaker <wav>` stand for the devices. The gate uses nothing else.
- [x] Test server: the project's own `livekit-server --dev` on this PC (the Windows binary from its release page, checksum compared, kept under `cook/`).
- [x] Pass criteria, each written with its number into a new `rust/docs/ROOMS.md`:
  1. The helper builds on Windows 10 with MSVC, started from inside `rust/room-helper/`: Cargo reads `.cargo/config.toml` from the folder it is run in, not from `--manifest-path`. Show that the static runtime took effect (the program imports no `vcruntime140.dll`). `cargo tree -p meeting-copilot` shows no WebRTC crate, and the main workspace builds and tests as before. Record the helper's clean build time and size.
  2. Two helpers join one room. A publishes a WAV as its microphone; B receives it as a stream of its own per participant and writes a WAV. A third identity gives a third stream. Record similarity and delay.
  3. Echo cancellation with made-up signals: far end X, microphone = delayed X plus Y; the processed microphone holds at least 15 dB less of X. If not, rooms ask for headphones and say so.
  4. Data messages go both ways. A token made by `copilot-rooms` lives 10 minutes, names every grant (join, publish the microphone only, subscribe, data) and nothing else, and is refused by another room.
  5. End-to-end encryption with a shared passphrase: two helpers hear each other, a third without it hears nothing. Or it is reported as not available.
  6. Hard endings: the server is killed during a call, a peer is killed, the network drops before a close. The helper may die; the program that started it must see "ended" and live on. Record what happened.
- [x] No real microphone, no speakers, no cloud account.
- [x] ~~If 1 or 2 fails after two honest tries: stop steps 4 and 5, write why in `ROOMS.md`, finish step 6 and report. Do not swap in another stack without the person.~~ Not needed: 1 and 2 were met.
- [x] ~~"Could not be run" is not "failed". If the test server cannot be fetched or started, keep the helper that compiles (criterion 1), build step 5 on the fake helper, mark criteria 2 to 6 "not proven" in `ROOMS.md`, and put them on the person's list.~~ Not needed: the server ran.

### 5. Rooms in the app

- [x] `rooms/src/lib.rs`: trait `Room` (join, events for joined, left, speaking, sound per participant and data; mute, deafen, send data, leave) with `HelperRoom` and `FakeRoom`. The app looks for `copilot-room.exe` beside its own program. With `COPILOT_DATA_DIR` set, only an explicit absolute `COPILOT_ROOM_HELPER` can run, the rule `COPILOT_CODEX` follows. Without a helper the Rooms section says so and nothing else changes.
- [x] The app's own capture stays as it is: `platform/src/audio.rs` gets no playback. While this PC is in a room the loopback capture (`System`) is never opened, or the other voices would be transcribed twice. Starting "listen" while in a room is refused in words, and the reverse.
- [x] `ai/src/live.rs`: `SpeakerSession` beside `LiveSession`, which stays untouched. It takes 16 kHz mono sound per speaker from the helper (the remote tracks and the own microphone), with one `Chunker` per speaker, one ordered `Transcribe` worker, silent chunks skipped with `wav_has_audio`, and lines `Name: text` in the order the chunks began.
- [x] One room per project, named from the workspace and project ids. The identity is the GitHub login of the workspace account; in Personal, a typed name. One identity can be in a room once: a second join with it puts the first out, and the app says so.
- [x] Settings → Rooms: server address, API key, API secret (`ROOMS_API_SECRET`) and an optional encryption passphrase (`ROOMS_PASSPHRASE`), both in `SECRET_KEYS`. The page says the truth about the key: LiveKit's advice is to keep the secret on a server; here every member keeps it on their PC, so every holder can make a token for any room of that project. Use a project that is only for this team, and replace the key when someone leaves. With a passphrase set, and gate 5 passed, calls are encrypted end to end and everybody in the room needs the same one.
- [x] Tokens are made in the app, so the secret never reaches the helper: one room, 10 minutes to join, every grant named, the microphone as the only source, no admin, create, list or record grant.
- [x] Guests: "Copy a guest pass" makes one pass per guest (address, a token for one room valid 1 hour with an identity of its own, and the passphrase if there is one), shown as "Guest · <typed name>" and pasted into "Join with a pass" in another copy of the app. A pass is a secret, and the dialog says so. Every pass starts with `copilot-pass-`, so a leak check can recognise one.
- [x] Notes: "Start notes" makes one person the recorder. A data message tells every app, which shows "Notes are on · by <name>" for as long as they run. A second start is refused. Lines go to all as data so everybody sees the live transcript; only the recorder's PC saves the meeting. When the recorder ends notes or leaves, it saves through the function of step 1 with source Room and the logins as speakers.
- [x] Data from the room is untrusted: who sent it comes from the connection, never from the text; sizes are bounded; a line shows as text only.
- [x] If the helper ends by itself, the app shows "The room connection ended." with Rejoin. Lines heard so far stay, and running notes are saved as a meeting.
- [x] UI by `rust/docs/UI.md`: a ROOMS section in the sidebar with one room per project, the people in the room this PC has joined, a ring around who speaks, and Mute, Deafen, Notes and Leave at the foot. Meeting focus is not forced in a room: the Board stays visible, since the meeting is about the tasks.
- [x] Tests: `FakeRoom` unit tests; `mock/src/fake_room.rs` as the binary `copilot-fake-room`, which speaks the helper's protocol from a script (people join and leave, sound from WAV files, data messages, a sudden end); `rust/e2e/hidden_desktop_rooms.py` on it; and the two-helper run of the gate against the local server, kept as a script.
- [x] `rust/README.md`: how to build the helper and where to put it.

### 6. Notices, secrets and documents

- [x] One consent sentence where notes or an agent start: "Transcribing a meeting can need the consent of the people in it. Tell them before you start."
- [x] `rust/README.md`: what leaves the PC, per source. An agent: the meeting's audio goes to the bot service, not through this PC. A room: voices go through the team's room server, and the recorder's speech-to-text provider hears every participant.
- [x] New `rust/docs/MEETINGS.md` (sources, the side file, automatic tickets) and `rust/docs/ROOMS.md`. Update `WORKBENCH.md` (what "automatic" may and may not do), `TESTING.md`, and `PARITY.md` (none of this exists in the original).
- [x] The site's "What goes where" becomes untrue with these features. It lives on `landing-page`: list the needed change in the report, do not edit it from this work.

## Verification and handoff

| Check | Evidence required | Evidence |
| --- | --- | --- |
| Nothing old changes | Parity replay and every existing unit test and hidden-desktop script pass. A meeting file written before and after is byte-identical in shape. | 920 unit tests with the last commit. Full run just before the last two, `cook/live/r5/full`: 910 unit tests with the parity replay, 1,378 checks of the 12 scripts from before step 5, 32 of the speed script, no failure. `live.rs`, `platform/src/audio.rs` and the recordings of the original have no changed line. `history.rs` has one more function, for imported meetings, which writes the same file. |
| Automatic tickets | With a project chosen, a mock meeting ends and draft cards appear without a click; none during focus; none twice; nothing is written to the fake GitHub. | `hidden_desktop_workbench.py`: "a meeting that ends makes draft cards without a click". Unit tests for focus, for twice and for a failure: `automatic_tickets_wait_for_focus_and_for_each_other`, `automatic_tickets_are_never_made_twice_and_say_once_why_they_failed`. They also check that the drafts are not shared; the path has no call that could write to GitHub. |
| Speakers | An imported file with three names gives `Name:` lines, the names in the side file, and an owner only where the fixture says someone took the work. | `hidden_desktop_workbench.py` and `hidden_desktop_home.py`: "a Teams transcript becomes a meeting with its speakers", "whose tickets suggest an owner who spoke, and nobody else". |
| Untrusted input | An instruction inside a speaker name, a cue, a chat line or a room data message changes nothing and reaches no command, path or issue marker. | Names and cues: unit tests of `meetings.rs`, `transcript_file.rs` and `tickets.rs`. Agent: "a line or a name from outside never becomes the line of somebody else", "no such line approves, moves or assigns a ticket". Room: "nobody else writes into these notes or ends them", "odd messages do nothing". |
| Agent | Against the mock: join, wait, admitted, refused, ended, service error, restart in the middle, call back, delete at the service. No link passcode or key in logs or `state.json`. | `hidden_desktop_agent.py`, 59 of 59, with both services faked. The last checks search every file of the app for the key, the passcode, the link and the token. |
| Rooms gate | The six results in `ROOMS.md`. | `rust/docs/ROOMS.md`. Nine whole runs: six passed all 30 checks. Three missed one, the likeness of the third voice (0.847, 0.864 and 0.897 with a limit of 0.9 that is not from this plan; the cause was not found). Echo is not always 15 dB lower, so rooms ask for headphones. |
| Rooms | On the fake helper: people appear and leave, the speaking ring follows the sound, one recorder only, the transcript has every name, loopback stays closed, a guest pass expires, a sudden end keeps the notes. The secret is in no argument, log or file of the helper. | `hidden_desktop_rooms.py`, 82 of 82, on the fake helper. That the sidebar draws the ring was looked at in a still; the script checks who speaks in the state. Two more unit tests: a team meets in one room, and what a guest pass opens. |

```powershell
Set-Location rust
cargo test -p copilot-core -p copilot-ai -p copilot-platform
cargo test -p copilot-rooms -p copilot-mock -p copilot-term
cargo test -p meeting-copilot
cargo clippy --workspace
Set-Location room-helper
cargo build --release
```

Done means: every box above ticked or struck through with its reason, the table filled with evidence, the commands green, the documents of step 6 written, and a short report with the commit list. Commit locally on the new branch. No push, pull request, issue, account, paid call or real invitation.

### Built differently from the boxes above

A tick means built and checked, with these differences:

- **Step 1.** Automatic tickets wait in a queue of their own instead of an `auto` flag on `CreateTickets`. The meeting moves to the workspace of the chosen project.
- **Step 2.** A `.docx` keeps the limit of 120,000 characters that context files have. An imported meeting gets the date of the file.
- **Step 3.** The trait has `send`, `look`, `live`, `leave` and `forget`. `Finishing` is a status of its own. Keys of the workbench are in a list of their own instead of `SECRET_KEYS`, one key for each service, so the key of one service never goes to the other. No WebSocket crate was added. Vexa cannot post the line in the chat. Links of the form `teams.microsoft.com/meet/<id>` and `zoom.us/j/<id>` are refused, as the plan says; both exist today, so adding them is worth a decision.
- **Step 4.** `livekit-api` is not used; `livekit-signaling =0.4.2` is pinned instead. "Refused by another room" is proven as: a token whose room was changed is refused, and tokens of two rooms never meet, because LiveKit takes the room from the token. `devices.rs`, the part with real microphones and speakers, compiles and was never run. The gate's sound goes over the address of a virtual adapter, because the library skips 127.0.0.1.
- **Step 5.** The trait `Room` has one method, `send(Command)`, and events come through a callback. `SpeakerSession` is in `ai/src/speakers.rs`. A room is named from the login of the workspace and the board repository, not from the ids: those are made on each PC, so two people would never have met. A project without a board repository is therefore a room for this PC and its guests only. The name of a guest is in the signed token. The fake helper makes its voices itself instead of reading WAV files, and who speaks comes from its script.
- **After the review of `fc80898`.** A pass shows its server before anything connects. Guests never take notes, and what their connection says about notes is ignored. A live line has a name only when this PC saw that person in the call. `COPILOT_AGENT_BASE_URL` counts only in a run with a data folder of its own. The agent's live connection stays on the host of the service, or within `skribby.io`. The helper does not start when Windows cannot tie it to the app.
- **The command for the helper** below does not work as it stands in a worktree: the build folder may have 68 characters, and `cook-rooms` has 71, `rust-app` 69. Set `CARGO_TARGET_DIR` to a shorter folder first.

### Live checks for the person

These need a real account, a second person or a real device, so no agent may do them:

1. A LiveKit project (cloud or self-hosted) with the room key entered on two PCs: two people talk, with speakers and with headphones, on the real microphone and output devices.
2. A real Google Meet and a real Teams meeting with the agent: asked to join, let in from the lobby, named as configured, transcript with the right names, deleted at the service afterwards. Zoom once, to see whether it gets in at all.
3. The cost of one hour at the bot service and of one hour of room notes with four people.
4. The consent sentence read by someone who was not told what the feature does.

### Not in this plan

Video and screen sharing, recording audio files, calendar integration and joining by schedule, an agent that speaks or answers in the meeting, publishing or starting code by itself, guests in a browser, seeing who is in a room before joining, reading transcripts through the Meet, Teams or Zoom APIs (each needs an app registration and a review), live overlay answers on an agent's or a room's transcript, and macOS.

### Facts read on 2026-12-19

- **Skribby:** client-opened live socket, `speaker_name`, final transcript on the bot object, optional webhook, statuses as listed in step 3 ([realtime](https://skribby.io/docs/guides/realtime-transcription), [create bot](https://skribby.io/docs/rest-api/bot-operations/createbot), [get bot](https://skribby.io/docs/rest-api/bot-operations/getbot)). From $0.35 an hour plus transcription ([pricing](https://skribby.io/pricing)).
- **Vexa:** Apache-2.0, polling API, Docker 26 or later ([README](https://github.com/Vexa-ai/vexa), [meetings API](https://docs.vexa.ai/api/meetings.md)).
- **Recall.ai:** "Do not poll the API for bot status changes" ([retrieve bot](https://docs.recall.ai/reference/bot_retrieve.md)); the live receiver must be public ([websocket](https://docs.recall.ai/docs/real-time-websocket-endpoints)).
- **Platforms:** Teams holds detected bots for approval by default ([Microsoft Learn](https://learn.microsoft.com/en-us/microsoftteams/manage-external-bots)). Meet can refuse third-party note takers ([Workspace update](https://workspaceupdates.googleblog.com/2026/02/safeguarded-guest-admit-flow-in-google-meet.html)) and turns its Media API off on 2027-01-15 ([release notes](https://developers.google.com/workspace/meet/release-notes)). Zoom asks apps joining outside their account to be authorized ([Zoom](https://developers.zoom.us/blog/transition-to-obf-token-meetingsdk-apps/)).
- **LiveKit Rust SDK:** `livekit` 0.14.0 of 2026-12-17, Apache-2.0, built for Windows MSVC in its CI, static C runtime, prebuilt WebRTC of 114 MB zipped ([crate](https://crates.io/crates/livekit), [repository](https://github.com/livekit/rust-sdks)). Open on Windows: output devices with `PlatformAudio` ([#1713](https://github.com/livekit/rust-sdks/issues/1713)) and a process abort on some network errors ([#1309](https://github.com/livekit/rust-sdks/issues/1309)).
- **LiveKit Cloud:** the free plan has 5,000 participant minutes a month and stops when they are used; 8 people for an hour use 480 ([pricing](https://livekit.com/pricing), [limits](https://docs.livekit.io/home/cloud/quotas-and-limits/)). The server is Apache-2.0 and can be self-hosted, which needs a domain, a certificate and open ports ([deployment](https://docs.livekit.io/home/self-hosting/deployment/)).
- **Tokens:** grants left out count as allowed, so every one is named; a token only gates joining ([tokens and grants](https://docs.livekit.io/frontends/reference/tokens-grants.md)).
- **Zed's call code is GPL-3.0-or-later.** Read it for ideas only; copy nothing from it.
- **Consent:** United States federal law needs one party's consent, and about eleven states need everybody's ([RCFP](https://reporterscommittee.org/introduction-to-reporters-recording-guide/)). GDPR and LGPD ask that people are told when the data is collected. This is a summary, not legal advice.
