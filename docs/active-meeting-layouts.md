# Active meeting layouts for Commit Bird

**Decision** — Conversation is the default. Live split and Speaker focus are optional views of the same meeting. Keep the Commit Bird identity, gray Dark theme, and existing Listen first entry screen. Support Original and White through the same theme tokens.

## Implemented in the Rust app

Choose a layout from the Meeting header once listening starts or a question appears. Conversation is the initial default. The app saves later choices in the desktop preferences. All three layouts share the same question field, conversation, transcript and capture session.

| Native screenshot | What to check |
| --- | --- |
| [Conversation](active-meeting-layouts/native-conversation.png) | Commit Bird responses, turn separators, suggested questions and the live header waveform |
| [Live split](active-meeting-layouts/native-live-split.png) | Independently scrolling transcript and conversation at 1280 × 800 |
| [Speaker focus](active-meeting-layouts/native-speaker-focus.png) | Latest turn, centered short answers and expandable earlier conversation |
| [Compact Live split](active-meeting-layouts/native-compact-split.png) | Conversation and Transcript tabs at 940 × 620 |

The screenshots use synthetic data. Reproduce them with the Rust app's `--shot` option using `CONVERSATION`, `LIVE-SPLIT` or `SPEAKER` and `--out <file.png>`. Add `--size 940x620` for the compact view. Use `SPEAKER-CODE` to inspect a long answer with code.

### Reply actions

- **Shorten** sends only the answer text to the selected assistant. The [floating overlay](commit-bird-overlay.md) shows the same version as Meeting. The app keeps the original for future questions. Stop, errors, empty results and rewrites that are no shorter leave the original intact. **Restore** switches back without calling the provider.
- **Save** keeps the displayed version. **Saved** removes that bookmark. Both versions can be saved independently. **Saved meetings → Saved answers** lists local copies newest first, with controls to read, copy and remove them. This works without audio capture.
- [Reply controller](../rust/crates/app/src/controller/replies.rs) and [local storage](../rust/crates/core/src/saved_answers.rs) handle these actions separately from the transcript and recorded meeting archive.

## Wide layout references

These 1440 × 900 screenshots show the Windows app in Dark with the same sample meeting. The [original design studies](https://github.com/gabrielmendes98/meeting-copilot/tree/8b12ddf/docs/active-meeting-layouts) remain in the project history. Follow the spacing, reading order and hierarchy. Use the shared controls below for production actions and real transcript data for speaker labels.

### Conversation (default)

![Conversation with a chronological thread and Commit Bird responses](active-meeting-layouts/conversation.png)

### Live split

![Live transcript on the left and response on the right](active-meeting-layouts/live-split.png)

### Speaker focus

![Latest answer in large type with earlier conversation collapsed](active-meeting-layouts/speaker-focus.png)

## Shared screen

Keep the existing workspace rail, navigation and sidebar timer with pause, resume and end controls. The header retains the meeting title, actual audio source, edit mode and New chat. Add one keyboard-accessible **Layout** menu beside the header actions. Show the selected name or a labeled icon at compact widths. Mark the current selection and support Escape and focus return.

Keep one composer below the content with screenshot actions, draft, screen context, mode, Ask AI and Stop. Suggested questions may fill the draft but must never submit it. Reuse existing Copy and Improve actions and their eligibility rules. Shorten and Save are available on the latest completed reply in all three layouts. The shared actions use the same display state across layout changes. Suggested follow-ups remain fixed prompts.

Use the existing Commit Bird asset for Commit Bird, a restrained gold accent for primary actions, green for listening and established warning/error colors. Use real timestamps only when available. Retain reduced-motion behavior. Check the header waveform against the captured audio level. Stop repainting when paused, hidden or motion is reduced.

## Three views

| Layout | Main content | Interaction |
| --- | --- | --- |
| **Conversation** | Full-width chronological thread. Group each question with its answer. Use a compact You marker, the bird beside Commit Bird, readable line lengths and quiet separators. | Preserve selection, Markdown, code blocks, copy controls, pending rows and scroll position. Keep the newest answer actions close to the response. |
| **Live split** | Transcript on the left, conversation on the right. Start around 40/60 of the available content width. Keep a single composer below both. | Scroll each pane independently. Follow new speech only when already at the bottom. Show a way to return to live text. Use actual transcript paragraphs and time marks. Never invent speaker names. |
| **Speaker focus** | Center the latest question in muted text above a larger, easy-to-read answer with a small Commit Bird mark. Collapse prior turns under **Earlier conversation**. | Expand history without losing the current turn. Preserve full answer text, formatting and code. Long answers scroll from their beginning. Do not summarize, highlight guessed facts or re-prompt the assistant. |

### State transitions

| Situation | Expected result |
| --- | --- |
| No session and no turns | Show Listen first unchanged, including the source picker, hotkey, setup guidance and composer. |
| Listening before the first question | Keep the volume-reactive Commit Bird in Conversation and Speaker focus. In Live split, show the transcript alongside a compact listening prompt. Show the picker once a session is open or a conversation exists. |
| Question before capture | Allow all layouts. Live split explains that listening has not started. Choosing a view never starts capture. |
| Pending, streaming or completed response | Display the same turn in every layout. Codex may return one complete answer. OpenAI may stream. Switching must preserve Stop, avoid duplicate prompts and never show an old answer under a new question. |
| Paused, clip recording or no speech | Keep existing text readable. Distinguish paused capture, waiting for speech and clip transcription after pause or stop. Keep existing retry and settings paths for errors. |
| New chat or end meeting | Follow the current session and archive rules. Clear layout-only history expansion for the next conversation. Return to Listen first when no session or messages remain. |

At narrow widths, replace side-by-side panes with **Conversation / Transcript** tabs within Live split. Choose the breakpoint from the measured content area after the sidebar. Keep the composer and active session controls reachable. Resizing must preserve the selected layout and each pane's reading position.

## Acceptance checks

- [ ] Fresh and legacy installs open in Conversation. Selecting either alternative, restarting and saving an unrelated setting preserve the selected layout.
- [ ] Type a draft, change screen context and mode, switch through every view and return. Text, selection, context, mode, timer and source remain intact. No extra capture or provider call occurs.
- [ ] Switch during a streaming answer and a delayed Codex reply. Verify one question and one answer, working cancellation, error recovery and no duplicate history.
- [ ] Scroll up in the transcript while new speech arrives. The conversation stays put. Return to live text, resize and visit the standalone Transcript page.
- [ ] Check long Markdown, wide code, Unicode, screenshots, earlier turns, no speech, clip mode, pause/resume, New chat and end meeting. Verify focus order, accessible menu labels, Escape and reduced motion.
- [ ] Review all three layouts in Dark at 1280 × 800 and 940 × 620. Check White and Original for contrast. Capture comparable screenshots using the same synthetic meeting.
- [ ] From `rust/`, run `cargo test --locked --workspace` and `cargo build --locked --workspace`. Run [the home checks](../rust/e2e/hidden_desktop_home.py) and [the Codex checks](../rust/e2e/hidden_desktop_codex.py) with isolated fixtures. Prefer synthetic audio and a fake CLI. Flag any live device or account checks separately.
