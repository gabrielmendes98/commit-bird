# The main window

Choose **Light**, **Dark** or **Auto** under **Settings → Desktop → Theme**. Auto follows the system palette. Selecting a preview changes the draft. **Save settings** applies it and **Reset** discards it. In `workbench-settings.json`, both `white` and `light` select Light. The legacy `original` value, unrecognized values and missing preferences resolve to Dark. Auto stays saved as `auto` across palette changes. It follows the Windows app color mode independently of the taskbar, or the Mac app appearance. If the system value is unavailable, Auto keeps the last known palette or starts in Dark and checks again. If saving the theme fails, fix file access and choose **Save settings** again to retry the same selection.

The [Commit Bird identity guide](../../brand/commit-bird/index.html) contains the source artwork and exports. Use the small drawing for the 18 px title mark and the tray, including their high-density renditions. Permission setup uses the square tile. Interface icons come from Lucide (ISC licence, shipped with gpui-kit) or are drawn in code.

The [Commit Bird workspace guide](../../docs/commit-bird-workspace.md) shows the nine pages around Meeting, their empty states and compact layouts, with native screenshots and reproduction commands.

## Rules

- The meeting comes first. Whatever page is open, a running session is visible at the bottom of the sidebar, and it can be paused and ended there.
- Meeting focus hides work pages from the sidebar and defers their messages. Nothing on the Home pages moves when listening starts.
- Nothing that worked before is dropped. Every action of the old pages has a place in the new ones, with its shortcut shown.
- Use the roles in [theme.rs](../crates/app/src/theme.rs) for colours, sizes, radii and typography. The floating overlay shares the selected palette and retains independent opacity through its `o_*` roles.
- State is never told by colour alone: a word, a shape or an icon goes with it.
- Every control has hover, pressed, focused (visible ring for the keyboard), disabled and, where it runs, busy states. Icon-only buttons have a tooltip with the name and the shortcut.
- Texts are short and say what happens. No em dashes, no decorative capital labels outside the category headers of the sidebar, no gradients, no glow.

## Tokens

| Role | Light | Dark |
|---|---|---|
| Title bar and sidebar | #F3F1F5 | #202125 |
| Page | #FFFFFF | #2B2C30 |
| Panel | #FAF9FB | #323338 |
| Card | #FFFFFF | #393A40 |
| Body text | #2C2331 | #EDEDF0 |
| Primary control | #560E61 | #FFC35A |
| Text on a primary control | #FFFFFF | #171417 |

Use `on_brand()` for text and symbols on the primary control. Green indicates success and red indicates danger in every appearance. Test contrast across both palettes when changing a role. Set `COMMIT_BIRD_SHOT_THEME` to `white`, `dark` or `auto` with `--shot SET:desktop` to check the selector using sample data.

All sizes are logical pixels.

Sizes: rows 32 high with a step of 33 and 8 px at the sides, radius 8. Buttons 32 (small) and 40, radius 8. Inputs 40, radius 8. Switch 48 x 24 with a plain round of 16; off, its track is a grey lighter than the surface. The edge of a switch, checkbox or radio that is off uses `off_edge()` with a minimum contrast of 3:1 on each surface. Dialog 480 wide, 24 of padding, radius 12, two footer buttons of equal width. Settings content 660 wide. Message: picture 40 at 16 from the edge, text at 72, 16/22. People row 42, picture 32. Table row 61. Unsaved bar 54. Badge 16, round. Radii 4, 8, 12, 16. Spacing 4, 6, 8, 12, 16, 20, 24, 32, 40.

Type: Segoe UI. 24/30 and 20/24 semibold for titles, 16/20 semibold for section titles and names, 16/22 for messages and rows, 14/18 for help text, navigation and buttons, 12/16 for time, tags and category headers. Code: Consolas 14/18.

Weights: 400 and 600 only. Segoe UI has no 500; it is drawn as Semibold and looks too heavy. The theme has one name per role, and a test refuses a raw weight or colour in `ui/`:

| Token | Weight | For |
|---|---|---|
| `WEIGHT_TEXT` | 400 | messages, help, the line in the header, times, category names |
| `WEIGHT_ROW` | 400 | navigation and list rows keep their weight when selected. An accent bar and tinted background mark the selection |
| `WEIGHT_ATTENTION` | 600 | a row that is unread or waits for the person, a warning inside a text |
| `WEIGHT_NAME` | 600 | names of pages, sections, cards, fields and people |
| `WEIGHT_BUTTON` | 600 | the word on a button |
| `WEIGHT_TAG` | 600 | tags and counts; tags on cards of the Board are regular, so that the title leads |

## Window

The main window opens at 1280 × 800 with a minimum of 940 × 620. The sidebar scrolls independently, with the session and user controls pinned at the bottom. The title bar includes Back, Forward, sidebar visibility, command search and window controls. Fullscreen moves navigation controls into the page header.

Use **Alt + Left** and **Alt + Right** on Windows or **Command + [** and **Command + ]** on Mac to go Back and Forward. Each visit remembers its own archive search, filters and scroll position. Board keeps its project and column positions. Code returns to the same session and selects its earlier tab when available. Navigation never restarts a terminal. A new destination after Back clears Forward. The app skips unavailable destinations and explains what happened. Navigation history stays in memory and clears on restart.

### First launch

Commit Bird checks device permissions before showing meeting setup. The setup screen shows the first missing permission and your progress. Use **Request access** when available on Mac, or **Open privacy settings**. Return to Commit Bird or choose **Check again** after changing a setting. You can quit from any step. Automatic recovery and account refresh wait until access is available.

If a permission is revoked, Commit Bird stops capture and keeps the confirmed transcript. Audio still awaiting transcription may be lost. Grant access again, then resume the recording or repeat the action yourself.

### Sidebar

- **Find a meeting** opens Saved meetings and focuses its search. The archive keeps the last search when you open a meeting, go Back or switch pages. The search clears when the app restarts. Use project, date and open-action filters to narrow the archive.
- In **Saved meetings**, use **Choose a source** for a question about several meetings when the profile includes multiple accounts. Review the cards marked **Included in Ask AI**. A question includes up to eight matching meetings. The choice lasts for this window and stays separate from the board. Open one meeting to ask about it alone.
- **Meeting**, **Transcript**, **Saved meetings**, **Context library** and **Modes** stay together.
- **Board**, **Pull requests**, **Projects** and **Code** share this list. Meeting focus hides development pages until focus ends.
- **Projects** lists saved projects with their original owners. Selected projects retain their GitHub account and repository associations. **Sessions** shows project and ticket sessions in this local profile. The sidebar and command search reopen the original owner and checkout or ticket, without starting another terminal. A change of board leaves the session links available.
- Use **No tickets** or choose the project for draft tickets before recording. Changing the active board during a meeting leaves the recording destination intact.

### Returning to previous pages

Back and Forward follow the main window’s visits. Opening a new destination after Back replaces the forward path. Save or discard outstanding edits before using the arrows. Opening an existing terminal tab from history does not submit instructions.

### Session panel and user panel
- Session panel, only while a session is open: "Listening" in green (or "Paused", "Recording") with the clock, the page it belongs to, and two icon buttons: Pause or Resume, End. Same place and size as a call panel.
- User panel: round picture with a status mark (the GitHub picture with initials as a fallback, or a computer on a neutral circle when no account is connected), the name ("This PC", or the account of the workspace) and the status line ("Ready when you are", "Commit Bird is working"), then icon buttons: Meeting focus, Floating widget, Settings.

### GitHub pictures

Use `kit::avatar(login, size).github()` only for GitHub identities. Keep the picture inside the existing circle and leave the status dot outside it. The cache in [avatars.rs](../crates/app/src/avatars.rs) shares requests across views by lowercase login and runs up to four downloads at once. It retries failed lookups on demand after five minutes. Startup keeps the newest 512 cached pictures.

For an offline screenshot, point `COMMIT_BIRD_DATA_DIR` at an isolated folder containing `github-avatars/gh-alice.png` and `github-avatars/gh-acme-tools.png`, then use `--shot S20`. Missing or invalid fixtures show initials. Test and screenshot runs with a custom data folder never fetch pictures from GitHub.

### Header
Icon and title of the page, a thin divider, one muted line that says what the page is for, then the tools of the page at the right as icon buttons (text buttons only for the main action).

### Settings
A full window view over everything: a navigation column at the left (grouped, with a search field), one section at a time at the right, at most 660 px wide, and a round close button with "Esc". Sections: AI agent, Transcription, Meeting and overlay, Shortcuts, Overlay shortcuts, Stealth, Desktop, then GitHub, Members, Code and reviews. Esc and the close button go back to the page that was open. With edits, a bar slides in at the bottom: "You have unsaved changes", Reset, Save settings. While a session is open the bar says why saving waits, and the session panel with Pause and End is below the navigation. The bar is as wide as the form. "Reset" fills the form again with what is stored. A saved key is drawn as dots with the tag "Stored", the field itself stays empty. A shortcut field has a pencil, and a button for the default keys where they differ. An empty field in Code and reviews clears the stored value; the app never installs a CLI, it shows the command as text.

A shortcut is recorded, not typed (`kit::shortcut_field`, `recorder.rs`): a click or Enter on its keys, then the new ones. Esc keeps the old ones, Backspace turns the shortcut off (not the one of stealth mode), and keys without Ctrl, Alt or Win are not taken. A small button brings the default back. Keys that another action has are named under the field at once. While it records, the system-wide shortcuts of the app are off and the ones in the window run nothing. They come back on every way out: keys taken, Esc, another field, section or page, a press beside it, the window closed or hidden, stealth, Meeting focus, a session, any other action. While a session runs nothing can be recorded. The keys that ended it count as held until they are up, so they run nothing either.

### Dialogs, menus, messages
- Text in a control is 1 px higher than the middle of its line box (`in_middle()`): the letters of Segoe UI sit low in it, and the icon beside them does not.
- A page has one filled main button. Others that start something are grey, and what deletes has red words on the grey.
- A dialog is centred over a dark scrim: title, one sentence, content, and a footer with the secondary action as text and the main action filled. Esc and a click on the scrim do the harmless thing. Publish, Invite, Take over, Create pull request, Post review and every destructive confirm use it. A dialog whose rows do their work at once (Add workspace) has one button at the right, "Done". A dialog whose list is read while it is open has its full height from the start, so its buttons do not move.
- A menu opens under its button: rows of 34 px, the destructive row in red and last. A second press on the button closes it, on the release.
- Messages appear above the composer at the bottom centre, one at a time, with an icon for information or error and the link if there is one.

## Floating overlay

[Glance, Cue strip and Sidecar](../../docs/commit-bird-overlay.md) share the same floating window and follow the desktop theme. The layout changes immediately from the overlay menu or the Meeting and overlay settings. The window resizes around its top centre, including when collapsed. The main Meeting layout stays independent.

## Pages

| Page | Follows | What it has |
|---|---|---|
| Meeting | a text channel | The header switches between Conversation (default), Live split and Speaker focus. The app remembers the choice. Live split uses two panes when at least 850 px are available, otherwise it offers tabs. Speaker focus enlarges the latest answer and collapses earlier turns. The active header waveform shares the listening meter. Suggested follow-ups fill an empty composer. The empty page shows the Commit Bird, a waveform, Start listening with its shortcut, and an audio source selector for the current meeting. While listening with motion enabled, the waveform follows mixed audio volume. The bars rise by up to 18% and settle back to their resting heights in silence. Suggested questions in the header fill the composer. The sidebar has the timer, pause, resume and end controls. Setup errors offer a route to Settings. The composer supports screenshots, screen context and mode selection. Ask AI becomes primary when a question is ready. Messages show You and Commit Bird, mode changes, streaming replies, copy controls and Improve. The latest completed answer offers Shorten, Restore and Save. Cancel a rewrite with Stop shortening. Save and Copy use the version on screen. New chat is in the header. |
| Transcript | a channel that is read only | What was heard as messages in paragraphs, the newest above the foot, under a block that says when it began. The time stands in the margin when the minute changes, without AM or PM, which the first message has. It follows new speech unless scrolled up. The header offers Copy. Before speech arrives, Commit Bird shows the session state and next step. During capture, the volume meter moves to the footer when words appear |
| Saved meetings | a forum channel | Saved answers in the header opens local bookmarks with Read, Copy and Remove controls. Bookmarks stay out of meeting searches and archive prompts. Cards show the meeting date, title, preview, duration and available notes or transcript. The field at the foot names the meetings it asks. A meeting opens as a post: notes, one row for its tickets (new ones ask for the project in a dialog), transcript, the question as the composer. Export and Copy in the header, the rest in a menu |
| Context library | attachments | The notes in a field that grows, files as rows with a sign for their kind, size and state. Files are read in the background, one after another: a row shows each, and it can be left out meanwhile. The whole page takes files that are dropped on it |
| Modes | the roles editor | List at the left, editor at the right, the unsaved bar at the bottom. Own modes are deleted from the menu in the head, after a question |
| Board | a forum in columns | Four columns on the sidebar colour, cards on the raised colour with tags, owner picture, number; move and approve on hover and by keyboard; the selection bar for Publish; people column |
| Ticket | a forum post with its details at the right | Text and acceptance at the left; status, approval, project, repositories, owner, meeting at the right; the action bar at the bottom with the one next step |
| Projects | the integrations page | A card per project, rows of repositories with state and role, board repository, Add from GitHub as a dialog |
| Code | a channel with threads as tabs | A tab per terminal, shell and CLI choice, Create a plan or Start working, the terminal, branch state and changed files in the right column |
| Pull requests | a forum list, and a post with its files | The filtered list groups failed checks and requested changes under Needs attention. Each row shows review and check results. The detail view includes files, diff, checks and Auto-review |
| Members | the members page of a server | People in role groups, pending invitations, Invite |

## Automation
Commands and `state.json` keep working as before. New controls have a `probe`, so the checks never use fixed coordinates.
