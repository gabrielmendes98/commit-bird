# Test steps

For the full hosted rehearsal, dispatch **Rust desktop validation** with `windows_desktop`. The Windows UI runs on a fresh runner separately from service and account tests. Choose `windows_ui_only` to repeat just the UI job. A failure at the permission check means the full suite did not run. Inspect the device access screen and verify permissions on an eligible host before retrying.

## macOS

Use a Mac with Xcode, the macOS 26 SDK and a logged-in graphical desktop. The following commands start in `rust/`. The temporary desktop profile uses memory-backed secrets. It runs without recording audio, capturing the screen or contacting a provider.

```sh
export MACOSX_DEPLOYMENT_TARGET=13.0
cargo build --locked -p commit-bird-mock --bins
cargo test --locked --workspace --no-fail-fast
cargo build --locked -p commit-bird
clang -fobjc-arc -framework AppKit -Wall -Wextra -Werror crates/platform/examples/probe_appkit.m -o /tmp/commit-bird-appkit
/tmp/commit-bird-appkit
python3 e2e/macos_desktop.py target/debug/commit-bird --run
```

The last step opens visible windows and temporarily registers Command+Control+Option+Shift+F19. Pass `--stealth-hotkey` with a free accelerator if needed. You can pass a packaged `.app` instead of the debug executable. This checks opening, the overlay, menu bar presence, local speech preferences, stealth recovery and quitting. A passing smoke test cannot verify the receiver's view of screen sharing.

For hardware checks use the signed [macOS bundle](README.md) and a disposable `COMMIT_BIRD_DATA_DIR`. With consent, check microphone and system audio separately and together, then unplug and switch an input. Exercise denied access and recovery in System Settings, stop during startup and try local transcription on macOS 26+. Test the interactive screenshot cancel path and restoration on two displays with different scaling. Confirm sharing behavior from a second computer using [the compatibility matrix](../docs/stealth-compatibility.md). Use a disposable OS account for Keychain and login-item checks. A data-directory override deliberately bypasses both services.

## Recorder and audio verification

Start in `rust/`. Use a debug app and mock built from the same checkout. The Windows runs use a temporary profile, a hidden desktop, a private clipboard and synthetic audio. The Mac replay opens windows on the current desktop and requires a graphical login.

```powershell
cargo build --locked -p commit-bird --bin commit-bird
cargo build --locked -p commit-bird-mock --bin commit-bird-mock
python e2e/hidden_desktop_recorder_tools.py target/debug/commit-bird.exe target/debug/commit-bird-mock.exe
python e2e/recorder_live.py target/debug/commit-bird.exe target/debug/commit-bird-mock.exe
```

The first test holds a translation until after opt-out, rejects the next request and checks explicit retry, paused catch-up, privacy and saved links across restarts. The second replays fictional speech through a 12-second simulated microphone interruption. It requires a debug build. The other input must stay active, one interruption must recover and the transcript must contain the sentence once.

Append `--real-codex` on Windows only when authorized to use the signed-in Codex CLI. This separate assistant run skips fault injection. It sends fictional text and questions and may use account allowance. No device audio is needed. On Mac use `python3 e2e/recorder_live.py target/debug/commit-bird target/debug/commit-bird-mock` with the local mock. Run the separate packaged test above for actual release-window behavior.

The Windows detection script and Mac package test hold `browser-preview` for eight seconds, then switch to `browser` in the isolated test profile. Only the latter may show an invitation. This exercises the app after classification. Test native browser controls separately using the [private call procedure](../docs/specs/25-meeting-invitation.md#verification). On a Mac with no Accessibility grant, confirm browser audio alone never requests access or starts listening.

### Before the hardware round

On Windows, run `python e2e/run_regression.py target/debug checks-results readiness audio detection listening updates` from `rust/` with a new output directory. The tests use an isolated desktop, local HTTP fixtures and synthetic audio. The packaged Mac rehearsal checks Settings navigation, both audio controls and snooze. Run the recorder rehearsal above separately.

| Check on the installed build | Expected result |
| --- | --- |
| Save transcription settings and use **Test connection** | Model access or a specific local explanation appears. This makes no audio upload. Only send an optional cloud sample with approval for any charges. |
| Visit two pages, use mouse Back and Forward, then right-click a saved meeting and press Escape | The pages follow history and the context menu closes without changing the meeting. |
| In **Meeting and overlay → Audio checks → Device check**, select the headset mic and a separate output and start **Test audio** | Speak and play a clip separately, then together. The two meters follow their own inputs. Stop the test before starting a meeting. |
| Disconnect the headset mic for 12 seconds during an authorized meeting | The other stream continues. Change the OS default and return the same headset. Reconnect explicitly. Check one recovered interruption with the right duration and no repeated speech. |
| Visit a private browser lobby, join, snooze and resume | No prompt in the lobby. After joining, confirm the prompt withdraws on snooze and returns after fresh confirmation. Save a browser exception and repeat after relaunch. |
| Compare recording, pause, loss, recovery and stop in both appearances | The main window, tray, microphone, recorder and overlay agree. Check that clocks and independent waveforms still work. |

Record OS, build, pass or failure and a redacted observation. Keep simulated results separate from physical-device evidence. Do not include device identifiers, account data, raw errors, audio or meeting text.

### Switch two real Windows outputs

Run `cargo run --locked -p commit-bird-platform --example probe_audio_routes` to list the current output indices. With permission to capture local system output, choose two different devices and append `-- --switch FIRST SECOND`, replacing both names with the indices. Keep both connected for this test. It takes about 16 seconds, checks fresh loopback packets, attempts a missing route and checks retry and stop. It opens no microphone, saves no samples and leaves the Windows defaults alone.

Physical unplug, voice, real calls, screen sharing and mouse tests have [separate steps and results](../docs/specs/recorder-evidence.md#device-checks).

## Windows permission regression

From `rust/` after `cargo build --locked --workspace`, run `python e2e/run_regression.py target/debug permission-results permissions --jobs 1` with a new output folder. The [permission scenario](e2e/hidden_desktop_permissions.py) also runs in the full Windows suite. It uses a hidden desktop, an isolated profile, mock services and synthetic audio. Start on a machine where the Windows microphone privacy check passes. The debug-only denial marker can withdraw access. Removing it restores the normal OS check. The test never changes system settings. Verify real prompts and hardware separately using the [permission checklist](../docs/specs/17-permission-onboarding.md).

## Windows

About 20 minutes. No API keys and no Docker needed. You need two PowerShell windows (Zed's terminal is fine).

The answers and the transcript come from a mock server. They are scripted, so they will not match what you ask or what your video says. You are testing that the app works, not the quality of the AI.

## Start

**Window 1, the mock server.** From the repository root, leave this running.

```powershell
Set-Location rust
$env:HOST="127.0.0.1"; cargo run --locked -p commit-bird-mock
```

**Window 2, the app.** Start both windows in the repository root. Run both blocks below in window 2.

```powershell
$env:AGENT_PROVIDER="openai"
$env:COMMIT_BIRD_OPENAI_BASE_URL="http://127.0.0.1:8787/v1"; $env:COMMIT_BIRD_GROQ_BASE_URL="http://127.0.0.1:8787/openai/v1"; $env:AGENT_API_KEY="mock"; $env:STT_PROVIDER="openai"; $env:STT_PROVIDER_API_KEY="mock"; $env:COMMIT_BIRD_DATA_DIR="$env:TEMP\commit-bird-test"
```

```powershell
Set-Location rust
cargo run --locked -p commit-bird
```

`COMMIT_BIRD_DATA_DIR` keeps test data in a temporary folder and API keys in memory, so your real settings are not touched.

## Tests

### 1. Start-up
- [ ] The workspace opens on the Meeting page.
- [ ] If another app holds a shortcut, a notice identifies it. The meeting remains usable. Save a transcription key without changing shortcuts, then try assigning a new conflicting shortcut and confirm that the change is refused.
- [ ] Open **Settings → Updates**. Check the installed version, platform and release notes action. Follow the [update and recovery drill](../docs/desktop-updates.md) with a test build.

### 2. Ask AI
- [ ] Type a question, click **Ask AI**. The answer appears word by word in the overlay and in the response card.
- [ ] Ask again and click **Stop response** quickly. The overlay says "Response stopped."
- [ ] Click **New chat**. The conversation is cleared.
- [ ] Open **Settings**, then click **Meeting**, **Transcript** and **History**. Each one opens on the first click, also while a dropdown is open.
- [ ] Maximise the window, then click **Full screenshot**. The window stays maximised, and the app is not in the picture.

### 3. Live session
- [ ] Play a video with speech. Press **Ctrl+Shift+\\**. The overlay shows the audio meter and the clock starts.
- [ ] Open **Transcript**. Text appears about every 6 to 10 seconds.
- [ ] Press **Ctrl+Enter**. The answer uses the transcript.
- [ ] Type a question in the workspace and press **Ctrl+Enter** there. Your question is the one that is asked.
- [ ] Back on **Meeting**, click **Pause audio**, then **Resume audio**. The old text stays and new text is added.
- [ ] Press **Ctrl+Shift+\\**. The session ends.
- [ ] Auto-answer: in **Settings**, set **Auto-answer interview prompts** to On and save. Choose the **Interview** mode, start a session and play speech that ends with a question. About 1.2 seconds after it goes quiet, the overlay answers by itself.
- [ ] Open **History**. The meeting is there, and its label changes from "Transcript" to "Notes" after a moment.

### 4. Screenshots
- [ ] Press **Alt+Shift+Space**, drag a box. You get a code answer, and it is in your clipboard (paste it somewhere).
- [ ] Press **Alt+Shift+Space**, then **Esc**. Nothing is asked.
- [ ] On **Meeting**, click **Full screenshot**. You get an answer.
- [ ] Click **Improve solution**, or press **Alt+Shift+I**. You get a second, improved answer.
- [ ] Tick **Use screen context** and ask a question. Our windows hide for a moment, then the answer arrives.

### 5. Overlay
- [ ] **Ctrl+\\** hides and shows it.
- [ ] While it is visible: **Ctrl+Arrows** move it, **Ctrl+Shift+Up/Down** scroll a long answer.
- [ ] **Alt+Shift+-** and **Alt+Shift+=** change opacity. **Alt+Shift+0** resets it.
- [ ] Start with a fresh profile. **Glance** opens by default. Type a draft and use **… → Overlay layout** to switch to **Cue strip**. Use **Ask** to reveal the same draft.
- [ ] Use the arrows on a long plain answer. Opening and closing **…** keeps the same cue. Code and tables scroll intact.
- [ ] Switch to **Sidecar**. Toggle the transcript, collapse and expand the window, then restart the app. Sidecar stays selected and the main Meeting layout stays unchanged.
- [ ] Choose **Glance** under **Settings → Meeting and overlay → Floating overlay**. The change applies immediately.
- [ ] Save an answer in the overlay and check it under **Saved meetings → Saved answers**. Shorten and restore the answer, checking both windows.
- [ ] Click the mode name in the header or **…** menu and choose another mode.
- [ ] Drag by the bar at the top, slowly and then quickly. It follows the mouse and stops when you let go.
- [ ] Click anywhere in the overlay, then press **Esc**. It hides.
- [ ] With no session and **Use screen context** off: show the overlay with **Ctrl+\\**, click another app, then press **Ctrl+Enter** and type. The text goes into the overlay. **Esc** hides it.

### 6. Stealth and protection
- [ ] Click **Protect** in the overlay, then take a screenshot with **Win+Shift+S**. The overlay is not in the picture. Click **Protect** again to turn it off. Both windows stay in place, with no gap on the right.
- [ ] **Alt+Shift+S**: the workspace and tray icon disappear, and clicks go through the overlay.
- [ ] **Alt+Shift+S** again: everything comes back.

### 7. Context library and modes
- [ ] **Context library**: add a PDF, DOCX or text file. It shows "Ready".
- [ ] Write something in **Your notes** and click **Save text**.
- [ ] **Modes**: the active mode opens by itself. Click a mode, change the text, click **Save and activate**. Your copy opens and has a check mark. **Delete mode** asks first.

### 8. History
- [ ] Type in the search box. The list filters while you type, and **Enter** opens the first result. **Delete** asks first.
- [ ] Open a meeting, change the title, click **Save changes**.
- [ ] Click **Copy Markdown** and paste it somewhere.

### 9. Settings
- [ ] Set **Default opacity** to 20 and click **Save settings**. You get an error.
- [ ] Set it to 60 and change **Full screenshot** to `Alt+Ctrl+F9` (needed because of the shortcut clash). Save. You see "Settings saved", and the overlay becomes more transparent.
- [ ] Click **Check Windows permissions**. The microphone status appears.

With Codex installed and signed in (it uses your plan, so ask with made-up text):
- [ ] Open **AI agent** and choose **Codex CLI**. The key field goes away, and the page says where Codex was found. Save.
- [ ] Ask something on the Meeting page. The answer comes as a whole after some seconds.
- [ ] Ask for a long text and click **Stop**. It stops at once, and the next question works.
- [ ] Choose **OpenAI** again and save. The key is still stored.

Without Codex or its plan, `python e2e/hidden_desktop_codex.py <app.exe> <commit-bird-mock.exe> <folder>` does the same with a stand-in, off the screen (`commit-bird-fake-cli.exe` has to be beside the mock).

### 10. Windows integration
- [ ] Close the workspace with X. The app keeps running.
- [ ] Right-click the tray icon, **Open Commit Bird**. The workspace returns.
- [ ] Run the app command again in a third window (set the environment line there too). It exits at once and the first app's workspace comes to the front.
- [ ] Tray icon, **Quit**. The app closes.

### Meetings with names

Safe with the mock, without an account:

- [ ] On **Meeting**, choose a project for the tickets, listen for a minute and end the session. Draft tickets appear on the **Board**, all in To do.
- [ ] In **Saved meetings**, import a `.vtt` file. The meeting shows who spoke.

For the following lab checks, build the matching [voice room](docs/ROOMS.md#building-the-helper) or [meeting agent](docs/MEETINGS.md#unattended-meetings-paused) feature first. Obtain consent and check provider charges before testing.

- [ ] **A room on two PCs.** Build `commit-bird-room.exe` (see the README), enter the address and the key of a LiveKit project of your team in **Settings → Rooms** on both, and join the same project. Talk, once with headphones and once with speakers. Listen for an echo, and for the first word of somebody who just came.
- [ ] Start the notes on one PC. The other one shows by whom. End them: only the first PC saves the meeting, with both names.
- [ ] **Copy a guest pass**, and join with it on a PC that has no key. The dialog shows the server before you press **Join**, and the guest is not offered to take notes.
- [ ] **An agent in a real Google Meet and a real Teams meeting.** It asks to join, has the name you gave it, and writes one line in the chat. Afterwards the names are right and the copy at the service is gone. With Skribby, see whether lines come while people speak: if the log says that the live connection leads away from Skribby, its host has to be added in `ai/src/meeting_agent.rs`. Try Zoom once, to see whether it gets in at all.
- [ ] Look up what one hour cost: at the bot service, and for the notes of a room with four people.
- [ ] Let somebody read the sentence about consent who does not know the feature. Ask them what it does.

### Project terminals and pair programming

1. Open a local folder from Projects, then open Code from its empty board. Start Codex, Claude Code and a shell without creating a ticket. Check that changing a title leaves adjacent close buttons in place.
2. Enable **Pair programming** under **Settings → Code and reviews**. Switch Meeting and overlay layouts. Check the saved preference after restart.
3. Use a disposable ticket with a committed change. Ask the other tool to review. Check cancel, invalid output, a missing author and a newer local commit on an open pull request. An active author must receive no automatic keystrokes.
4. With the local CLI doubles, send three rounds of findings and verify the pause before **Go on**. Confirm that a repeat send does not count twice. Only an explicit publish or push can change GitHub.
5. For a manual live check, use a disposable repository and inspect the first approval question yourself. The automated checks never approve a real CLI prompt.

### Windows regression suite

From the Rust workspace, choose a new output directory for each run. Use a quiet PC for the timing checks.

```powershell
cargo build --workspace --locked
cargo test --workspace --locked --no-fail-fast
python e2e/run_regression.py target/debug target/regression-01
```

The runner copies binaries and scripts before starting. It uses synthetic audio and a separate profile for each script. Stage runs alone before the parallel groups. During its timed samples the app suspends automation file reads and state publication. The window keeps rendering. The summary includes the longest frame gap, intervals above 25 ms and inactive frames. The active ten-second sample must exceed 50 fps without rebuilding the workspace or shell. Workbench, Home and Speed run individually after the other workers exit. Append one or more short names to run a subset. For example, `direct people archive restart` checks project terminals, shortcuts, saved meeting searches and hard restarts. The [archive scenario](e2e/meeting_archive.py) shares a twelve-meeting fixture with the Mac package test. Both launch the same isolated profile twice and compare all twelve records after renaming the oldest. The separate LiveKit test is documented in [ROOMS.md](docs/ROOMS.md).

After the idle sample, Stage counts GPUI frame callbacks for three seconds with the stand-in paused. The summary reports the callback rate, gaps, inactive ticks and any incidental terminal redraws. This measures how often this window receives callbacks without asking GPUI to redraw it. It does not measure the monitor refresh rate. If both rates are low, investigate frame scheduling and machine load. If only the drawing rate is low, investigate the cost of drawing and presenting the window.

Stage then measures a full ten seconds of drawing from the app's monotonic render timestamps. The hidden workspace must stay active and the stand-in must exceed 50 frames per second without rebuilding the shell or workspace. The terminal render counter must agree with the observations in that sample. The log reports the share of total CPU capacity used by the host and by the app during that interval. The host figure includes the app. Neither the paused rate nor CPU samples affect the pass threshold. If activation fails, inspect the hidden desktop setup before interpreting the timing result.

For a clean checkout rehearsal, run [Rust desktop validation](../.github/workflows/rust-validation.yml) with `windows_desktop` enabled. It also runs the [locked site build](../site/README.md#run-and-build) on both operating systems. Run the [Windows installer check](../.github/workflows/windows-installer.yml) against the same revision. Compare the commit IDs and tracked file counts in the job reports. Keep preview results separate from production release evidence.

## Manual checks

Use a real keyboard and mouse for tray actions, long scrolling answers, multiple monitors and display scaling. Verify both audio sources on an approved test call. Keep provider charges and meeting consent in mind. Use [the desktop evidence](../docs/specs/desktop-evidence.md) to distinguish historical runs from checks on this build.

## If something goes wrong

Use the restore shortcut or tray to bring a hidden test app back. End any active meeting and exit only the test instance.

Shortcut does nothing: another app may own it. Change it in Settings.

No answer arrives: check that window 1 is still running.

```powershell
Invoke-RestMethod http://127.0.0.1:8787/health
```

## Finish

Exit the test app, press Ctrl+C in window 1 and remove only the disposable profile created for this run.

## Report a problem

Copy this for each one: step number, what you did, what you expected, what happened, and a redacted screenshot. See [safe support reports](../docs/troubleshooting.md).
