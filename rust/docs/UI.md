# The main window

Choose **Light**, **Dark** or **Auto** under **Settings → Appearance → Theme**. Auto follows the system palette. Selecting a preview changes the draft. **Save settings** applies it and **Reset** discards it. In `workbench-settings.json`, both `white` and `light` select Light. The legacy `original` value, unrecognized values and missing preferences resolve to Dark. Auto stays saved as `auto` across palette changes. It follows the Windows app color mode independently of the taskbar, or the Mac app appearance. If the system value is unavailable, Auto keeps the last known palette or starts in Dark and checks again. If saving the theme fails, fix file access and choose **Save settings** again to retry the same selection.

The [Commit Bird identity guide](../../brand/commit-bird/index.html) contains the source artwork and exports. Use the small drawing for the 18 px title mark and the tray, including their high-density renditions. Permission setup uses the square tile. Interface icons come from Lucide (ISC licence, shipped with gpui-kit) or are drawn in code.

The [Commit Bird workspace guide](../../docs/commit-bird-workspace.md) contains reference screenshots and reproduction commands.

## Rules

- The meeting comes first. Whatever page is open, a running session is visible at the bottom of the sidebar, and it can be paused and ended there.
- Meeting focus hides work pages from the sidebar and defers their messages. Nothing on the Home pages moves when listening starts.
- Use the roles in [theme.rs](../crates/app/src/theme.rs) for colours, sizes, radii and typography. The floating overlay shares the selected palette and retains independent opacity through its `o_*` roles.
- State is never told by colour alone: a word, a shape or an icon goes with it.
- Every control has hover, pressed, focused (visible ring for the keyboard), disabled and, where it runs, busy states. Icon-only buttons have a tooltip with the name and the shortcut.
- Texts are short and say what happens. No em dashes, no decorative capital labels outside the category headers of the sidebar, no gradients, no glow.

Use the [theme definitions](../crates/app/src/theme.rs) for exact values. Keep text readable over the accent color, pair status colors with labels and verify both palettes at compact widths.

## Window

The main window opens at 1280 × 800 with a minimum of 940 × 620. The sidebar scrolls independently, with the session and user controls pinned at the bottom. The title bar includes Back, Forward, sidebar visibility, command search and window controls. Fullscreen moves navigation controls into the page header.

Use **Alt + Left** and **Alt + Right** on Windows or **Command + [** and **Command + ]** on Mac to go Back and Forward. The mouse’s Back and Forward buttons follow the same history. Each visit remembers its own archive search, filters and scroll position. Board keeps its project and column positions. Code returns to the same session and selects its earlier tab when available. Navigation never restarts a terminal. A new destination after Back clears Forward. The app skips unavailable destinations and explains what happened. Navigation history stays in memory and clears on restart.

### First launch

Commit Bird checks device permissions before showing meeting setup. The setup screen shows the first missing permission and your progress. Use **Request access** when available on Mac, or **Open privacy settings**. Return to Commit Bird or choose **Check again** after changing a setting. You can quit from any step. Automatic recovery and account refresh wait until access is available.

If a permission is revoked, Commit Bird stops capture and keeps the confirmed transcript. Audio still awaiting transcription may be lost. Grant access again, then resume the recording or repeat the action yourself.

### Sidebar

- **Find a meeting** opens Saved meetings and focuses its search. The archive keeps the last search when you open a meeting, go Back or switch pages. The search clears when the app restarts. Use project, date and open-action filters to narrow the archive.
- **Saved meetings** opens **By project**. Choose **By date** for a chronological list. Right-click a meeting or use its **…** menu to rename it, edit notes, change its project or confirm deletion. Switching views preserves the filters and the meetings selected for Ask AI.
- In **Saved meetings**, use **Choose a source** for a question about several meetings when the profile includes multiple accounts. Review the cards marked **Included in Ask AI**. A question includes up to eight matching meetings. The choice lasts for this window and stays separate from the board. Open one meeting to ask about it alone.
- **Meeting**, **Transcript**, **Saved meetings**, **Context library** and **Modes** stay together.
- **Board**, **Pull requests**, **Projects** and **Code** share this list. Meeting focus hides development pages until focus ends.
- **Projects** lists saved projects with their original owners. Selected projects retain their GitHub account and repository associations. **Sessions** shows project and ticket sessions in this local profile. The sidebar and command search reopen the original owner and checkout or ticket, without starting another terminal. A change of board leaves the session links available.
- Use **No tickets** or choose the project for draft tickets before recording. Changing the active board during a meeting leaves the recording destination intact.

### Returning to previous pages

Back and Forward follow the main window’s visits. Opening a new destination after Back replaces the forward path. Save or discard outstanding edits before using the arrows. Opening an existing terminal tab from history does not submit instructions.

### Meeting controls and sidebar toolbar
- A running meeting shows its state, timer, pause or resume button and end button above the toolbar.
- The fixed 48 px toolbar shows the bird and a short status, or the connected GitHub identity. Meeting focus, the floating widget and Settings remain directly accessible.
- Start listening, Start Interview and the source selector stay on the idle meeting screen. Repeat the audio tests from Settings → Meeting and overlay → Audio checks. An audio error also offers a shortcut to device setup.

### GitHub pictures

Use `kit::avatar(login, size).github()` only for GitHub identities. Keep the picture inside the existing circle and leave the status dot outside it. The cache in [avatars.rs](../crates/app/src/avatars.rs) shares requests across views by lowercase login and runs up to four downloads at once. It retries failed lookups on demand after five minutes. Startup keeps the newest 512 cached pictures.

For an offline screenshot, point `COMMIT_BIRD_DATA_DIR` at an isolated folder containing `github-avatars/gh-alice.png` and `github-avatars/gh-acme-tools.png`, then use `--shot S20`. Missing or invalid fixtures show initials. Test and screenshot runs with a custom data folder never fetch pictures from GitHub.


### Settings
A full window view over everything: a navigation column at the left (grouped, with a search field), one section at a time at the right, at most 660 px wide, and a round close button with "Esc". Sections: AI agent, Transcription, Meeting and overlay, Shortcuts, Overlay shortcuts, Stealth, Desktop, then GitHub, Members, Code and reviews. Esc and the close button go back to the page that was open. With edits, a bar slides in at the bottom: "You have unsaved changes", Reset, Save settings. While a session is open the bar says why saving waits, and the session panel with Pause and End is below the navigation. The bar is as wide as the form. "Reset" fills the form again with what is stored. A saved key is drawn as dots with the tag "Stored", the field itself stays empty. A shortcut field has a pencil, and a button for the default keys where they differ. An empty field in Code and reviews clears the stored value; the app never installs a CLI, it shows the command as text.

A shortcut is recorded, not typed (`kit::shortcut_field`, `recorder.rs`): a click or Enter on its keys, then the new ones. Esc keeps the old ones, Backspace turns the shortcut off (not the one of stealth mode), and keys without Ctrl, Alt or Win are not taken. A small button brings the default back. Keys that another action has are named under the field at once. While it records, the system-wide shortcuts of the app are off and the ones in the window run nothing. They come back on every way out: keys taken, Esc, another field, section or page, a press beside it, the window closed or hidden, stealth, Meeting focus, a session, any other action. While a session runs nothing can be recorded. The keys that ended it count as held until they are up, so they run nothing either.


## Floating overlay

[Glance, Cue strip and Sidecar](../../docs/commit-bird-overlay.md) share the same floating window and follow the desktop theme. The layout changes immediately from the overlay menu or the Meeting and overlay settings. The window resizes around its top centre, including when collapsed. The main Meeting layout stays independent.


## Automation

Expose stable probes for new controls and cover navigation in the [desktop tests](../TESTING.md).
