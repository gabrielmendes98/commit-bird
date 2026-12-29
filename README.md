# Commit Bird

[Commit Bird](https://commitbird.com) is a Windows and macOS desktop app built with Rust and GPUI. Listen to a call, read the transcript, ask about a screen or conversation, and save the meeting locally. Start Claude Code or Codex directly from a project or follow a ticket from a meeting to a pull request.

## Find a guide

| Task | Guide |
| --- | --- |
| Build and configure the app | [Windows and macOS setup](rust/README.md#build-and-run) · [Environment example](.env.example) |
| Work with a project | [Workspaces and boards](rust/docs/WORKBENCH.md) · [Coding sessions](rust/docs/CODE_PANEL.md) · [Pull requests](rust/docs/PULL_REQUESTS.md) |
| Understand the desktop | [Architecture](rust/docs/ARCHITECTURE.md) · [Interface](rust/docs/UI.md) |
| Plan work | [Launch decisions](TODO.md) · [Technical specs](docs/specs/README.md) |
| Install a verified release or roll back | [Updates and profile recovery](docs/desktop-updates.md) · [Windows installation tests](docs/windows-release.md) |
| Set up a first meeting | [Onboarding](docs/commit-bird-onboarding.md) · [Audio](docs/commit-bird-audio.md) |
| Choose a transcription provider or profile | [Accounts, included time and data isolation](docs/specs/account-evidence.md) |
| Check billing and coding requirements | [Free beta and future paid plans](docs/specs/04-billing.md#plans) |
| Fix a problem or review a local support report | [Troubleshooting](docs/troubleshooting.md) |
| Contribute and verify changes | [Desktop tests](rust/TESTING.md) · [Website](site/README.md) · [Service tests](service/README.md#verification-and-recovery) |
| Prepare a release | [Distribution](docs/specs/05-distribution.md) · [Release checks](docs/specs/10-release.md) |

Meeting answers and transcription have separate provider settings. A CLI sign-in can power answers while speech uses a personal cloud key, an eligible signed-in account on a configured service, or on-device recognition on a supported Mac.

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

## Development checks

From the root, run `npm ci` and `npm test` for the packaging, helper and documentation contracts. The website checks its setup commands against [the desktop guide](rust/README.md#build-and-run). Run `node site/scripts/check-facts.mjs` after changing either side.

Run `cargo test --locked --workspace` from `rust/` for the desktop workspace. The [voice helper](rust/docs/ROOMS.md) and [service](service/README.md#verification-and-recovery) have separate builds and tests.

The [Codex](.agents/skills/) and [Claude](.claude/skills/) skill directories are separate installation targets. Keep their tool-specific metadata and [source lock](skills-lock.json) together when refreshing skills.
