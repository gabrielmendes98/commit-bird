# Active meeting layouts for Commit Bird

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

These wider Windows examples use the same synthetic meeting. For the current colors use the [desktop theme](../rust/crates/app/src/theme.rs).

### Conversation (default)

![Conversation with a chronological thread and Commit Bird responses](active-meeting-layouts/conversation.png)

### Live split

![Live transcript on the left and response on the right](active-meeting-layouts/live-split.png)

### Speaker focus

![Latest answer in large type with earlier conversation collapsed](active-meeting-layouts/speaker-focus.png)


## Verify layout changes

Switch layouts while typing, while an answer streams and after scrolling away from live text. Keep the draft, transcript position, capture session and active reply. Test the compact split at 940 × 620, a long code sample, keyboard focus and both palettes. Restart to verify persistence. See [Windows regression checks](../rust/TESTING.md#windows-regression-suite).
