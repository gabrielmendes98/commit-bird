# Parity with the Electron app

**The screenshots below record the original port.** The workspace now follows [the Rust UI guide](UI.md) and the floating window uses the [Kite overlay layouts](../../docs/kite-overlay.md). The former overlay images (S04, S05, S06, S12 and S13) are historical references. Use the native layout screenshots for visual review and `e2e/hidden_desktop.py` to check the Windows controls and shortcuts.

How each part of the original is reproduced, how it was checked, and where the port differs on purpose. "Verified" means a command ran and passed on 2026-11-28 on Windows 10 (19045).

## Current migration

See the [migration tracker](../../docs/rust-migration-plan.md) for the current builds, tests and remaining release gates. The Windows-only scope, provider omissions and screenshots below describe the original port. macOS now has native adapters for desktop services, display capture and audio, plus a SpeechAnalyzer helper and macOS permission controls. Cursor uses the official SDK bridge on demand on either platform. The legacy Electron app has since been removed; the parity replay fixtures under `rust/parity/` remain as regression tests.

## Checks that ran

| Check | Result |
| --- | --- |
| `cargo test --workspace` | 219 tests passed, including the parity replay (`crates/*/tests/parity_replay.rs`) of 1,184 recorded cases |
| `e2e/hidden_desktop.py` (hidden Windows desktop) | 31/31 checks passed |
| `main` at `d5c431d` (2026-11-27) | auto-answer, the improve-solution shortcut, the Sol speed tiers and the new prompts and templates are ported |
| Platform probes (`cargo run -p copilot-platform --example probe_*`) | 8/8 PASS: loopback 440 Hz peak 0.201, screen, hotkey, secrets, window (31 checks), single instance, autostart, tray |
| `cook/tools/flows.py` against the Docker mock | 40/40 checks passed |
| `cook/tools/e2e.py` (real hotkeys, audio played through the speakers) | session → 6.1 s 16 kHz chunks with `prompt` hint → streamed answer in the overlay → notes on end |
| Reference stills (`cook/refs` vs `cook/stills`) | 10 shots, luma similarity 98.6–99.7 %; critic scores in `cook/ROUNDS.md` |

## Map

| Original | Rust | Checked by |
| --- | --- | --- |
| `src/settings-config.ts`, `src/settings.ts` | `copilot-core::settings` | core tests, replay `validate_settings`, `normalize_shortcut`, `settings_store` |
| `src/providers/*`, `src/transcription/config.ts` | `copilot-core::config`, `copilot-ai::openai` | core/ai tests, replay `agent_config`, `transcription_config`, `openai_adapter` |
| `src/agent.ts` | `copilot-ai::{prompts, request, notes}` | ai tests (prompts compared with the TS source), replay `agent_requests` |
| `src/transcription/cloud.ts` | `copilot-ai::stt` | ai tests, replay `cloud_stt`, e2e mock log |
| `src/auto-answer.ts` | `copilot-ai::auto_answer`, `app::controller` | replay `auto_answer`, unit tests, a live session with the mock |
| `src/live-session.ts`, `native/audio-capture` | `copilot-ai::{audio, live}`, `copilot-platform::audio` | ai tests, probe_audio, e2e |
| `src/wav.ts` | `copilot-ai::audio` | ai tests, replay `wav` |
| `src/meeting-history.ts` | `copilot-core::history` | core tests, replay `history`, flows |
| `src/meeting-modes.ts` | `copilot-core::modes` | core tests (byte-compared list), replay `meeting_modes`, flows |
| `src/context-files.ts`, `src/context-extraction.ts` | `copilot-core::context` | core tests with the original fixtures, flows |
| `src/overlay-layout.ts` | `copilot-core::layout`, `app::windows::copilot_layout` | core tests, replay `constrain_overlay`, flows (move) |
| `src/main.ts` | `app::controller`, `app::windows`, `app::tray` | flows, e2e |
| `src/overlay/*` | `app::ui::{overlay, markdown}` | stills R04–R06, Markdown tests ported from `tests/overlay-markdown.test.cjs` |
| `src/application/*` | `app::ui::{workspace, pages, fields, kit}` | stills R01–R03, R07–R10 |
| `screencapture -i` | `app::ui::region` | flows (drag, Esc) |

## Deliberate differences in the original Windows port

The Rust Code page supports direct folder sessions for Codex, Claude Code and a shell. Tickets add tracking and separate worktrees. Optional [pair programming](CODE_PANEL.md) lets the other CLI review ticket changes, with a separate user action for every handoff.

1. **Windows instead of macOS.** ScreenCaptureKit → WASAPI loopback; `screencapture` → GDI capture with an in-app region selector; `safeStorage` → Windows Credential Manager; Dock/Mission Control → taskbar/Alt+Tab; menu bar → system tray. Labels say Ctrl/Alt/Shift, "this PC", "system tray".
2. **Not ported:** on-device SpeechAnalyzer (Swift-only API; the option says it is not available on Windows), the Cursor provider (Node-only SDK), macOS permission onboarding, macOS packaging.
3. **Audio:** chunks are 16 kHz mono, cut at the quietest point between 6 and 10 s (the original rotated every 8 s at 48 kHz stereo), and each upload carries the end of the previous transcript as `prompt`. With System audio only, buffered audio is sent after 1 s without frames (loopback is silent when nothing plays). WAV error messages mention Windows.
4. **Keys:** API keys are never written to `settings.json`; keys that Electron encrypted into an existing file are ignored and must be entered once.
5. **Shortcuts:** everyday Ctrl combinations are registered globally only while the overlay is visible or one of our windows is in front.
6. **Overlay mode chooser** opens inside the card (a native popup would be clipped by the overlay window). The workspace selects are gpui-kit dropdowns.
7. **Markdown** is rendered by a Rust port of `markdown.js` with the overlay styles; inline code uses Consolas.
8. **Cancellation** of a streamed answer returns "Request was aborted." internally (the UI shows "Response stopped." as before).
9. **PDF** text comes from `pdf-extract`; whitespace can differ from pdf.js.
10. **Errors** from the secret store read "Credential storage is unavailable. Settings were not saved. (…)".
11. **Workspace answers** are shown as Markdown (the original shows the raw text there, and Markdown only in the overlay).
12. **After a screenshot** the workspace comes back as it was, focused only if it was focused (the original always focuses it).
13. **The main window** has a rail of workspaces, a sidebar and pages in the manner of Discord. The functions of the original pages are all there; `UI.md` says where.
14. **Times in the transcript:** a running session shows when something was said. The meeting file keeps the format of the original, so a saved meeting has no such times.

15. **Codex as the agent** (`AGENT_PROVIDER=codex`, only here): answers come from the Codex CLI with its own sign-in, without `AGENT_API_KEY`, and as a whole instead of word by word. `AGENT_MODEL=cli-default` (also blank) names no model; the names of the paid OpenAI tiers count as that too. The error for an unknown provider keeps the words of the original and does not mention it. See `CODE_PANEL.md`, "The meeting run".
16. **Meetings with names** (only here). The meeting file does not change: what a person said is a paragraph `Name: text` in the transcript, and the source and the names are in `meeting-extras.json`. A meeting heard by this PC writes nothing there. The notes of such a meeting are told the names; the request for every other meeting is the one of the original, byte for byte.
17. **In a voice room** "Start listening" is refused, so that nobody is transcribed twice.

## Known gaps at the original Windows review

- A default shortcut held by another app (here: Ctrl+Alt+Space) shows the original's registration error at startup and blocks Settings saves until changed — same as the original, but it can surprise on Windows.
- Auto-answer detects speech in the captured 10 ms frames; the original measures ScreenCaptureKit buffers. The threshold and the 150 ms spacing are the same.
- Not verified here: live OpenAI/Groq calls (all checks used the mock), macOS (not built), multi-monitor and mixed-DPI placement (one 1920×1080 display at 100 %), microphone capture with real speech (the microphone was silent).
