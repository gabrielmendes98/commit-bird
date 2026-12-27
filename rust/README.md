# Commit Bird (Rust + GPUI)

A native Rust/GPUI desktop application for Windows and macOS. Press a hotkey to transcribe the meeting's audio, ask AI about the conversation or your screen, and read the answer in a floating overlay. Windows and macOS share the Rust application and use their own native platform services. macOS uses the Swift audio and SpeechAnalyzer helpers in `../native/`; the optional Cursor provider uses the official Node SDK in a separate process.

Listen on this computer during a call or import an existing transcript. The standard build excludes unattended agents and voice rooms. Attributed transcript files can identify speakers. See [Meetings with names](#meetings-with-names).

Open **Settings → Updates** for the installed version, release notes and manual update checks. See the [release and recovery guide](../docs/desktop-updates.md) and [tested desktop configurations](../docs/specs/desktop-evidence.md).

It also carries a meeting on to the work: tickets from a saved meeting, a Board, code sessions in your own Claude Code or Codex, and pull requests with a review. See [From a meeting to a pull request](#from-a-meeting-to-a-pull-request).

## Build and run

Requirements on Windows: Windows 10/11 and Rust 1.99+ with the MSVC toolchain.

```powershell
cd rust
cargo run --locked -p commit-bird --release
```

On macOS, install Rust 1.99+ and Xcode with the macOS 26 SDK. The app targets macOS 13+ (microphone capture requires macOS 15+; local SpeechAnalyzer transcription requires macOS 26+). From the repository root:

```sh
npm ci
npm run build:rust:mac:helpers
cd rust
MACOSX_DEPLOYMENT_TARGET=13.0 cargo run --locked -p commit-bird
```

For a signed application bundle, use the official standalone Node.js 22 distribution for your Mac's architecture. Packaging copies the Node executable and its license into the app for the Cursor helper. A Node executable that depends on a separate Homebrew `libnode.dylib` cannot run on its own in the bundle. From the repository root, run the following commands.

```sh
npm ci
npm run package:rust:mac
```

The bundle is `rust/target/release/mac/CommitBird.app`. The package includes the Swift helpers and a separate Cursor SDK runtime; other providers never launch Node. Choose your existing Apple Development or Developer ID signing identity using `COMMIT_BIRD_SIGNING_IDENTITY` if several are installed. For an explicitly temporary ad-hoc signed local preview, use `npm run package:rust:mac:local`. Distribution beyond the test Mac requires appropriate signing and notarization. Use a disposable `COMMIT_BIRD_DATA_DIR` for isolated testing.

To include the optional voice-room helper in the signed Mac bundle, pass `--with-rooms` to either packaging command (`npm run package:rust:mac:local -- --with-rooms`). It builds the separate LiveKit workspace before signing the final bundle.

On first launch, [try a sample meeting and set up your audio](../docs/commit-bird-onboarding.md). You can skip setup and resume from the workspace checklist.

Configuration comes from a `.env` file in the working directory or next to the executable (same keys as the original, see `../.env.example`), overridden by what you save in Settings. API keys saved in Settings are stored in Windows Credential Manager or macOS Keychain under the `Commit Bird` service name.

| Key | Meaning |
| --- | --- |
| `AGENT_PROVIDER` | `openai`, `cursor` (Cursor SDK helper), `codex` or `claude` (installed CLI with its own sign-in), or `included` (the AI answers of a Commit Bird plan) |
| `AGENT_MODEL` | e.g. `gpt-4.1-mini`, `gpt-6.2-sol`, or its paid tiers `gpt-6.2-sol-fast` and `gpt-6.2-sol-ultrafast` |
| `AGENT_API_KEY` | Key for OpenAI or Cursor only |
| `STT_PROVIDER` | `openai`, `groq`, or `macos` for local SpeechAnalyzer on a supported Mac |
| `STT_PROVIDER_API_KEY` | key for the cloud transcription service; unnecessary with macOS on-device speech |
| `AUTO_ANSWER` | `on` answers interview questions about 1.2 s after the speaker stops (System audio, in an interview template or a custom mode) |
| `COMMIT_BIRD_OPENAI_BASE_URL`, `COMMIT_BIRD_GROQ_BASE_URL` | point the app at another endpoint, such as the mock below |

The Cursor SDK helper runs only for requests to Cursor. It uses a temporary workspace and session store, requests SDK sandboxing, and streams replies back through a private pipe. The SDK itself is an agent runtime; its sandbox and tool behaviour are controlled by Cursor. A development checkout uses the locked SDK in the root `node_modules` and Node on `PATH`. For packaged builds, the runtime and SDK are included in `cursor-helper`.

### Working directly in a project

Go to **Projects**, expand the project and select **Open in Code**. Choose a folder if there are several. **Start Codex**, **Start Claude Code** and **New terminal** work in that folder. Changes affect its current files and branch. No ticket, meeting or Git setup is required. A GitHub-only project needs a local folder first.

Use **New ticket** for optional tracking, or **View board** to see the project's tickets. Empty session names use a short title from the first suitable coding request. Type your own name to keep it. Select **New session → Isolated workspace** to work in a separate Git worktree. See [Code sessions](docs/CODE_PANEL.md).

### Meeting assistant and audio

**Choose your assistant** offers Claude Code when detected, alongside Codex CLI and OpenAI API. You can also switch under **Settings → AI agent**. For either CLI, sign in with that tool and leave the model set to its default (`cli-default`) or select a model your account supports.

- Each request sends the supplied context and attachments to the selected provider. The CLI runs with coding tools disabled and returns the complete answer. A failed request stays with the selected provider.
- Configure speech separately in **Settings → Transcription**. To repeat an audio test, open **Settings → Meeting and overlay → Audio checks** and choose **Quick check** or **Device check**.

### The program for voice rooms

Optional builds require `--features voice-rooms` on the desktop app and a second program, `commit-bird-room.exe` on Windows or `commit-bird-room` on macOS. Without it the app works as before and has no rooms. It is built on its own, because the call library is large: the first build downloads 114 MB, takes about 5 minutes and needs 2 GB. The macOS voice-room build and physical room audio need separate validation.

```powershell
Set-Location rust
cargo build --locked --release -p commit-bird --features voice-rooms
Set-Location room-helper
cargo build --locked --release
Copy-Item target\release\commit-bird-room.exe ..\target\release\
```

- Start the build from inside `rust\room-helper`. Cargo reads a setting there that the library needs.
- The path of the build folder can have at most 68 characters, or the build stops with `cannot open include file`. With a longer one, set a short folder first: `$env:CARGO_TARGET_DIR = "C:\room"`, and copy the program from there.
- Put the program beside `commit-bird.exe`.

### Pair programming

Switch it on under **Settings → Code and reviews → Pair programming**. It is off at first. The Code page then shows a bar over the terminals: one tool reviews what the other one committed, and **Send to Claude Code** (or Codex) starts the author again with the findings. After the fix, ask for the next review. Three rounds, then you decide. You press every step, both tools use your plans, and nothing goes to GitHub by itself.

### Appearance

Open **Settings → Appearance → Theme**, choose **Light** (White), **Dark** (Original) or **Auto** (follow the system), then select **Save settings**. Dark is the default. The workspace, overlay, terminal and Commit Bird icons update together. See the [Commit Bird brand guide](../brand/commit-bird/index.html) for the logo and downloadable artwork.

### Meeting layouts

Once a meeting starts or a question appears, use the layout menu in the Meeting header. **Conversation** shows the full thread by default. **Live split** places the transcript beside it or uses tabs in a narrow window. **Speaker focus** enlarges the latest answer and keeps earlier turns within reach. The app remembers your choice. Switching layouts keeps your draft and any answer in progress. See [screenshots of the three layouts](../docs/active-meeting-layouts.md).

### Meeting recap

Ending a local session with a transcript opens [**Briefing**](../docs/commit-bird-recap.md) from Meeting or Transcript when it is safe to leave the page. You can also open any meeting in **Saved meetings**. The transcript is available while notes are being written. A failed summary can be retried. Editing your own notes is always an option.

Recordings start with a title based on the local start time. The same AI request that writes the final recap can replace that timestamp with a topic of up to eight words in your **AI output language**. If the provider fails or omits a usable title, the timestamp stays. Retrying the recap can fill it in later. Imported transcripts keep their filenames.

To rename a meeting, open it in **Saved meetings**, edit the title and choose **Save changes**. A late response or a rewrite preserves your title. Date and time remain visible separately. Opening the app does not send older meetings for renaming.

- **Briefing** shows the summary, decisions, open questions and next steps. A matching timecode in a decision and transcript opens the source line. Mark an item complete, then use **Save changes** or **Reset**. **Edit notes** opens the original Markdown.
- **Action board** lets you add a task, edit its owner and deadline, and choose items for the Board. **Draft tickets** opens a review of the selected tasks. **Add to Board** creates local drafts with no additional AI request. Publishing still requires a separate step.
- **Follow-up** prepares an editable subject and message locally from the notes and selected tasks. Shorten the draft or restore the full version before editing. After editing, rebuilding requires confirmation. Drafts stay in the current window only. **Copy email** copies the subject and body for pasting into your mail client. The app never sends the email.

Task edits use the meeting’s existing Markdown file. The selection for drafts is temporary. Transcript-only meetings and older free-form notes keep the full reader and editor.

### Floating overlay

Open **… → Overlay layout** in the floating window or **Settings → Meeting and overlay → Floating overlay**. **Glance** is the default. Choose **Cue strip** for large, paged text or **Sidecar** for a transcript above the answer. This preference saves immediately, independently of the main Meeting layout. See the [Commit Bird overlay screenshots](../docs/commit-bird-overlay.md).

### Shorten and save answers

Use **Shorten** under the latest completed answer in any meeting layout. The selected assistant receives just the answer to rewrite. **Stop shortening** cancels the request. **Restore** brings the full version back immediately. You can switch between both versions without another request until a new answer arrives. The floating overlay and the Meeting page display the same version. Follow-up questions keep the original.

**Save** and **Copy response** use the version on screen. You can save both versions independently, even without recording a meeting. Click **Saved** to remove that version, or open **Saved meetings → Saved answers** to read, copy or remove bookmarks. The app stores the answer text, time and identifier locally in `saved-answers.json` in its data directory. Bookmarks are independent of recorded meetings and remain until removed.

### Listening

On **Meeting**, choose **System audio**, **Microphone**, or **System audio + mic** below **Start listening**. This choice applies to one meeting and stays in effect when you pause and resume from the sidebar. End the meeting to return to the saved default in **Settings → Transcription**.

**Start Interview** starts a new session using **Interview**, **System audio** only and **Auto-answer**. Let everyone know before recording. The microphone stays off. Once audio is ready, Stealth hides the workspace and leaves the listening overlay visible. Screen-share protection varies by platform. The button shows your configured Stealth shortcut (normally **Alt+Shift+S**) for restoring the app. If that shortcut is unavailable, the interview won't start.

Pausing keeps the interview settings. Ending the session restores your previous mode and audio choices without changing saved preferences. Stealth stays on until you restore the app, so ending a recording during a screen share does not reveal the workspace. You can also restore the app while the interview is still running.

**Start listening** captures the selected devices on this PC. It sends no participant into the call. Use **Quick check** for a 12-second local test or **Device check** to pick devices. During a meeting, open **Audio** to see each signal, reconnect a device or continue on the other input. See [Audio readiness and recovery](../docs/commit-bird-audio.md) for the screens and warning behavior.

To leave the meeting running in the background, choose **Move to system tray** or select **Move to the system tray when listening starts** in Device check. Click the Commit Bird tray icon to start, pause, resume or end a meeting. Right-click for the app menu. **X** quits an idle app. During a meeting you can cancel, move it to the tray or end it and quit.

With both inputs enabled, the left half of Commit Bird and the compact waveform follows the microphone. The right half follows system audio. The waves settle in silence and stay still when reduced motion is enabled. Open **Suggested questions** in the Meeting header to fill the composer with a sample question.

## Run against the local mock (no API keys)

```powershell
docker compose -f rust/docker/compose.yml up -d --build
$env:COMMIT_BIRD_OPENAI_BASE_URL = "http://127.0.0.1:8787/v1"
$env:COMMIT_BIRD_GROQ_BASE_URL = "http://127.0.0.1:8787/openai/v1"
$env:AGENT_API_KEY = "mock"; $env:STT_PROVIDER = "openai"; $env:STT_PROVIDER_API_KEY = "mock"
cargo run --locked -p commit-bird
```

Without Docker: `cargo run --locked -p commit-bird-mock` (listens on 127.0.0.1:8787). See `docker/README.md` for the mock's control headers.

## Meetings with names

| | What you need | Where |
| --- | --- | --- |
| **Voice room** in optional builds, one for each project | A LiveKit project or server of your team, and `commit-bird-room.exe` | Settings → Rooms, then the room in the sidebar |
| **Import** | A `.vtt`, `.srt`, `.txt` or `.docx` file | Saved meetings |

A guest without your key joins a room with a pass that works for one hour. Use headphones in a room.

Choose a project for the tickets, and the end of a meeting makes draft tickets on your Board by itself. They are drafts on this PC: nothing is approved, published or started. [docs/MEETINGS.md](docs/MEETINGS.md) and [docs/ROOMS.md](docs/ROOMS.md) say more.

Transcribing a meeting can need the consent of the people in it. Tell them before you start.

### What leaves this PC

| When | What goes where |
| --- | --- |
| You listen | The sound goes to your transcription provider. Questions, the transcript and screenshots you ask about go to your AI provider. |
| You are in a room | Your voice goes to the room server of your team and from there to the others. With a passphrase the server cannot hear it. |
| You take the notes of a room | The voices of **everybody** in it go from this PC to your transcription provider. The others see that notes are on, and by whom. |
| A meeting ends | Its transcript goes to your AI provider for the notes, and for tickets when you want them. |

There is no server of this project, and nothing is sent to one.

## From a meeting to a pull request

The meeting assistant works without any of this, and nothing here runs or shows itself during a meeting.

1. A saved meeting offers **Create tickets**. The AI drafts them, and you choose which ones to keep.
2. The **Board** has To do, In progress, Review and Done. A ticket names the repositories it changes and the ones it only reads. It stays on this PC until you publish it as a GitHub issue.
3. **Approve** a ticket, then choose to plan or to start working. The app makes a folder with one git worktree for each repository to change, opens your CLI there in a terminal, and moves the ticket to In progress. Your own checkouts are not touched.
4. **Pull requests** shows the changes and the checks, creates drafts, and can let your CLI review them. A review is posted only when you press the button.

A workspace is Personal, a GitHub organization, or an owner whose repositories you can use. Members and invitations are in its Settings.

GitHub user pictures and organization logos load from `avatars.githubusercontent.com` using the displayed GitHub login. The request uses no GitHub token. Pictures are cached in `github-avatars` under the app data folder. The app checks for updates after 24 hours and keeps the last good picture offline. Until a picture is available, the app shows initials. Local projects and invitation email addresses stay out of picture requests.

What it needs, each only for its own part: Git; the GitHub CLI `gh` with your login (the app uses it, and never changes which account is active there); Claude Code or Codex, signed in with your own subscription. The Codex that comes with its desktop app is found too.

**Meeting focus** (Alt+Shift+M, and by itself while the app listens) hides Board, Code and Pull requests and holds their messages until the meeting is over.

How it works: [docs/WORKBENCH.md](docs/WORKBENCH.md), [docs/CODE_PANEL.md](docs/CODE_PANEL.md), [docs/PULL_REQUESTS.md](docs/PULL_REQUESTS.md). How it looks: [docs/UI.md](docs/UI.md).

## Default shortcuts (Windows)

| Action | Shortcut |
| --- | --- |
| Start or end session | Ctrl+Shift+\ |
| Show or hide overlay | Ctrl+\ |
| Ask about screen or audio | Ctrl+Enter |
| Improve the previous solution (also in stealth) | Alt+Shift+I |
| New chat | Ctrl+R |
| Settings | Ctrl+, |
| Region / full screenshot | Alt+Shift+Space / Alt+Ctrl+Space |
| Stealth / restore | Alt+Shift+S |
| Move overlay | Ctrl+Arrows |
| Scroll reply | Ctrl+Shift+Up/Down |
| Opacity / reset | Alt+Shift+- / Alt+Shift+= / Alt+Shift+0 |
| Meeting focus | Alt+Shift+M |
| Fullscreen in the main window | F11 |
| Focus view, which hides navigation | Shift+F11 |
| Find a page, project, workspace or layout command | Ctrl+K |

Ctrl+Enter, Ctrl+R, Ctrl+comma, Ctrl+Arrows and Ctrl+Shift+Up/Down are registered system-wide only while the overlay is visible or a Commit Bird window is in front, so they don't break other apps. They are also free while the cursor is in a terminal of the Code page. If another app already holds a shortcut, the app says so and Settings will not save until you choose a different one. On macOS, `CommandOrControl` defaults use `Cmd` instead of `Ctrl` (for example `Cmd+Shift+\`, `Cmd+\`, `Cmd+Enter`, `Cmd+R`, `Cmd+,`, `Cmd+Arrows`, `Cmd+K`), and `Alt` corresponds to `Option`.

## Workspace layout

```
crates/core      commit-bird-core       settings, config, history, modes, context library (PDF/DOCX/PPTX/text)
crates/ai        commit-bird-ai         prompts, OpenAI streaming, Cursor SDK bridge, cloud and macOS SpeechAnalyzer transcription, audio mixer/chunker, live session, notes
crates/platform  commit-bird-platform   Windows (WASAPI, Win32, Credential Manager, GDI, tray) and macOS (ScreenCaptureKit, AppKit, Keychain, screencapture, menu bar) platform services: audio, screen, hotkeys, secrets, window control, tray, autostart, single instance
crates/term      commit-bird-term       the terminal of the Code page: pseudo console, screen, keys, and the review run of a CLI
crates/rooms     commit-bird-rooms      voice rooms without the call itself: messages to the helper, tokens, guest passes
crates/mock      commit-bird-mock       OpenAI/Groq mock server (also in Docker) with both agent services, a fake GitHub (`commit-bird-fake-gh`), a fake coding CLI (`commit-bird-fake-cli`) and a fake helper for rooms (`commit-bird-fake-room`)
crates/app       commit-bird    the GPUI app: workspace window, overlay, region selector, controller
room-helper/     commit-bird-room       the call of a voice room: a program and a cargo workspace of its own
parity/          recorded TypeScript behaviour used by the core and AI replay tests
docs/            desktop architecture, meetings, rooms, workbench, code sessions, pull requests and UI
e2e/             Windows hidden-desktop checks (`hidden_desktop*.py`) and the opt-in macOS desktop smoke test (`macos_desktop.py`)
```

See the [architecture guide](docs/ARCHITECTURE.md) for crate boundaries and the [fixture guide](parity/README.md) for replay commands.

The landing page that presents this app is in [`../site`](../site/README.md). Its build reads the shortcut defaults, mode names and button labels from these crates and fails when the page says something else.

## Tests

```powershell
cargo test --workspace
```

The checks in `e2e/` run the built app on a hidden Windows desktop with posted messages, so nothing appears on screen and your mouse, keyboard and clipboard stay yours. They start their own mock, fake GitHub and fake CLI, use their own data folder, and need Python and a build:

```powershell
python e2e/hidden_desktop.py target/debug/commit-bird.exe target/debug/commit-bird-mock.exe $env:TEMP/commit-bird-e2e
```

| Script | What it drives |
| --- | --- |
| `hidden_desktop.py` | overlay layouts, drafts, bookmarks, cue navigation, Esc, dragging, Ctrl+Enter and context errors |
| `hidden_desktop_home.py` | the meeting pages: session panel, transcript, long saved meetings, files |
| `hidden_desktop_notes.py` | delayed AI summaries, saved edits, title changes and in-progress drafts |
| `hidden_desktop_plan.py`, `hidden_desktop_answers.py` | plan, purchase and dates in Settings, and the included assistant with its limit, against a fake account service |
| `hidden_desktop_interview.py` | one-click interview capture, Stealth, temporary settings, pause, resume and startup failures |
| `hidden_desktop_recap.py` | Briefing, action edits, local ticket selection, email drafts and reopening after restart |
| `hidden_desktop_workbench.py` | Meeting focus, projects, tickets, the Board |
| `hidden_desktop_isolated.py` | parallel ticket-free CLI processes, isolated and shared folders, status, diffs, conflicts, merge, restart and cleanup |
| `hidden_desktop_subsessions.py` | native divider hit testing in maximized and fullscreen windows, lost mouse release, named project sessions and independent terminals |
| `hidden_desktop_layout.py` | fullscreen, focus, command search, history filters, draft recovery, recap to Code, Git diff, splits and restore |
| `hidden_desktop_direct.py` | direct project terminals with both CLI stand-ins, manual tickets and project filters |
| `hidden_desktop_github.py`, `hidden_desktop_shared.py`, `hidden_desktop_people.py` | workspaces, the Board shared by two people, members and invitations |
| `hidden_desktop_code.py`, `hidden_desktop_terminal.py`, `hidden_desktop_stage.py` | a whole code session, the terminal with real shells, how it is drawn |
| `hidden_desktop_pulls.py` | pull requests, reviews and pair programming. Its second argument is `commit-bird-fake-gh.exe` |
| `hidden_desktop_updates.py` | Offline release fixtures, shortcut conflicts, transcription setup, saving and reopening a meeting, failed downloads, retry and withdrawal. Requires Node and the debug build. |
| `hidden_desktop_agent.py` | checks that the standard build cannot send a meeting agent. With the optional `meeting-agent` build feature, tests both providers against the local mock. |
| `hidden_desktop_rooms.py` | voice rooms on `commit-bird-fake-room`, which it takes from the folder of the mock |
| `rooms_gate.py` | the real helper against a LiveKit server on this PC, with sound files. See docs/ROOMS.md |
| `hidden_desktop_speed.py` | the meeting assistant next to two terminals that print without end. Run it alone |

Other end-to-end checks (need the mock running) live outside the repo's product code in `../cook/tools/`: `flows.py` drives every flow through a test-only automation hook (`COMMIT_BIRD_AUTOMATION`, `COMMIT_BIRD_DATA_DIR`), and `e2e.py` uses real hotkeys and loopback audio.

On macOS, `e2e/macos_desktop.py` runs an opt-in smoke test against a debug binary or packaged `.app` using an isolated profile. See [TESTING.md](TESTING.md) for the full macOS and Windows verification steps.

## Data

The app data directory is `%APPDATA%\Commit Bird` on Windows and `~/Library/Application Support/Commit Bird` on macOS. Meeting, mode and context files remain compatible with data created by the former Electron app. Legacy Electron-encrypted API keys must be entered once in Rust; if an existing `settings.json` contains encrypted keys or cannot be safely parsed, Rust reads the available preferences and writes its own `settings.rust.json`, leaving the original file untouched. Use `COMMIT_BIRD_DATA_DIR` for isolated testing.

The workbench has its own files there and changes none of these: `workspaces.json`, `projects.json`, `workbench-settings.json`, `meeting-workspaces.json`, `meeting-extras.json` (who spoke), `agent-runs.json`, `ignored-issues.json`, and the folders `tickets`, `sessions` and `reviews`. No token is in any of them. The folders with the worktrees are in `Commit Bird\sessions` in your home folder, or where Settings says.
