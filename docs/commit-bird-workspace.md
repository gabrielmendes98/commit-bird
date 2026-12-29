# Commit Bird workspace screens

The main window uses the same Commit Bird palette as the [active meeting layouts](active-meeting-layouts.md). Dark is the default. Choose Light for White, Dark for Original, or Auto to follow your system under **Settings → Appearance → Theme**. A short bar and a tinted background mark the current page. Status labels and icons remain visible independently of the accent colour.

## Window controls

Use the buttons at the left of the title bar to collapse the navigation, find a command, enter Focus view or toggle fullscreen. In fullscreen these controls move into the app. The recording status and session controls remain accessible.

| Shortcut | Action |
| --- | --- |
| F11 | Enter or leave fullscreen on the current display |
| Shift+F11 | Toggle Focus view, which hides the rail and sidebar. Meeting focus remains a separate privacy setting. |
| Ctrl+K | Search pages, local projects, workspaces and layout commands. With multiple monitors, search for **Move to display** outside fullscreen. Choose with the arrow keys and Enter. |
| Esc | Close the open menu or dialog first. Outside terminals, Esc also exits fullscreen. |

Drag the border beside navigation, the details panel, the live transcript or a terminal pane to resize it. **Reset panel layout** in Commands returns to the default widths. The app remembers window bounds and maximization. If the monitor is gone, it brings the window back inside the nearest available work area.


## Meeting setup

See [first launch](commit-bird-onboarding.md) to choose an assistant and [audio checks](commit-bird-audio.md) to test the system output and microphone separately.

## Coding without tickets

Choose **Projects → Open in Code**. See [direct terminals](../rust/docs/CODE_PANEL.md#direct-project-terminals) for session names, splitting tabs, Shared and Isolated workspaces and deleting a session.

### Bringing isolated changes back

1. Ask the CLI to commit the changes you want, or use Git in the terminal. Leave the parent and session checkouts clean.
2. Choose **Merge into parent branch**. Check the files, destination branch and commit IDs. If conflicts appear, merge the parent into the isolated session, resolve the listed conflicts there and commit. Reopen the preview.
3. Confirm the local merge. The app stops only that session’s terminals and removes its clean worktree and merged session branch. No changes are pushed.

Closing an unused isolated session also cleans it up. Unmerged commits, changed files, untracked files and ignored files prevent cleanup. If a merge succeeded but the workspace was kept, move the local files you want to keep and use the session removal action again.

### Picking up where you left off

Leave the tabs you want open. If Commit Bird asks when you quit, choose **Keep terminals running**. Idle shells stay open automatically. When you reopen the app, the same tabs return, including their working folders, scrollback, active conversations and running servers. The selected tab and split layout are saved as you work. You can also reconnect after a desktop app crash.

Choose **Stop and quit** to end all terminal processes. Turning off the computer also ends the processes and clears the in-memory scrollback. For a stopped tab, choose **Reopen** for a fresh start or **Resume chat** to pick an existing Codex or Claude Code conversation. Commit Bird never repeats your commands. If you moved a project folder, select its new location first.


## Native views

Open a page name to see the 1280 × 800 capture. These screenshots use synthetic meetings, repositories and accounts.

| Page | Shot ID | What to look for |
| --- | --- | --- |
| [Meeting](commit-bird-workspace/ready.png) | `S01` | Start listening or start an interview. The lower toolbar holds focus, overlay and Settings. |
| [Assistant](commit-bird-workspace/assistant.png) | `ONBOARD-ASSISTANT` | An installed Claude Code appears alongside Codex and OpenAI API. |
| [Audio checks](commit-bird-workspace/audio-checks.png) | `SET:meeting` | Reopen Quick check or Device check from Meeting and overlay. |
| [Transcript](commit-bird-workspace/transcript.png) | `S07` | A start time anchors the first paragraph. The source and session status stay in the footer while new words arrive. |
| [Saved meetings](commit-bird-workspace/saved-meetings.png) | `S08` | Each card puts the date above the title and the duration below the preview. The header still opens saved answers. |
| [Context library](commit-bird-workspace/context-library.png) | `P06` | Notes and documents share one column. Unsupported files keep their error alongside the file name. |
| [Modes](commit-bird-workspace/modes.png) | `P07` | The editor identifies the current mode with its own icon. The “In use” badge distinguishes the active mode from one being previewed. |
| [Board](commit-bird-workspace/board.png) | `S20` | Column counts align on the right so titles and counts can be scanned separately. The four columns keep their own scroll positions. |
| [Projects](commit-bird-workspace/projects.png) | `S23` | Open a folder in Code, create a ticket or view the project board. Add a repository starts collapsed when a local folder is ready. |
| [Start coding](commit-bird-workspace/code-empty.png) | `CODE-EMPTY` | Open Projects for direct access to Codex, Claude Code and a shell. Tickets provide an optional separate checkout. |
| [Pair review](commit-bird-workspace/pair-review.png) | `S41P` | The review bar shows two findings from Codex for Claude Code. The author terminal is shown in its startup state. |
| [Code](commit-bird-workspace/code.png) | `S40` | Ticket setup places the AI tool and shell above a preview of the repositories and branches. |
| [Pull requests](commit-bird-workspace/pull-requests.png) | `S42` | Failed checks and requested changes appear first under “Needs attention”. The grouping follows the active filter. |
| [Settings](commit-bird-workspace/settings.png) | `SET:appearance` | Appearance previews Light, Dark and the palette that Auto selects. Save settings to apply the choice. |

## Empty and compact views

| [Listening for speech](commit-bird-workspace/listening.png) | [Compact Saved meetings in White](commit-bird-workspace/compact-history.png) | [Empty Board](commit-bird-workspace/no-board.png) |
| --- | --- | --- |
| ![Transcript waiting for the first words](commit-bird-workspace/listening.png) | ![Saved meetings in one column](commit-bird-workspace/compact-history.png) | ![Empty board linking to saved meetings and projects](commit-bird-workspace/no-board.png) |

The empty Transcript uses the same Commit Bird and waveform as Meeting. The waveform moves to the footer once speech arrives. An idle session links to Meeting, a missing transcription key links to Settings, and a paused session points to the sidebar. Clip recording explains when transcription starts. Reduced motion keeps the bars still.

## Reproduce a view

Run these commands from `rust/` on Windows. Replace the shot ID with one from the table to inspect another page.

```powershell
cargo build --locked -p commit-bird
$env:COMMIT_BIRD_SHOT_THEME = "dark"
.\target\debug\commit-bird.exe --shot TRANSCRIPT-LIVE --out "$env:TEMP\commit-bird-listening.png"
.\target\debug\commit-bird.exe --shot S22 --size 940x620 --out "$env:TEMP\commit-bird-board.png"
$env:COMMIT_BIRD_SHOT_THEME = "white"
.\target\debug\commit-bird.exe --shot S08 --size 940x620 --out "$env:TEMP\commit-bird-history.png"
```

Use `TRANSCRIPT-IDLE`, `TRANSCRIPT-SETUP`, `TRANSCRIPT-CLIP` and `TRANSCRIPT-PAUSED` for the other transcript states. Use `HISTORY-EMPTY`, `P06E`, `S22`, `PROJECTS-EMPTY`, `CODE-EMPTY` and `PULLS-EMPTY` to check the first visit to each page.
