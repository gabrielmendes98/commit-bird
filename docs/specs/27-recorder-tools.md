# 27 · Recorder tools

The observed recorder offered transcript search, translation and copy, an assistant composer with slash shortcuts and What did I miss? Its toolbar offered sharing and a summary link. The overflow included Markdown, audio, window arrangement, problem reporting, deletion and AI setup.

## Acceptance

- [x] **TOOLS-01** Search confirmed speech locally while new lines arrive. Clear the query to return to live. Copy the original transcript explicitly. Empty actions stay disabled.
- [x] **TOOLS-02** Offer opt-in live translation in a chosen language with a disclosure before sending speech to the configured assistant. Bound requests and ignore stale replies. Always preserve the source. Switching off or leaving the session stops further requests. Errors allow a retry.
- [x] **TOOLS-03** Answer typed meeting questions and a single-click catch-up using confirmed speech. Offer shortcuts through slash input. Keep answers separate from speech. Exclude screen content, private thoughts and other meetings.
- [ ] **TOOLS-04** Share by copying a summary, clean Markdown or a local reference to a saved meeting. Explain where it works. No publication, public URLs or implicit uploads. Offer audio and assistant settings, compact controls, and local diagnostics. Hand off destructive actions to the existing saved meeting flow.

## Verification

Inspect synthetic requests, including language changes and late responses. Test empty, partial, paused, edited, saved and unavailable-provider states. Inspect copied content for private markers. Resolve references only in the current local history. Real-provider quality and native clipboard checks are separate from simulated tests.

## Evidence

The [provider and privacy checks](recorder-evidence.md#current-validation) used signed-in Codex for translation, questions and catch-up. The [Windows regression](../../rust/e2e/hidden_desktop_recorder_tools.py) exercises delayed replies, retry, pause, private text, all three copy actions and reference lookup across restart. The clipboard in these checks is private to the fixture.

| ID | Owner | State | Commit or build | Environment | Result or blocker | Report |
| --- | --- | --- | --- | --- | --- | --- |
| TOOLS-01–04 | Codex | Provider and replay checks passed | 77e8dbc | Signed-in Codex on Windows and local assistant on macOS 26 | Translation, opt-out, owner, catch-up, copied speech, private data, Markdown and local reference lookup passed across the suites. Confirm paste into a native app during the device run. | [Recorder verification](recorder-evidence.md) |
