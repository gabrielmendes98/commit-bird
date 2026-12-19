# The main window

The main window follows the layout, density and colours of Discord's desktop app (dark theme). It takes nothing else from it: no name, logo, mascot, artwork, sound or font. Icons are Lucide (ISC licence, shipped with gpui-kit) or drawn in code, the font is Segoe UI, and all texts are our own.

The floating overlay is not part of this. It looks and behaves exactly as before, in every state.

## Rules

- The meeting comes first. Whatever page is open, a running session is visible at the bottom of the sidebar, and it can be paused and ended there.
- Meeting focus hides every workspace: the rail shows only Home, WORK pages close, their messages wait. Nothing on the Home pages moves when listening starts.
- Nothing that worked before is dropped. Every action of the old pages has a place in the new ones, with its shortcut shown.
- One theme file (`theme.rs`) holds every colour, radius, size and text style of the window. Pages never write a colour. The overlay has its own names (`o_*`) and its own copies of anything it shares, so a change here cannot reach it.
- State is never told by colour alone: a word, a shape or an icon goes with it.
- Every control has hover, pressed, focused (visible ring for the keyboard), disabled and, where it runs, busy states. Icon-only buttons have a tooltip with the name and the shortcut.
- Texts are short and say what happens. No em dashes, no decorative capital labels outside the category headers of the sidebar, no gradients, no glow.

## Tokens

Measured on public screens of the current app (dark theme). All sizes are logical pixels.

| Surface | Colour |
|---|---|
| Title bar, rail, sidebar, settings navigation | #121214 |
| Page, header, people column | #1a1a1e |
| User panel, composer, settings content | #202024 |
| Card, dialog, embed | #242429 |
| Menu, tooltip | #28282d |
| Unsaved bar, message, toast | #2c2d32 |
| Input | black at 12% over its surface |
| Rail button | #1d1d1f |
| Secondary button | #2a2a2e on the page and in settings; `.raised()` on a dialog, card, bar or banner: white at 6.65% over the surface, within one level of #323237 on a dialog |
| Scrim | black at 72% |

| State or line | Colour |
|---|---|
| Hover row | #97979f at 12% |
| Hover in a menu | #97979f at 16% |
| Selected row | #97979f at 20% |
| Divider | #97979f at 12% |
| Border of a control, dialog or embed | #97979f at 20% |
| Border of a panel | #97979f at 4% |
| Focus ring | #6aa8f4, the edge of a focused input #5865f2 |
| Scrollbar thumb | #666770 |

| Text | Colour |
|---|---|
| Strong: titles, selected, unread | #fbfbfb |
| Normal | #efeff1 |
| Help and navigation | #abacb2 |
| Names in a list that is all there is to read: the pages of the settings, changed files | #c4c4cb |
| Muted, time, rows that are not selected | #96979e |
| Placeholder | #8f9097 |
| Link | #4d96ee |
| Button that looks like a link | #8ca0fd |

| Accent | Colour |
|---|---|
| Brand: main button, switch on, checked | #5865f2, hover #4452bb, pressed #3a48a3, disabled #3e458d with the text at 50% |
| Green: running, saved | text #5eb479, dot #3d9e60, Save button #008545, hover #006c37 |
| Yellow: needs a look | #fdb833, text #ea9800 |
| Red: danger and counts | fill #d22d39, text and icons #f87e7a |
| Offline, off | #9d9ea5 |
| Code | block on the panel colour, code in a line on the card colour, border as on cards; the overlay keeps its own |

Sizes: rows 32 high with a step of 33 and 8 px at the sides, radius 8. Rail button 44, radius 12, pill 4 wide with round right corners and 40, 20 or 8 high. Buttons 32 (small) and 40, radius 8. Inputs 40, radius 8. Switch 48 x 24 with a plain round of 16; off, its track is a grey lighter than the surface. The edge of a switch, checkbox or radio that is off is #7f808a, 3:1 on every surface. Dialog 480 wide, 24 of padding, radius 12, two footer buttons of equal width. Settings content 660 wide. Message: picture 40 at 16 from the edge, text at 72, 16/22. People row 42, picture 32. Table row 61. Unsaved bar 54. Badge 16, round. Radii 4, 8, 12, 16. Spacing 4, 6, 8, 12, 16, 20, 24, 32, 40.

Type: Segoe UI. 24/30 and 20/24 semibold for titles, 16/20 semibold for section titles and names, 16/22 for messages and rows, 14/18 for help text, navigation and buttons, 12/16 for time, tags and category headers. Code: Consolas 14/18.

Weights: 400 and 600 only. Segoe UI has no 500; it is drawn as Semibold and looks too heavy. The theme has one name per role, and a test refuses a raw weight or colour in `ui/`:

| Token | Weight | For |
|---|---|---|
| `WEIGHT_TEXT` | 400 | messages, help, the line in the header, times, category names |
| `WEIGHT_ROW` | 400 | rows of the sidebar, of lists and of menus, selected or not: only the colour changes |
| `WEIGHT_ATTENTION` | 600 | a row that is unread or waits for the person, a warning inside a text |
| `WEIGHT_NAME` | 600 | names of pages, sections, cards, fields and people |
| `WEIGHT_BUTTON` | 600 | the word on a button |
| `WEIGHT_TAG` | 600 | tags and counts; tags on cards of the Board are regular, so that the title leads |

## Window

```
+------------------------------------------------------------------+
| title bar 32: centred mark and place name            _  []  X     |
+----+---------------+---------------------------------+-----------+
|rail| sidebar       | header 48: icon, title, topic, tools        |
| 76 | 250           +---------------------------------+-----------+
|    | header 48     | page                            | people    |
|    | categories    |                                 | 264, only |
|    | and rows      |                                 | where it  |
|    |               |                                 | helps     |
| +------------------+                                 |           |
| | session panel    | composer 56 or action bar       |           |
| | user panel 56    |                                 |           |
+-+------------------+---------------------------------+-----------+
```

- Default size 1280 x 800, minimum 940 x 620. Below 1100 the people column closes first.
- The sidebar keeps its own scroll. The session and user panels never scroll away: they are one floating box, 8 px from the edges, that covers the foot of the rail and of the sidebar.

### Rail
Home (our mark), a short separator, one button per workspace (Personal first), then Add workspace. A button is 44 px with 8 px between them: initials on a colour made from the name, the same one on every page and while it is open. The first one is the app icon as a whole tile. A pill at the left edge is long for the selected one, short for one with something waiting, medium on hover. A red count at the lower right is the number of tickets that need an approval. Tooltip at the right: the name and "Organization, as alice". While listening, Home carries a small live mark.

### Sidebar, Home
- Header: a button that looks like a search field, "Find a meeting", that opens Saved meetings with the cursor in its search.
- Rows: Meeting, Transcript, Saved meetings, Context library (count), Modes.
- Category "Recent meetings": the last saved meetings, newest first, with the date. A row opens that meeting. Empty: one muted line.

### Sidebar, workspace
- Header: the workspace name with a chevron that opens its menu: Invite people, Add project, Refresh, GitHub settings, and Remove workspace in red at the end behind a separator. Only what the role allows is enabled, with the reason in the tooltip.
- Category "Work": Board (open tickets), Pull requests, Projects.
- Category "Code": one row per open code session (ticket number and title, a running mark), with a plus button that opens the ticket choice. Empty: one muted line that says how a session starts.

### Session panel and user panel
- Session panel, only while a session is open: "Listening" in green (or "Paused", "Recording") with the clock, the page it belongs to, and two icon buttons: Pause or Resume, End. Same place and size as a call panel.
- User panel: round picture with a status mark (the initials of the GitHub account, or a computer on a neutral circle when there is none), the name ("This PC", or the account of the workspace) and the status line ("Ready when you are", "Copilot is working"), then icon buttons: Meeting focus, Floating widget, Settings.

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

## Pages

| Page | Follows | What it has |
|---|---|---|
| Meeting | a text channel | The conversation as messages: the question under "You", the answer under "Copilot", with its mode as a quiet word when that is another one than before. Copy on hover and by Tab, Copy and Improve always under the newest answer, a copy button on every code block. The streaming answer is the last message. Before a session a line under the header has Listen; problems of the setup (no audio) stand there, too. Without a key for the agent the composer says so and has Open settings in the place of Ask AI; the screen context switch and the mode picker come with the first word of a question. Listen is in the header then. A running session is controlled in the panel at the foot of the sidebar, on every page: timer, pause, end. Composer at the bottom: Ask from a screenshot, Full screenshot, text, screen context switch, mode picker, send or stop. Ask AI is the main button when there is something to ask. New chat in the header. Empty: a round icon, a title, one line and three questions that fill the field |
| Transcript | a channel that is read only | What was heard as messages in paragraphs, the newest above the foot, under a block that says when it began. The time stands in the margin when the minute changes, without AM or PM, which the first message has. It follows new speech unless scrolled up. Copy in the header, the state of the session in the bar at the foot |
| Saved meetings | a forum channel | Search and cards (title, two lines of the notes or the transcript, date, length). The field at the foot names the meetings it asks. A meeting opens as a post: notes, one row for its tickets (new ones ask for the project in a dialog), transcript, the question as the composer. Export and Copy in the header, the rest in a menu |
| Context library | attachments | The notes in a field that grows, files as rows with a sign for their kind, size and state. Files are read in the background, one after another: a row shows each, and it can be left out meanwhile. The whole page takes files that are dropped on it |
| Modes | the roles editor | List at the left, editor at the right, the unsaved bar at the bottom. Own modes are deleted from the menu in the head, after a question |
| Board | a forum in columns | Four columns on the sidebar colour, cards on the raised colour with tags, owner picture, number; move and approve on hover and by keyboard; the selection bar for Publish; people column |
| Ticket | a forum post with its details at the right | Text and acceptance at the left; status, approval, project, repositories, owner, meeting at the right; the action bar at the bottom with the one next step |
| Projects | the integrations page | A card per project, rows of repositories with state and role, board repository, Add from GitHub as a dialog |
| Code | a channel with threads as tabs | A tab per terminal, shell and CLI choice, Create a plan or Start working, the terminal, branch state and changed files in the right column |
| Pull requests | a forum list, and a post with its files | Filter, one row per pull request with the sign of its state, checks and review state; details: text, files, diff, checks, Auto-review |
| Members | the members page of a server | People in role groups, pending invitations, Invite |

## Automation
Commands and `state.json` keep working as before. New controls have a `probe`, so the checks never use fixed coordinates.
