# Meeting, coding and project verification

These results apply to the Windows development build in the commit containing this report. The starting revision was `ae8010b`. The associated [meeting](06-meetings.md), [billing](04-billing.md), [workbench](07-workspaces.md) and [migration](13-workspace-removal.md) checklists also cover installed builds, external services and physical devices.

## What changed

1. **Meeting recovery · MEET-04 and WORK-02.** Each capture has one stable ID. A background writer saves the latest completed words, timestamps, owner and project in the local profile. End and quit keeps the normal recap queue. After a forced exit, recovery uses the last completed write, preserves edits and waits for an explicit retry. If the original account is unavailable, the transcript stays out of Personal. End saves the account link first. A failed write keeps the recording open for retry. Raw audio and words still in flight cannot be recovered. See the [checkpoint writer](../../rust/crates/app/src/meetings/checkpoint.rs) and [restart tests](../../rust/e2e/hidden_desktop_recovery.py).
2. **Personal coding access · PAY and WORK-08.** The app checks the selected CLI before launching a coding assistant and again before pasting meeting instructions. The [verifier](../../rust/crates/term/src/subscription.rs) uses the [Codex app server](https://developers.openai.com/codex/app-server/) account and rate-limit responses or [Claude Code](https://code.claude.com/docs/en/cli-reference) auth status. It rejects missing, unknown, free and API-key-only identities. [Environment checks](../../rust/crates/term/tests/environment.rs) exercise removal of alternate credentials. This trusts the local CLI's account report. It neither controls manual shell commands nor independently verifies billing. No Commit Bird paywall was added to meetings or transcription.
3. **From a meeting to code · WORK-01–03 and FLAT-04.** A direct project selection identifies the ticket destination independently of the visible board. A missing destination stops drafting and the saved meeting remains available. Retry preserves existing notes and tickets. Users review the proposed text and destination before handing instructions to a running assistant. See [meetings](../../rust/docs/MEETINGS.md) and [Code controls](../../rust/docs/CODE_PANEL.md).
4. **Parallel work and pair review · WORK-05–06.** The [launch path](../../rust/crates/app/src/workbench/code/terminals.rs) rechecks the isolated checkout, reviewed commit for each repository and whether the terminal is still open. A new review is required if the reviewed commits changed. The user controls the handoff and CLI approval prompts. The tests use disposable Git repositories and simulated assistants. No unattended agent was enabled.
5. **Performance · MEET-05.** Transcript text and timestamp arrays can be shared across state updates. Timestamp lookup uses binary search. Unchanged state avoids repeated layout work and the application prepares duplicate project labels outside the render loop. The [speed test](../../rust/e2e/hidden_desktop_speed.py) records process CPU and working set alongside timing data.
6. **Existing profiles · FLAT-01–04 and FLAT-07–08.** The [project index](../../rust/crates/app/src/workbench/links.rs) resolves IDs in memory and retains format 1 ownership records for access control and rollback. An unambiguous choice persists on the next settings save. Conflicting, missing or out-of-scope destinations pause automatic drafts. Unresolved links are reported and [saved sessions](../../rust/crates/app/src/workbench/code/resume.rs) retain their original data. The [site example](../../site/src/components/WorkspaceSwitcher.tsx) follows a project from a decision to a ticket and a coding session.

## Verification

Windows x64, AMD Ryzen 7 5700X3D, 16 logical processors, 32 GB RAM. Windows desktop tests ran on hidden desktops using synthetic audio, disposable profiles and local fixtures. The endurance test ran alongside other checks. The final speed and Home measurements ran separately on an otherwise idle test runner. They do not establish production latency or a cross-platform budget.

- **Rust.** All 1,005 default workspace tests and the separately enabled public GitHub avatar test passed. An earlier run stopped after Git fixture failures. The complete rerun used six Rust test threads, including all 119 platform tests and the 200,000-line terminal test.
- **Desktop.** 1,885 checks passed across 29 Windows suites, counting each case once and using its latest result. A shared-ticket timing assertion and two Home responsiveness checks initially failed under concurrent load. The Code suite passed 191/191 on its own. The isolated Home run passed 72/72. The longest pauses while scrolling and reading were 22 and 36 ms, down from 52 and 305 ms under load. The threshold stayed at 50 ms. After both account fixes, the listener, notes, recap and recovery suites ran again on the rebuilt executable.
- **Speed.** All 32 checks passed. For 24 samples per condition the median synthetic meeting segment took 8.7 ms without terminals and 8.9 ms with terminals. The corresponding mock answer medians were 8.2 and 8.6 ms. The three-second idle sample measured 0% of one logical core and 107.8 MiB. Two meeting samples of about 18 seconds each measured 24.78–26.32% and 119.7–125.5 MiB. With active terminals the two samples measured 34.74–35.59% and 214.8–221.6 MiB.
- **Recovery and upgrades.** All 36 recovery checks passed, including forced exit, two restarts, an unavailable owner and a failed ownership write. Both [upgrade and rollback drills](../../rust/e2e/windows_recovery.py) passed 9/9 against the older `commitbird` and `meeting-copilot` builds.
- **Endurance.** The [synthetic meeting](../../rust/e2e/meeting_soak.py) ran 902 seconds with 281 samples. First transcript took 359 ms. CPU averaged 17.02% of one logical core and working set ranged from 108.8 to 119.2 MiB. All five checks passed, including pause, local provider loss, explicit resume and one saved recap with no leftover checkpoint. A separate 720-second run also passed.
- **Site and helpers.** All nine Node tests passed, along with the download checks, production site build, prerender and TypeScript check. Headless Chromium exercised project selection, the ticket link and navigation at 320, 390 and 1280 pixels. The static example also rendered with JavaScript disabled at 390 pixels.
- **Provider checks.** A read-only local Codex probe returned an account and a consistent plan in the rate-limit response. Claude Code was unavailable on this host. Tests of accepted and rejected accounts used stand-ins. No paid programming request or external GitHub issue, invitation or pull request was sent by the tests.

## Reproduction

In PowerShell set `$env:RUST_TEST_THREADS = "6"` for the workspace run. From `rust/`, build with `cargo build --workspace --locked`. Use a new output directory for every desktop run.

```text
cargo test --workspace --locked --no-fail-fast
cargo test -p commit-bird --locked avatars::tests::public_user_and_organization -- --ignored --exact
cargo check --workspace --locked --all-targets
cargo clippy --workspace --locked --all-targets
python -B e2e/run_regression.py target/debug target/windows-verification
python -B e2e/meeting_soak.py target/debug 900
```

Run `npm test` at the root. In `site/`, run `npm run test:downloads` and `npm run build`. The [desktop test guide](../../rust/TESTING.md) covers the remaining platform procedures.

## Checks requiring separate evidence

- Verify installed, signed Windows and macOS builds, physical audio devices, permissions, device switching, sleep and wake, and what a second device sees during screen sharing.
- Run the provider and language matrix with live services. Measure question to first and final answer with an agreed performance budget. Exercise both paid coding providers and two GitHub identities with authorized disposable writes.
- Repeat migration and rollback on packaged builds using representative backed-up profiles. Check that the current account boundaries are retained in outgoing requests. The local upgrade drill uses older debug binaries and disposable data.
