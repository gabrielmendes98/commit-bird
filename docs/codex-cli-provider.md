# Codex CLI as the Rust meeting assistant

Pending implementation · reviewed local `rust-app` at `d3289cb`. Work from this branch or a descendant. Run the commands below from its repository root. The landing page checkout and remote branch lack important workbench code.

## Outcome

In Settings → AI agent, choose **Codex CLI** and use the installed, signed-in CLI for meeting answers, automatic answers, questions with screen context, region and full screenshots, history questions, automatic and manual notes, and tickets from meetings. Keep OpenAI as the default. Speech recognition still needs its own supported provider and key on Windows.

The Code and reviews page already selects Claude Code or Codex for interactive sessions and headless reviews. Keep those choices independent. Selecting Codex for meetings must never start a terminal, open a repository, change the reviewer or run a coding task. Leave Electron, the site and Cursor support unchanged.

## Implementation sequence

Paths below are relative to `rust/crates/`. Keep the new choice hidden until the end-to-end path works.

### 1. Remove the concrete OpenAI dependency first

- [ ] Start in `app/src/services.rs`. Both `Services::provider` and `app/src/workbench.rs` call `build_provider`, which rejects empty keys and constructs only `OpenAiProvider`. Use one shared factory returning `Arc<dyn copilot_ai::service::AgentProvider>`. Keep separate instances for the assistant and workbench, each with its existing runtime and cancellation scope.
- [ ] Update both caches, `TicketJob` and `controller.rs::answer_screenshot`. Change inherent calls to the trait signature with a mutable callback. Preserve accumulated text updates, the final result, OpenAI model/tier/base URL and abort semantics. Notes and tickets already accept unsized providers. Keep their chunking, language, merge and parsing logic.
- [ ] Check `ai/src/service.rs` too. Its independent factory checks the key before dispatch. Consolidate dispatch or explicitly scope that factory to the backends it can build. Put the CLI adapter in the app if needed to keep terminal dependencies out of the portable AI crate. Avoid a second provider switch that disagrees with the app.
- [ ] Trait disposal is async. On settings reset and shutdown, cancel active work immediately and drain cleanup off GPUI before dropping the runtime. Handle both caches, including the workbench's current plain assignment to None. Update the workbench cache test that calls OpenAI's concrete `.model()` to observe factory inputs or behavior. Run existing OpenAI tests before continuing.

### 2. Add a dedicated, bounded meeting run

- [ ] Read `term/src/{cli,headless,environment,launch}.rs` and `rust/docs/CODE_PANEL.md` from the repository root. Resolve through `find_cli(Cli::Codex)`. Preserve the test rule that with `COPILOT_DATA_DIR` set only an explicit absolute `COPILOT_CODEX` fixture can run. Test discovery with the desktop installer and npm shim on Windows.
- [ ] Reuse process management below `HeadlessRun`. Its public API is review-only, stdin is null and its prompt refers to REVIEW.md. Add a typed meeting operation with a fixed argument builder. Keep the review argument tests unchanged. Never expose arbitrary commands to the UI.
- [ ] Verify the supported CLI version with `codex exec --help`. Start with this text-only invocation, passing separate arguments via the existing launcher.

  ```text
  codex exec --sandbox read-only --skip-git-repo-check --ephemeral --ignore-user-config --ignore-rules --config web_search=disabled --output-last-message <absolute-answer-file> -
  ```

  Follow the existing review isolation policy. Check compatibility with managed policies and fail clearly on unsupported flags. Never grant trust or bypass approvals. Read-only still permits reads. Verify how to disable shell, external tools, hooks and connectors for the supported build before shipping. Treat transcripts, documents and screenshots as untrusted data. Test that embedded instructions cannot cause tool execution or unrelated file access. If isolation cannot be enforced, report that blocker before enabling the provider.
- [ ] Use a fresh private scratch directory per call, outside any repository. Pipe UTF-8 instructions and clearly delimited user content from `AgentRequest` to stdin, then close it. Preserve absent text and Unicode. Never pass meeting content through argv, shell strings or environment variables. No session resume. Decode PNG attachments to uniquely named files there and pass each via `--image`. Test the trailing stdin marker with images. Reject bad or unsupported images explicitly.
- [ ] Keep app secrets out of child processes. Use CLI-managed login, never read credentials or forward the app key. Review inherited API key overrides for this operation to avoid unintended billing. Keep interactive terminal behavior unchanged. Never log prompts, output, images or raw stderr. Remove scratch files after success, error, timeout and cancellation. Verify cleanup with concurrent runs.
- [ ] Drain stdout and stderr while writing stdin, bound output and elapsed time, and stop and reap the entire process tree on cancellation, timeout or overflow. Run blocking work on a worker. Bridge the request token and provider disposal to `term::Cancel`, including dropped futures and cancellation while writing large inputs. Do not leave a worker running after a Tokio task is aborted.

### 3. Implement and connect the adapter

- [ ] Implement `AgentProvider::answer` over that runner. For the first release, keep the UI busy until a successful exit and nonempty final file, call `on_text` once with the full answer and return it. This deliberately trades incremental display for reliable final text. Never display CLI progress, reasoning or command output. Keep OpenAI streaming unchanged.
- [ ] Preserve `ABORTED_MESSAGE` for cancellation. Distinguish missing executable, sign-in required, unsupported CLI/model, input too long, timeout, failed exit and empty output. Give a concrete remedy without echoing meeting data. Never retry via a paid API or silently drop context. Verify fast successive auto-answers cannot overwrite a newer reply. Measure time to first answer with synthetic input.
- [ ] Exercise all controller paths, especially screenshot and history calls using fresh tokens, background notes after stop, and cancellation between notes or ticket chunks. Reject stale completions after settings changes. Keep failure visible and leave saved transcripts and existing tickets intact.

### 4. Expose configuration and readiness

- [ ] In `core/src/config.rs` and `settings.rs`, add `AgentProviderKind::Codex` and `AGENT_PROVIDER=codex` to parsing, string conversion, validation and public settings. Require no agent API key for Codex. Use a provider-specific “CLI default” model choice that omits the model flag. Never inherit an OpenAI tier alias. If supporting custom IDs, pass one validated ID via `--model`. Test blank, persisted and switched models.
- [ ] Update `app/src/ui/settings/{agent,form,mod}.rs` for the provider list, model selection, help and search. Hide the API key field for Codex and preserve any saved OpenAI secret. Show installation and sign-in guidance, a recheck action, and explain that selected meeting content goes to Codex under the CLI account. Detection alone does not prove login. Keep process checks off the UI thread.
- [ ] Audit `missing_agent_keys`, `missing_keys`, `Services::configuration_error`, `assert_agent_ready`, screenshot preflight, `begin_tickets` and `ui/home/meeting.rs`. Keep `has_agent_key` truthful. Distinguish agent readiness from transcription readiness. With no STT key, history and screenshots still work. With no CLI, recording with valid STT still works.

## Verification and handoff

Use the fake CLI in `mock/src/fake_cli.rs` or extend the term probe. Never use a real account in automated tests.

| Check | Evidence required |
| --- | --- |
| Provider selection | Existing settings still use OpenAI. Codex saves and reloads without a key. Switching back preserves the key. Code and review preferences remain unchanged. |
| Request fidelity | A fixture verifies stdin, Unicode, long sections, image-only and multiple images, paths with spaces, no prompt in argv, and exact final Markdown or ticket JSON. |
| Lifecycle | Simulate early exit, bad login, stuck child, huge stderr, missing answer, cancel, reset and quit. No leaked processes, files, stale UI updates or partial tickets. |
| End to end | Mock STT plus fake Codex exercises live chat, auto-answer, screenshots, archived questions, multi-section notes and ticket generation. Existing OpenAI, terminal and review tests pass. |

```powershell
Set-Location rust
cargo test -p copilot-core -p copilot-ai
cargo test -p copilot-term -p copilot-mock
cargo test -p meeting-copilot
cargo check --workspace
```

Adapt `rust/TESTING.md` for a temporary data directory with the fake CLI. Keep parity fixtures for unchanged behavior and document intentional Rust-only differences. Update `rust/README.md`, `rust/docs/PARITY.md` and the settings spec. Record the CLI version, test results, latency and any unverified Windows behavior. For an optional signed-in smoke test use consented synthetic data only.

Official references include [noninteractive execution](https://developers.openai.com/codex/noninteractive/) and the [CLI reference](https://developers.openai.com/codex/cli/reference/). The suggested flags follow the branch's review runner. Local help was checked on `0.179.0-alpha.5.1`. No live meeting request was made.
