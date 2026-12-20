# Active meeting layouts for Meeting Copilot

**Decision** — Conversation is the default. Live split and Speaker focus are optional views of the same meeting. Keep the Kite identity, gray Dark theme, and existing Listen first entry screen. Support Original and White through the same theme tokens.

**Handoff** — For the agent working on the Rust meeting window. Based on `rust-app` at `eaad025`, which includes Kite and Codex. This plan covers the main Meeting page. The separate floating overlay, provider behavior, audio pipeline and saved meeting format stay unchanged.

## Implemented in the Rust app

Choose a layout from the Meeting header once listening starts or a question appears. Conversation is the initial default. The app saves later choices in the desktop preferences. All three layouts share the same question field, conversation, transcript and capture session.

| Native screenshot | What to check |
| --- | --- |
| [Conversation](active-meeting-layouts/native-conversation.png) | Kite responses, turn separators, suggested questions and the live header waveform |
| [Live split](active-meeting-layouts/native-live-split.png) | Independently scrolling transcript and conversation at 1280 × 800 |
| [Speaker focus](active-meeting-layouts/native-speaker-focus.png) | Latest turn, centered short answers and expandable earlier conversation |
| [Compact Live split](active-meeting-layouts/native-compact-split.png) | Conversation and Transcript tabs at 940 × 620 |

The screenshots use synthetic data. Reproduce them with the Rust app's `--shot` option using `CONVERSATION`, `LIVE-SPLIT` or `SPEAKER` and `--out <file.png>`. Add `--size 940x620` for the compact view. Use `SPEAKER-CODE` to inspect a long answer with code.

### Reply actions

- **Shorten** sends only the answer text to the selected assistant. The [floating overlay](kite-overlay.md) shows the same version as Meeting. The app keeps the original for future questions. Stop, errors, empty results and rewrites that are no shorter leave the original intact. **Restore** switches back without calling the provider.
- **Save** keeps the displayed version. **Saved** removes that bookmark. Both versions can be saved independently. **Saved meetings → Saved answers** lists local copies newest first, with controls to read, copy and remove them. This works without audio capture.
- [Reply controller](../rust/crates/app/src/controller/replies.rs) and [local storage](../rust/crates/core/src/saved_answers.rs) handle these actions separately from the transcript and recorded meeting archive.

## Approved layout references

These screenshots show the approved Dark theme concepts with the same sample meeting. Follow the spacing, reading order and hierarchy. Use the shared controls below for production actions and real transcript data for speaker labels.

### Conversation (default)

![Conversation with a chronological thread and Kite responses](active-meeting-layouts/conversation.png)

### Live split

![Live transcript on the left and response on the right](active-meeting-layouts/live-split.png)

### Speaker focus

![Latest answer in large type with earlier conversation collapsed](active-meeting-layouts/speaker-focus.png)

## Coordinate before editing

1. Compare this plan with the other meeting-window work. Identify who owns the header, central content, composer and session controls. If their branch changes the window shell, land that work first or agree on one shared insertion point for the layout picker and content.
2. Keep a single owner for the draft, pending question, current answer, transcript, audio source and session lifecycle. Route new meeting actions from the other plan through the same controls in all three layouts. Never fork the window or start a second capture, transcription subscription or assistant request.
3. Keep the layout independent of the assistant mode, AI provider, app theme and existing Meeting focus feature. Speaker focus changes how an answer is displayed. It must never toggle Meeting focus, hide other pages or affect shortcuts.

The layout names and default are approved. The picker location, persistence and compact behavior below are proposed implementation choices. Reconcile them with the other agent's plan before changing shared files.

## Shared screen

Keep the existing workspace rail, navigation and sidebar timer with pause, resume and end controls. The header retains the meeting title, actual audio source, edit mode and New chat. Add one keyboard-accessible **Layout** menu beside the header actions. Show the selected name or a labeled icon at compact widths. Mark the current selection and support Escape and focus return.

Keep one composer below the content with screenshot actions, draft, screen context, mode, Ask AI and Stop. Suggested questions may fill the draft but must never submit it. Reuse existing Copy and Improve actions and their eligibility rules. Shorten and Save are available on the latest completed reply in all three layouts. The shared actions use the same display state across layout changes. Suggested follow-ups remain fixed prompts.

Use the existing Kite asset for Copilot, a restrained gold accent for primary actions, green for listening and established warning/error colors. Use real timestamps only when available. Retain reduced-motion behavior. If a small waveform is added to the active header, reuse the existing mixed audio level and stop repainting when paused, hidden or motion is reduced.

## Three views

| Layout | Main content | Interaction |
| --- | --- | --- |
| **Conversation** | Full-width chronological thread. Group each question with its answer. Use a compact You marker, Kite beside Copilot, readable line lengths and quiet separators. | Preserve selection, Markdown, code blocks, copy controls, pending rows and scroll position. Keep the newest answer actions close to the response. |
| **Live split** | Transcript on the left, conversation on the right. Start around 40/60 of the available content width. Keep a single composer below both. | Scroll each pane independently. Follow new speech only when already at the bottom. Show a way to return to live text. Use actual transcript paragraphs and time marks. Never invent speaker names. |
| **Speaker focus** | Center the latest question in muted text above a larger, easy-to-read answer with a small Kite mark. Collapse prior turns under **Earlier conversation**. | Expand history without losing the current turn. Preserve full answer text, formatting and code. Long answers scroll from their beginning. Do not summarize, highlight guessed facts or re-prompt the assistant. |

### State transitions

| Situation | Expected result |
| --- | --- |
| No session and no turns | Show Listen first unchanged, including the source picker, hotkey, setup guidance and composer. |
| Listening before the first question | Keep the volume-reactive Kite in Conversation and Speaker focus. In Live split, show the transcript alongside a compact listening prompt. Show the picker once a session is open or a conversation exists. |
| Question before capture | Allow all layouts. Live split explains that listening has not started. Choosing a view never starts capture. |
| Pending, streaming or completed response | Display the same turn in every layout. Codex may return one complete answer. OpenAI may stream. Switching must preserve Stop, avoid duplicate prompts and never show an old answer under a new question. |
| Paused, clip recording or no speech | Keep existing text readable. Distinguish paused capture, waiting for speech and clip transcription after pause or stop. Keep existing retry and settings paths for errors. |
| New chat or end meeting | Follow the current session and archive rules. Clear layout-only history expansion for the next conversation. Return to Listen first when no session or messages remain. |

At narrow widths, replace side-by-side panes with **Conversation / Transcript** tabs within Live split. Choose the breakpoint from the measured content area after the sidebar. Keep the composer and active session controls reachable. Resizing must preserve the selected layout and each pane's reading position.

## Implementation sequence

All paths below are relative to [rust/](../rust/).

1. **State and picker** — Add a typed layout preference with Conversation as the fallback for missing or unknown values. Keep transient state such as expanded history and compact pane selection in [PageState](../rust/crates/app/src/ui/home/mod.rs). For persistence, follow the existing appearance preference through [WorkbenchSettings](../rust/crates/core/src/workbench/settings.rs) and [workbench saves](../rust/crates/app/src/workbench.rs). Preserve unrelated settings and avoid overwriting a newer selection from a stale Settings form. Save only the layout choice, never meeting text.
2. **Shared shell and Conversation** — In [meeting.rs](../rust/crates/app/src/ui/home/meeting.rs), keep a single header, error banner, content slot and composer. Branch only inside the content slot. Reuse [chat.rs](../rust/crates/app/src/ui/home/chat.rs) and its existing pending and completed message handling. Verify this default before adding the other views.
3. **Live split** — Use the existing `PageState.conversation` and `PageState.heard` entities. Extract reusable empty and recording status text from [transcript.rs](../rust/crates/app/src/ui/home/transcript.rs) where appropriate. Avoid mounting the same entity twice. Check width-dependent row measurements after every resize and switch, including visits to the standalone Transcript page.
4. **Speaker focus** — Derive the current turn and history from the same rows used by Conversation. Keep pending questions, screenshots, cancellation and errors consistent. Reuse answer rendering and existing actions. Preserve access to earlier messages without duplicating the latest answer.
5. **Integration** — Use [theme.rs](../rust/crates/app/src/theme.rs) and [assets.rs](../rust/crates/app/src/assets.rs). Add deterministic fixtures in [shots.rs](../rust/crates/app/src/shots.rs), layout probes in the home automation state, and update [UI.md](../rust/docs/UI.md). Keep each step reviewable in a separate commit.

## Acceptance checks

- [ ] Fresh and legacy installs open in Conversation. Selecting either alternative, restarting and saving an unrelated setting preserve the selected layout if persistence is adopted.
- [ ] Type a draft, change screen context and mode, switch through every view and return. Text, selection, context, mode, timer and source remain intact. No extra capture or provider call occurs.
- [ ] Switch during a streaming answer and a delayed Codex reply. Verify one question and one answer, working cancellation, error recovery and no duplicate history.
- [ ] Scroll up in the transcript while new speech arrives. The conversation stays put. Return to live text, resize and visit the standalone Transcript page.
- [ ] Check long Markdown, wide code, Unicode, screenshots, earlier turns, no speech, clip mode, pause/resume, New chat and end meeting. Verify focus order, accessible menu labels, Escape and reduced motion.
- [ ] Review all three layouts in Dark at 1280 × 800 and 940 × 620. Check White and Original for contrast. Capture comparable screenshots using the same synthetic meeting.
- [ ] From `rust/`, run `cargo test --locked --workspace` and `cargo build --locked --workspace`. Extend [the home checks](../rust/e2e/hidden_desktop_home.py) and [the Codex checks](../rust/e2e/hidden_desktop_codex.py) with isolated fixtures. Prefer synthetic audio and a fake CLI. Flag any live device or account checks separately.

**Return for review** with the three screenshots, compact Live split, test results, and any deviations agreed with the meeting-window agent. Include the branch and commit IDs so the work can be integrated without overwriting parallel changes.
