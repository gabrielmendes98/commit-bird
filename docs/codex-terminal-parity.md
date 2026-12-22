# Interactive Codex terminal parity with Claude Code

**Agent handoff · pending verification and fixes · rust-app d3289cb**

Work in the local rust-app worktree. The goal is to let a user select Codex wherever they can start Claude Code in the embedded Code terminal, interact with it and manage its tabs through the same controls. The separate codex-cli-provider.md proposal covers meeting answers and is outside this task. Leave transcription, the agent API key, headless PR review and the landing page alone.

## Start by reproducing the gap

The branch already has CliKind::Codex, setup choices, CLI discovery and interactive launch arguments. Do not build a second terminal or use codex exec. Trace the existing Claude path side by side with Codex and fix the first divergence. Record the failing action, expected behavior and actual result before changing it.

1. Open Settings → Code and reviews, select Codex, save, and reopen. From a disposable ticket open Code, inspect AI tool, then try Plan and Start working in separate fresh sessions. Repeat with Claude as the baseline. Check every Claude launch control, including existing sessions and new tabs. Add any missing Codex affordance in the same place using the same component.
2. Check discovery from a normal desktop launch and from a shell. On the reviewed PC Get-Command codex resolved to `%LOCALAPPDATA%\OpenAI\Codex\bin\<version>\codex.exe`. The explicit installer fallback uses `%LOCALAPPDATA%\Programs\OpenAI\Codex\bin`. PATH might already cover the first location. Verify what the GUI inherits before attributing a failure to this difference.
3. Use a fake executable first. With COPILOT_DATA_DIR set, discovery deliberately accepts only an absolute COPILOT_CODEX fixture for Codex and COPILOT_CLAUDE for Claude. Never weaken this test isolation. Capture the selected executable, arguments and working directory using synthetic tickets only.

## Implementation checklist

All paths below start at rust/crates/.

- [ ] **Discovery** — inspect term/src/cli.rs find_cli, names and install_folders plus app/src/workbench/code/terminals.rs find_programs. Exercise PATH, npm codex.cmd, native codex.exe, paths with spaces and absent installations. If a desktop install is missed, add a tested, deterministic lookup for the supported CLI location. Avoid hardcoded version IDs and arbitrary recursive executable searches. Recheck after installation without restarting the app.
- [ ] **Selection** — inspect app/src/ui/settings/code.rs, ui/code/setup.rs and workbench/code.rs pick_cli. Test only Codex, only Claude, both and neither. Trace current selection, session author and saved preference through open_cli. An explicit Codex choice must either launch Codex or visibly explain why it cannot launch. Avoid silently running a ticket with another tool. Preserve automatic selection for Any and the plain shell option.
- [ ] **Interactive launch** — follow open_terminal → Launch::run → copilot-term in term/src/launch.rs. Use the same embedded PTY, shell and ticket session directory as Claude. Keep ticket contents in TICKET.md. Preserve fixed initial messages, environment filtering, native and batch quoting, and user approval prompts. Do not pass app secrets or add an API key requirement. Sign-in stays with the CLI.
- [ ] **Tab lifecycle** — compare tab name, focus, typing, Enter, arrows, paste, Ctrl+C, scrolling, resize, full-screen redraw, switching and simultaneous Claude/Codex tabs. Check failed starts, exit code, restart, close confirmation, app quit and process cleanup. Ensure events from an old process cannot overwrite a restarted tab. Record the actual author only after successful launch so existing reviewer selection stays correct.
- [ ] **Regression tests** — add a failing fixture for each confirmed gap before fixing it. Extend term/src/cli.rs tests, term/tests/runs.rs, environment.rs and processes.rs as appropriate. Cover selection and session state in app/src/workbench/code/tests.rs. If all paths already work, document the successful reproduction matrix and add missing coverage instead of duplicating production code.

## Expected Codex behavior

| Action | Expected launch | Pass criterion |
| --- | --- | --- |
| Plan | `codex --sandbox read-only --ask-for-approval on-request` plus the existing PLAN message | Reads TICKET.md, proposes a plan and leaves files unchanged. |
| Start working | `codex --sandbox workspace-write --ask-for-approval on-request` plus WORK | Opens in the ticket folder and accepts interactive follow-ups and approvals. |
| Restart exited Codex tab | Task::Open with workspace-write and on-request | Opens Codex in the same folder without resending the ticket. |
| Only a shell | No CLI | A normal interactive terminal opens, even without either CLI. |

Run from the rust-app worktree root on Windows.

```powershell
Set-Location rust
cargo test -p copilot-term
cargo test -p meeting-copilot
cargo check --workspace
```

For a live smoke test use an authorized signed-in account and disposable local ticket. Verify the visible interactive UI, including an approval interaction, without publishing changes. Report CLI version, shell, discovery method, before/after behavior, automated results and any untested combinations. Update rust/docs/CODE_PANEL.md and rust/README.md where actual behavior changed. A passing argument test alone does not establish end-to-end terminal parity.