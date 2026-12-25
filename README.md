# Commit Bird

[commitbird.com](https://commitbird.com) · [Brand and migration guide](docs/specs/18-brand.md)

A native Rust/GPUI desktop application for **Windows** and **macOS**: press a hotkey to capture system audio and/or your microphone, transcribe the meeting live, and ask a configurable AI provider about the conversation or your screen. Replies stream into a floating overlay and save with generated meeting notes to local History.

It also carries meeting decisions into development work: draft tickets on a local Board, open coding sessions in your own Claude Code or Codex CLI, and review pull requests before posting to GitHub.

See the [desktop guide](rust/README.md) for features, mock-server instructions, voice rooms and workbench workflows. The [test guide](rust/TESTING.md) and [release checklist](docs/rust-app-readiness.md) cover automated and hardware checks.

See [accounts and included transcription](docs/specs/account-evidence.md) for the free beta and [the API guide](service/README.md) to run the service locally.

Use the [technical launch plan](docs/specs/README.md) to pick an engineering task, check its dependencies and record test results. The [production checklist](TODO.md) tracks the wider launch.

## Find a guide

| Task | Guide |
| --- | --- |
| Install a verified release or roll back | [Updates and profile recovery](docs/desktop-updates.md) · [Windows installation tests](docs/windows-release.md) |
| Set up a first meeting | [Onboarding](docs/commit-bird-onboarding.md) · [Audio](docs/commit-bird-audio.md) |
| Choose a transcription provider or profile | [Accounts, included time and data isolation](docs/specs/account-evidence.md) |
| Check billing and coding requirements | [Free beta and future paid plans](docs/specs/04-billing.md#plans) |
| Fix a problem or review a local support report | [Troubleshooting](docs/troubleshooting.md) |
| Contribute and verify changes | [Desktop tests](rust/TESTING.md) · [Website](site/README.md) · [Service tests](service/README.md#verification-and-recovery) |
| Prepare a release | [Distribution](docs/specs/05-distribution.md) · [Release checks](docs/specs/10-release.md) |

## Requirements

- **Windows:** Windows 10/11, Rust 1.99+ (MSVC toolchain), and Node.js 20+ (only needed for the optional Cursor SDK helper and Windows installer packaging)
- **macOS:** macOS 13+ (microphone capture requires macOS 15+; local on-device SpeechAnalyzer requires macOS 26+), Rust 1.99+, Xcode with the macOS 26 SDK, and Node.js 20+
- **AI provider:** OpenAI (`AGENT_API_KEY`), Cursor (`AGENT_API_KEY`), or Codex CLI (your existing Codex sign-in)
- **Transcription** supports a personal OpenAI or Groq key (`STT_PROVIDER_API_KEY`), macOS on-device SpeechAnalyzer (`STT_PROVIDER=macos`) or a signed-in Commit Bird account (`STT_PROVIDER=included`) on a configured beta service. Hosted beta access still needs a live deployment. Transcription alone needs no coding subscription.

## Build and run

### Windows

```powershell
cd rust
cargo run --locked -p commit-bird --release
```

### macOS

From the repository root:

```sh
npm ci
npm run build:rust:mac:helpers
cd rust
MACOSX_DEPLOYMENT_TARGET=13.0 cargo run --locked -p commit-bird
```

Configuration can be placed in a `.env` file (see [`.env.example`](.env.example)) and overridden in **Settings**. API keys saved in Settings are stored in **Windows Credential Manager** or **macOS Keychain** under the `Commit Bird` service name.

## Packaging

### macOS application bundle

```sh
npm ci
npm run package:rust:mac
```

The standalone bundle is written to `rust/target/release/mac/CommitBird.app` and includes the compiled Swift audio/speech helpers and the optional Cursor SDK runtime. If multiple signing identities are installed, set `COMMIT_BIRD_SIGNING_IDENTITY` to the certificate name or SHA-1 hash.

For an explicitly temporary ad-hoc signed local preview without a certificate:

```sh
npm run package:rust:mac:local
```

Pass `-- --with-rooms` to either command to include the optional LiveKit voice-room helper (`commit-bird-room`).

### Windows installer

On Windows:

```powershell
npm ci
npm run package:rust:windows
```

See [`docs/windows-release.md`](docs/windows-release.md) for code signing, clean-VM verification, and release publishing.

## Default shortcuts

| Action | Windows | macOS |
| --- | --- | --- |
| Start or end session | `Ctrl+Shift+\` | `Cmd+Shift+\` |
| Show or hide overlay | `Ctrl+\` | `Cmd+\` |
| Ask about screen or audio | `Ctrl+Enter` | `Cmd+Enter` |
| Improve previous solution | `Alt+Shift+I` | `Option+Shift+I` |
| New chat | `Ctrl+R` | `Cmd+R` |
| Open Settings | `Ctrl+,` | `Cmd+,` |
| Region / full screenshot | `Alt+Shift+Space` / `Alt+Ctrl+Space` | `Option+Shift+Space` / `Option+Cmd+Space` |
| Toggle stealth / restore | `Alt+Shift+S` | `Option+Shift+S` |
| Move overlay | `Ctrl+Arrows` | `Cmd+Arrows` |
| Scroll reply | `Ctrl+Shift+Up/Down` | `Cmd+Shift+Up/Down` |
| Opacity / reset | `Alt+Shift+-` / `=` / `0` | `Option+Shift+-` / `=` / `0` |
| Meeting focus | `Alt+Shift+M` | `Option+Shift+M` |
| Command search | `Ctrl+K` | `Cmd+K` |

All shortcuts can be changed, cleared, or reset in **Settings**. Screen-share protection is **best effort** on both operating systems; see [`docs/stealth-compatibility.md`](docs/stealth-compatibility.md).

## Repository layout

```text
rust/       Rust/GPUI desktop application workspace (core, ai, platform, term, rooms, mock, app, room-helper, e2e)
native/     macOS Swift helpers (ScreenCaptureKit audio capture and SpeechAnalyzer transcription)
scripts/    macOS/Windows build, signing, packaging, and Cursor SDK bridge scripts
tests/      Node tests for the Cursor SDK bridge and macOS packaging scripts
site/       Static landing page (Astro-free React SSR + prerender)
brand/      Commit Bird identity assets and provider marks
docs/       Architecture, release, stealth, and UI documentation
```

## Tests

```sh
# Rust workspace tests (from rust/)
cargo test --locked --workspace

# Packaging and Cursor bridge contract tests (from repository root)
npm test

# Landing page fact check against the Rust source
node site/scripts/check-facts.mjs
```

See [`rust/TESTING.md`](rust/TESTING.md) for the opt-in macOS desktop smoke test and Windows hidden-desktop regression suite.
