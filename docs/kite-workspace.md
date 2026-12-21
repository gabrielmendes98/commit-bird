# Kite workspace screens

The main window uses the same Kite palette as the [active meeting layouts](active-meeting-layouts.md). Dark is the default. Choose White or Original under **Settings → Desktop → Theme**. A short bar and a tinted background mark the current page. Status labels and icons remain visible independently of the accent colour.

## Native views

Open a page name to see the 1280 × 800 capture. These screenshots use synthetic meetings, repositories and accounts.

| Page | Shot ID | What to look for |
| --- | --- | --- |
| [Transcript](kite-workspace/transcript.png) | `S07` | A start time anchors the first paragraph. The source and session status stay in the footer while new words arrive. |
| [Saved meetings](kite-workspace/saved-meetings.png) | `S08` | Each card puts the date above the title and the duration below the preview. The header still opens saved answers. |
| [Context library](kite-workspace/context-library.png) | `P06` | Notes and documents share one column. Unsupported files keep their error alongside the file name. |
| [Modes](kite-workspace/modes.png) | `P07` | The editor identifies the current mode with its own icon. The “In use” badge distinguishes the active mode from one being previewed. |
| [Board](kite-workspace/board.png) | `S20` | Column counts align on the right so titles and counts can be scanned separately. The four columns keep their own scroll positions. |
| [Projects](kite-workspace/projects.png) | `S23` | Open a folder in Code, create a ticket or view the project board. Add a repository starts collapsed when a local folder is ready. |
| [Start coding](kite-workspace/code-empty.png) | `CODE-EMPTY` | Open Projects for direct access to Codex, Claude Code and a shell. Tickets provide an optional separate checkout. |
| [Pair review](kite-workspace/pair-review.png) | `S41P` | The review bar shows two findings from Codex for Claude Code. The author terminal is shown in its startup state. |
| [Code](kite-workspace/code.png) | `S40` | Ticket setup places the AI tool and shell above a preview of the repositories and branches. |
| [Pull requests](kite-workspace/pull-requests.png) | `S42` | Failed checks and requested changes appear first under “Needs attention”. The grouping follows the active filter. |
| [Settings](kite-workspace/settings.png) | `SET:desktop` | Desktop previews the rail, messages, composer and Kite icon for all three themes. Save settings to apply the choice. |

## Empty and compact views

| [Listening for speech](kite-workspace/listening.png) | [Compact Saved meetings in White](kite-workspace/compact-history.png) | [Empty Board](kite-workspace/no-board.png) |
| --- | --- | --- |
| ![Transcript waiting for the first words](kite-workspace/listening.png) | ![Saved meetings in one column](kite-workspace/compact-history.png) | ![Empty board linking to saved meetings and projects](kite-workspace/no-board.png) |

The empty Transcript uses the same Kite and waveform as Meeting. The waveform moves to the footer once speech arrives. An idle session links to Meeting, a missing transcription key links to Settings, and a paused session points to the sidebar. Clip recording explains when transcription starts. Reduced motion keeps the bars still.

## Reproduce a view

Run these commands from `rust/` on Windows. Replace the shot ID with one from the table to inspect another page.

```powershell
cargo build --locked -p meeting-copilot
$env:COPILOT_SHOT_THEME = "dark"
.\target\debug\meeting-copilot.exe --shot TRANSCRIPT-LIVE --out "$env:TEMP\kite-listening.png"
.\target\debug\meeting-copilot.exe --shot S22 --size 940x620 --out "$env:TEMP\kite-board.png"
$env:COPILOT_SHOT_THEME = "white"
.\target\debug\meeting-copilot.exe --shot S08 --size 940x620 --out "$env:TEMP\kite-history.png"
```

Use `TRANSCRIPT-IDLE`, `TRANSCRIPT-SETUP`, `TRANSCRIPT-CLIP` and `TRANSCRIPT-PAUSED` for the other transcript states. Use `HISTORY-EMPTY`, `P06E`, `S22`, `PROJECTS-EMPTY`, `CODE-EMPTY` and `PULLS-EMPTY` to check the first visit to each page.
