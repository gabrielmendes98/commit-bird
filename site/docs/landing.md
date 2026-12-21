# The landing page

[Kite in flight](kite-flight.md) documents the Bank animation, gold palette and responsive layout.

**Route:** `/`. **Rules it follows:** [../README.md](../README.md).

## Purpose

- **Who it is for:** someone who sits in calls on a Windows PC or a Mac and wants answers and notes from them.
- **Its one job:** get that person to the app (the main button).
- **What it leads with:** meetings. Interview modes appear by name in the list of modes and nowhere else.

## Layout

One column of sections, each inside a 1200 px wide column. Gold accents on deep plum frame the Dark theme of the Windows app.

```
┌ ▣ Meeting Copilot    What you get · One meeting · Outcomes · …    GitHub ┐
│ HERO                                                                     │
│  Headline in two lines                                                   │
│  One sentence                          [main button]  See one meeting ↓  │
│                         Windows and macOS · your own key · no app account │
│  Spotlight    Shared checkout slide and Marcus’s question                │
│               Ctrl + Enter → Kite → answer                              │
│               Playback controls                                         │
├ WHAT YOU GET                                                             │
│  Gallery     Glance · Meeting · Briefing · Follow-up                     │
│              Try moving, dimming or hiding the overlay                   │
│  Close-up    Briefing · Action board · Follow-up                         │
│              Explore saved meetings, transcripts and modes               │
├ GOLD THREAD  Question, gold waveform and answer                         │
├ ONE MEETING, START TO FINISH  (stays on screen while the page scrolls)   │
│  ●────────●──────────────●──────────────────────────────●  the clock     │
│  07:42, the keys, what happens       │  the call, and the overlay over it │
│  (or, without motion, four columns under the ruler)                      │
├ BRIEFING     The launch question and its two follow-ups                  │
├ OUTCOMES     Follow one decision from transcript to draft email          │
├ WORKSPACES   Switch between teams and add a GitHub organization          │
├ CODE         Open a project or a board ticket and try a pair review      │
├ DOWNLOAD     Windows · Other platforms · Guided setup                    │
├ SET UP YOUR FIRST MEETING                                                │
├ WHAT GOES WHERE: your computer  ⇄  the provider you choose               │
├ CLOSING BAND: headline + [main button]      │  still Kite illustration   │
└ FOOTER: the name · on this page · get it · what it needs · small print   ┘
```

## Sections

### Header

- The app icon and name, linking to the top of the page.
- From 1024 px, the header links to seven sections and GitHub. On smaller screens it keeps the brand and GitHub link.
- A "Skip to content" link is the first tab stop.

### Hero

- The two-line headline sits over a sentence on the left and the main button, meeting link and three facts on the right. The facts cover Windows and macOS, using your own API key and getting started without a Meeting Copilot account. Below 1024 px everything stacks.
- **Spotlight** shows a checkout slide shared during the weekly product sync. Marcus asks what remains before launch. The slide dims, the caption rises and the Kite banks from the Ask shortcut to a compact answer. Elena will check the terms with Legal and Daniel will send help article drafts by Friday.
- On a phone the speaker sits above the question, the answer takes the width of the slide and secondary call controls give way to the shortcut.
- See [Kite in flight](kite-flight.md) for the timing, replay controls and static fallback.

### What you get

**Gallery** starts with the Glance overlay. Select Meeting, Briefing or Follow-up to see the corresponding window. Click the screenshot or press Space on its zoom control to focus on a detail. The zoom setting carries across the four views. Phones show the same excerpt as readable text when zoomed.

**Close-up** opens on a draft email. Briefing brings the decisions and next steps into focus. Action board shows tasks with their owners and due dates. On phones the three choices sit above the selected detail.

Both examples use [Windows captures](../README.md#screenshots-of-the-app) and native radio buttons. Expand the row below each example to try the overlay controls or explore the workspace.

| Item                                                                  | Shown by                                                                                                                                                                                                         |
| --------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| The overlay stays on top of any app; keys move it, dim it and hide it | One overlay over a drawn page of notes. Beside it, each of the three things has the keys that do it in the app and a choice the reader can make on the page: Left, Middle, Right; 100%, 60%, 30%; Shown, Hidden. |
| Meetings saved locally, with notes, search and Markdown export        | The Saved meetings page of the app.                                                                                                                                                                              |
| A live transcript of the call                                         | The Transcript page of the app.                                                                                                                                                                                  |
| The built-in modes, your own modes, and your documents                | The Modes page of the app. The count comes from `modes.json`.                                                                                                                                                    |

- **The page of notes is words, not bars:** it and the overlay's answer are from the mock's meeting (launch on March 14, iOS blocked, look again on Monday), with a small chart. The overlay starts clear of every word at every width (the gate checks it). From 1280 px its last row ends beside the overlay, so Left and Middle move it over that row and dimming shows what it does.
- **The overlay controls use radio buttons.** The stylesheet moves, dims or hides the overlay based on the checked option (`:has()`). Each group takes one tab stop. Reduced motion makes the change instant. Browsers without `:has()` show the initial overlay. Under 1024 px the overlay comes before the choices, so both are in view.
- On screens at least 1280 px wide, three tabs share one frame. Each has a title and sentence. A gold line marks the active tab. The tour opens on Saved meetings. The tabs are native radio buttons with arrow-key navigation and work without JavaScript.
- Below 1280 px, the three examples stack. Each shows a [pane from the same Windows capture](../README.md#screenshots-of-the-app) at its native scale. Pan horizontally to see the rest on a narrow screen.

### Gold Thread

A full-width transition connects the product tour to the example meeting. Marcus asks who is checking guest addresses. The Ask shortcut sits in a gold waveform and the reply identifies Sofia and her two-day estimate.

### One meeting, start to finish

The page's signature. The overlay shows a session clock; this section tells one example meeting along it.

- **The clock line** is a ruler of 42 minutes. Its four marks sit where their times fall, so the gaps are true.
- **Each stop** shows its time, the keys that cause it (from `shortcuts.json`), one or two sentences, and the overlay in that state. In the static layout it also shows, small, what the stop draws on or leaves behind (`MeetingStopArt`): a line of the call, the chart in its box, the saved meeting. In the scroll-driven layout the scene shows the same things large.
- **Two layouts over the same markup.**
    - **Static:** four columns under the ruler, with a line from each mark to its column. This is the whole section, complete, on phones and tablets, on short screens, with reduced motion, and in browsers without scroll-driven animation.
    - **Scroll-driven** (at least 1024 px wide and 760 px tall, motion allowed, `animation-timeline` supported): the section is a little over three screens tall and its frame stays on screen while the page scrolls through it. One large clock runs on the left as the page scrolls and holds at each stop (during the first it runs on a little, while two people talk); a playhead runs along the ruler with it and the marks fill as it passes. The words of a stop leave before the clock runs on and the next arrive as it stops, so no time stands over another stop's words. One stop at a time is shown: its words under the clock, and on the right a drawn call with the overlay lying over its lower edge.
- **The scene** behind the overlay is scenery, hidden from screen readers: the call's tiles, its captions (two lines during the first stop, the second of which is the one the 07:42 answer quotes, then the question), the tile of whoever speaks lit, a shared slide with the chart the answer reads, the box dragged around everything that answer reads, and at the end the Saved meetings pane with the Weekly product sync card marked. Between two answers the overlay is there, listening, as it is in the app, someone speaks while the clock runs, and a line under the clock says that the session goes on. On a short screen the slide drops its weeks and then its title, so that it fits its window (the gate checks 1440 by 900, 1280 by 800 and 1024 by 768). Everything the section says is in the stops.
- **Order within a stop:** the stop arrives, the keys go down, and then the overlay answers, word by word as the page scrolls. At 19:05 the box is drawn before the answer appears. At 42:10 the keys go down, the overlay says that the recording stopped, the call steps back, Saved meetings opens over it and the first card is marked.
- **No JavaScript.** The timing is CSS written by `MeetingClock.tsx` from `src/content/meeting.ts`, so the page and the data cannot drift.

| Time  | Keys                 | What happens                                                       | Overlay                    | Drawn small            |
| ----- | -------------------- | ------------------------------------------------------------------ | -------------------------- | ---------------------- |
| 00:00 | Start or end session | You start a session and it listens                                 | Recording                  | What Priya says        |
| 07:42 | Ask                  | Someone asks, and you ask about the conversation                   | Answer from the transcript | What Marcus said       |
| 19:05 | Region screenshot    | You drag a box around part of the screen                           | Answer from the screenshot | The chart in its box   |
| 42:10 | Start or end session | You end the session; the transcript is saved and notes are written | Ready                      | The meeting in History |

### Briefing

After the timeline reaches 42:10, the closing illustration revisits the launch question. A saved briefing takes the place of the answer and identifies Elena and Daniel’s follow-ups. The sheet stacks below the speaker on narrow displays.

### Outcomes

The **Decision trail** follows a separate checkout review. Choose Rollout, Rollback or Alerts to see the corresponding words in the transcript, the saved decision or task, and the matching sentence in the follow-up email. The gold highlight moves to the selected sentence. On smaller screens the excerpts reflow as text.

### GitHub workspaces

The [Switcher example](github-workspaces.md) follows the checkout alert task into Amber’s board. Choose Tide to see a different team’s work, or open **Add workspace** to try the organization picker. All identities and boards are fictional. With JavaScript off, the section shows the Amber board and a caption.

### From conversation to code

**Flight path** opens on a local folder with no ticket. The other path follows Amber’s checkout alert ticket from the meeting recap. **Studio** shows the change in the current folder or a separate Git worktree. Selecting Claude Code or Codex changes the author.

**Pair review** opens the ticket example, even when entered from the local folder. The other tool spots a repeated alert in the committed change. A visitor can swap roles, send the finding back, review the fix and preview a draft pull request. Each action is simulated. Replay, keyboard navigation and reduced motion never require a sign-in.

### Download

**Get the app** opens the dark panel with the gold Kite tile. The primary action downloads the [Windows file](../README.md#downloads). **Other platforms** switches to the champagne panel with Windows and macOS side by side, stacked on a phone. **View build steps** shows the Mac instructions and links to the main branch.

The [setup guide](../src/components/Download.tsx) opens when a visitor requests the Windows file. Its middle step matches the file type. The first launch step links to Spotlight and the meeting setup section. Visitors can open the guide directly or retry the download.

### Set up your first meeting

A real sequence, so it is numbered: get the app, paste your API key, start a session. Each step shows the thing itself in a frame of one height, with the number of the step before its title, one or two sentences, and one last line under a rule (where the steps are, where the key is kept, the keys that ask) that is level with its neighbours:

1. a terminal window with the build commands from `build.json` or, when a release is configured, its package type. Both versions link to Windows and macOS instructions.
2. the AI agent card of the Settings page of the app, drawn with the app's own heading, labels, choice and placeholder (`key-field.json`, checked against `workspace.rs`);
3. the keys that start a session, as key caps, and the overlay as it looks from then on.

Three columns from 1024 px; on a tablet one step to a row, the thing beside its words; on a phone one under the other.

### What goes where

A diagram of two boxes and what crosses between them.

- **Stays on your computer:** transcripts and notes, your documents and modes, your settings, and your API key (in Windows Credential Manager, or encrypted on a Mac).
- **Goes to the AI provider you choose**, in the same box under a rule, because it starts there: short clips of the audio of the call, your question with the transcript and the documents the mode uses, a screenshot only when you ask about your screen, and the transcript when a session ends (the app writes the notes with it, `archive_session` in `controller.rs`).
- **The AI provider you choose**, a box of the same two halves across the gap, tinted with the signal colour: who it can be (OpenAI for answers, notes and the transcript; Groq for the transcript only; Cursor for answers and notes, on a Mac only), and under a rule what it sends back for each thing: the words that were said, an answer, an answer about the picture, meeting notes. Both lists stand on one row pitch. From 768 px one pair of arrows crosses the gap, out in the signal colour and back in grey. On a phone what comes back is a second line under each thing, and the provider is a box of its own at the end.
- The note beside the heading explains where meeting data goes. A separate paragraph describes GitHub CLI sign-in for optional Windows workspaces.

### Closing band

The closing band pairs a still Kite and a gold waveform on plum with the main button. The wave rises slightly as it scrolls into view in browsers that support scroll-driven animation. The session shortcut appears as text below the button, with the Mac modifier on a separate line.

### Footer

- The name and one line on what it is.
- **On this page** links to the seven sections. **Get it** includes the build links and GitHub. **For meetings** lists Windows or macOS, an OpenAI or Groq transcription key and a call.
- The small print covers consent and identifies the meetings, workspaces and code changes as fictional examples.

## Two systems

The page offers the Windows app and the macOS app. They share their default shortcuts, modes and History buttons (`check-facts` holds both to it). Where they differ the page says both: the build steps, where the key is kept, and Cursor, which only the Mac app can use. The key caps are the Windows ones; beside the hero's keys, the overlay's keys, the meeting and the closing band a line gives the Mac keys (Cmd for Ctrl, Option for Alt). The pictures are of the Windows app, and the small print says so.

## Behaviour

- **Widths:** checked at 375, 768, 1280 and 1440 px. No horizontal scroll at any of them.
- **Phone:** one column. The overlay drops its key row and toolbar. The clock line is hidden and the four stops stack, each with its time. Stills keep their shape and scale down.
- Each scene plays once on entry. The 720 ms Kite flight works at all widths. Gold strands ripple continuously beside the headline and in the transition. Reduced motion keeps the page still.
- **Keyboard:** every link shows a visible focus ring. Nothing inside an overlay example is a tab stop.
- **Head:** `width=device-width`, the title and description from the catalog, the app icon as favicon. No canonical address until a domain exists.

## API calls

None.

## Out of scope

- Pricing, a privacy page and a terms page (no content exists).
- Linux and iOS: there is no app for them in this repository.
- Stealth mode, screen-share protection and auto-answer (see Copy in the README).
- Video, photographs and 3D. Generated imagery is to come later, as a step of its own.
