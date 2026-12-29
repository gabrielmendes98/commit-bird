# Desktop architecture

The [Rust workspace](../Cargo.toml) builds the native Windows and macOS app. See the [build instructions](../README.md) for platform prerequisites and the [test guide](../TESTING.md) for local checks.

## From a click to a meeting

- [The GPUI app](../crates/app/src/main.rs) owns the workspace, floating overlay and region selector. [UI components](UI.md) dispatch actions defined in [the model](../crates/app/src/model.rs). The [controller](../crates/app/src/controller.rs) coordinates changes across windows.
- [Platform services](../crates/platform/src) handle devices, audio capture, screenshots, keyboard shortcuts, window management, credentials and the tray or menu bar. Check [capture compatibility](../../docs/stealth-compatibility.md) separately on each platform.
- [The AI crate](../crates/ai/src) processes audio, transcribes speech and builds provider requests for answers, notes and tickets. [Meetings](MEETINGS.md) describes local listening, imports and voice rooms. The `meeting-agent` feature is off by default.
- [Core](../crates/core/src) owns settings, modes, meeting history, context documents and workbench data. Some comments cite historical TypeScript sources. The [recorded fixtures](../parity/README.md) retain those behaviours as offline regression cases.

[Live transcription](../crates/ai/src/live.rs) serializes recognition of non-overlapping audio clips. Each request omits previous transcript text so a quiet clip cannot echo that text as a prompt. The [speaker worker](../crates/ai/src/speakers.rs) uses the same rule. Preserve repeated words that were actually spoken. [Checkpoints](../crates/app/src/meetings/checkpoint.rs) use passage identity to recover confirmed turns.

For a signed-in profile the [account client](../crates/app/src/account/) can route included speech and answers through the [service](../../service/README.md). Direct providers and local speech have separate configuration.

## Projects, terminals and rooms

The [workbench](WORKBENCH.md) connects workspaces, repositories and boards. The [Code panel](CODE_PANEL.md) can open sessions directly from a project or from a ticket. [The terminal crate](../crates/term/src) handles the pseudo-terminal, key input and CLI review runs. See [pull requests](PULL_REQUESTS.md) for the GitHub workflow.

[Voice rooms](ROOMS.md) use [commit-bird-rooms](../crates/rooms/src) for the helper protocol, tokens and guest passes. [The call helper](../room-helper/Cargo.toml) builds in its own Cargo workspace.

## commit-bird-mock

The [local server](../crates/mock/src/lib.rs) provides deterministic chat, Responses, transcription and meeting-agent endpoints. `GET /health` checks availability and `GET /__requests` returns the last 50 requests. Run it using the [Docker setup](../docker/README.md) or `cargo run --locked -p commit-bird-mock --bin commit-bird-mock` from `rust/`. For local desktop tests, point `COMMIT_BIRD_OPENAI_BASE_URL` at `http://127.0.0.1:8787/v1` and `COMMIT_BIRD_GROQ_BASE_URL` at `http://127.0.0.1:8787/openai/v1`.

The [mock crate](../crates/mock/Cargo.toml) also supplies test doubles for GitHub, coding CLIs and the room helper.
