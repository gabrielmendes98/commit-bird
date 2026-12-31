# Commit Bird desktop

The [Rust workspace](Cargo.toml) builds the native Windows and macOS app. See [architecture](docs/ARCHITECTURE.md) for the boundary between GPUI, native capture, transcription, storage and terminals. Standard builds listen on this computer or import a transcript. Voice rooms and unattended agents are separate build features.

## Build and run

On Windows 10/11 use stable Rust with the MSVC toolchain. For packaging or the Cursor helper, use Node.js 22.3+ and run `npm ci` from the repository root. See [Windows packaging and installer tests](../docs/windows-release.md).

```powershell
cd rust
cargo run --locked -p commit-bird --release
```

On macOS, install stable Rust, Node.js 22.3+ and Xcode with the macOS 26 SDK. The app targets macOS 13+ (microphone capture requires macOS 15+; local SpeechAnalyzer transcription requires macOS 26+). From the repository root:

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

Complete the required OS permission checks, then [try a sample meeting and set up your audio](../docs/commit-bird-onboarding.md). You can defer the sample and resume configuration later.

Configuration can come from a `.env` file in the working directory or next to the executable (see the [example](../.env.example)), overridden by what you save in Settings. API keys saved in Settings are stored in Windows Credential Manager or macOS Keychain under the `Commit Bird` service name.

| Key | Meaning |
| --- | --- |
| `AGENT_PROVIDER` | `openai`, `cursor` (Cursor SDK helper), `codex` or `claude` (installed CLI with its own sign-in), or `included` (the AI answers of a Commit Bird plan) |
| `AGENT_MODEL` | e.g. `gpt-4.1-mini`, `gpt-6.2-sol`, or its paid tiers `gpt-6.2-sol-fast` and `gpt-6.2-sol-ultrafast` |
| `AGENT_API_KEY` | Key for OpenAI or Cursor only |
| `STT_PROVIDER` | `openai`, `groq`, `included` for an eligible signed-in profile, or `macos` for local SpeechAnalyzer. `auto` picks OpenAI when a speech key is set and macOS otherwise |
| `STT_PROVIDER_API_KEY` | Personal OpenAI or Groq key. The included and local providers use no personal speech key |
| `MEETING_AUDIO_LANGUAGE` / `OUTPUT_LANGUAGE` | Speech and answer languages are independent. See [supported locales](crates/core/src/settings.rs). |
| `AUTO_ANSWER` | `on` answers interview questions about 1.2 s after the speaker stops (System audio, in an interview template or a custom mode) |
| `COMMIT_BIRD_OPENAI_BASE_URL`, `COMMIT_BIRD_GROQ_BASE_URL` | point the app at another endpoint, such as the mock below |

The Cursor SDK helper runs only for requests to Cursor. It uses a temporary workspace and session store, requests SDK sandboxing, and streams replies back through a private pipe. The SDK itself is an agent runtime; its sandbox and tool behaviour are controlled by Cursor. A development checkout uses the locked SDK in the root `node_modules` and Node on `PATH`. For packaged builds, the runtime and SDK are included in `cursor-helper`.

### Meeting assistant and audio

**Choose your assistant** checks for Claude Code and Codex CLI and also offers the OpenAI API. You can also switch under **Settings → AI agent**. For either CLI, sign in with that tool and leave the model set to its default (`cli-default`) or select a model your account supports.

- Each request sends the supplied context and attachments to the selected provider. The CLI runs with coding tools disabled and returns the complete answer. A failed request stays with the selected provider.
- Configure speech separately in **Settings → Transcription**. To repeat an audio test, open **Settings → Meeting and overlay → Audio checks** and choose **Quick check** or **Device check**.

- For a local headset or mouse rehearsal, use **Settings → Diagnostics**. [Device diagnostics](../docs/commit-bird-audio.md#device-diagnostics) explains what each check verifies.
- **Settings → Meeting and overlay** shows why a suggestion is waiting. Snooze for an hour or exclude specific apps from detection. You can always start listening manually.

## Listening

Start with [audio setup and the recorder](../docs/commit-bird-audio.md). Tell participants before capturing audio. [Meeting layouts](../docs/active-meeting-layouts.md) and [overlay layouts](../docs/commit-bird-overlay.md) are separate choices.

**Start Interview** starts a new session using **Interview**, **System audio** only and **Auto-answer**. Let everyone know before recording. The microphone stays off. Once audio is ready, Stealth hides the workspace and leaves the listening overlay visible. Screen-share protection varies by platform. The button shows your configured Stealth shortcut (normally **Alt+Shift+S**) for restoring the app. If that shortcut is unavailable, the interview won't start.

Pausing keeps the interview settings. Ending the session restores your previous mode and audio choices without changing saved preferences. Stealth stays on until you restore the app, so ending a recording during a screen share does not reveal the workspace. You can also restore the app while the interview is still running.

### Shorten and save answers

See [reply actions](../docs/active-meeting-layouts.md#reply-actions) for shortening, restoring and bookmarking the displayed answer. Bookmarks live in `saved-answers.json` independently of recordings.

### Meeting recap

Ending a local session with a transcript opens [**Briefing**](../docs/commit-bird-recap.md) from Meeting or Transcript when it is safe to leave the page. You can also open any meeting in **Saved meetings**. The transcript is available while notes are being written. A failed summary can be retried. Editing your own notes is always an option.

Recordings start with a title based on the local start time. The same AI request that writes the final recap can replace that timestamp with a topic of up to eight words in your **AI output language**. If the provider fails or omits a usable title, the timestamp stays. Retrying the recap can fill it in later. Imported transcripts keep their filenames.

To rename a meeting, open it in **Saved meetings**, edit the title and choose **Save changes**. A late response or a rewrite preserves your title. Date and time remain visible separately. Opening the app does not send older meetings for renaming.

## Meetings with names

[Import a transcript](docs/MEETINGS.md) to retain attribution from a file. In a [voice room](docs/ROOMS.md) the note taker sends participants’ audio to the configured speech provider. The optional [meeting agent](docs/MEETINGS.md#unattended-meetings-paused) requires a separate developer build.

### What leaves this PC

Cloud transcription sends audio to the speech provider. Answers and recap requests can send transcripts, selected context and attachments to the chosen assistant. On-device speech affects transcription only. See [account boundaries](../docs/specs/account-evidence.md) and [privacy controls](../docs/specs/08-privacy.md).

## From a meeting to a pull request

- [Create a project](docs/WORKBENCH.md#creating-a-project) from a local folder or GitHub repository. A ticket is optional.
- [Start a coding session](docs/CODE_PANEL.md) with a shell, Claude Code or Codex. Check the working path before editing. For parallel changes choose an isolated worktree.
- [Draft tickets](docs/MEETINGS.md#automatic-tickets) from a meeting. Review and approve a ticket before starting its worktrees.
- [Review changes and prepare a pull request](docs/PULL_REQUESTS.md). Posting to GitHub requires a separate confirmation.

## Default shortcuts (Windows)

See the [Windows and macOS shortcuts](../README.md#default-shortcuts). **F11** toggles fullscreen and **Shift+F11** toggles focus view on Windows. [Appearance and navigation](docs/UI.md) covers the sidebar and theme settings.

Ctrl+Enter, Ctrl+R, Ctrl+comma, Ctrl+Arrows and Ctrl+Shift+Up/Down are registered system-wide only while the overlay is visible or a Commit Bird window is in front, so they don't break other apps. They are also free while the cursor is in a terminal of the Code page. If another app already holds a shortcut, the app says so and Settings will not save until you choose a different one. On macOS, `CommandOrControl` defaults use `Cmd` instead of `Ctrl` (for example `Cmd+Shift+\`, `Cmd+\`, `Cmd+Enter`, `Cmd+R`, `Cmd+,`, `Cmd+Arrows`, `Cmd+K`), and `Alt` corresponds to `Option`.

## Run against the local mock (no API keys)

Use the [two PowerShell windows](TESTING.md#start) for a local test, or [run the mock in Docker](docker/README.md). Use synthetic data. The mock records request details for inspection.

## Tests

From `rust/` run `cargo test --locked --workspace`. See [desktop verification](TESTING.md), [recorded fixtures](parity/README.md) and [release checks](../docs/specs/10-release.md).

## Data

The app data directory is `%APPDATA%\Commit Bird` on Windows and `~/Library/Application Support/Commit Bird` on macOS. Meeting, mode and context files remain compatible with data created by the former Electron app. Legacy Electron-encrypted API keys must be entered once in Rust; if an existing `settings.json` contains encrypted keys or cannot be safely parsed, Rust reads the available preferences and writes its own `settings.rust.json`, leaving the original file untouched. Use `COMMIT_BIRD_DATA_DIR` for isolated testing.

The workbench has its own files there and changes none of these: `workspaces.json`, `projects.json`, `workbench-settings.json`, `meeting-workspaces.json`, `meeting-extras.json` (who spoke), `agent-runs.json`, `ignored-issues.json`, and the folders `tickets`, `sessions` and `reviews`. No token is in any of them. The folders with the worktrees are in `Commit Bird\sessions` in your home folder, or where Settings says.
