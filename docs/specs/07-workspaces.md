# WORK · Saved work, GitHub and coding sessions

[Technical launch plan](README.md) · [Source checklist](https://github.com/gabrielmendes98/commit-bird/blob/e258e97d459749e544767d5dea5bb64b401bef4c/TODO.md#L80-L83)

## Starting point

Older profiles group projects and meetings into workspaces. Use [workspace removal](13-workspace-removal.md) for the migration and test the workflows below directly through projects and repositories. A successful local workflow does not depend on GitHub sign-in or ticket creation.

Begin with two disposable projects, one ordinary folder and one Git repository. Repeat with a migrated profile. Use test identities and mock services for write operations. Separate live integration evidence from simulated results.

## Acceptance criteria

- [ ] **WORK-01 · Meeting to delivery** — Take a meeting through transcript, AI title, notes, edited recap, follow-up, optional ticket and export. Preserve manual names and notes on regeneration. Check timestamp fallback, modes, search, document and transcript imports, deletion and restart.
- [ ] **WORK-02 · Recovery and ownership** — Choose project A for meeting tickets, view project B’s board, pause, resume and quit during recap. Reopen and retry the interrupted operation twice. The meeting stays in the original profile, edited notes survive and each accepted ticket appears once in A. Record what survives an abrupt process exit separately.
- [ ] **WORK-03 · Projects and identities** — Open a local project and repositories from two GitHub organizations directly. Verify the account and repository used for each operation. Pick a local folder or a remote repository and verify the inactive input is ignored. Use the folder or repository name for the project and board. Plain folders can start local work without misleading Git readiness.
- [ ] **WORK-04 · Shared boards and people** — Use a disposable GitHub Issues board. Test first sync, repeated sync, external changes and permission denial. Verify member roles, invitations and cancellation. Preview the destination, active identity and outgoing data before a write.
- [ ] **WORK-05 · Parallel sessions** — Open a shell, Codex and Claude Code directly without a ticket and repeat with a ticket. For parallel Git work verify isolated worktrees by default, explicit Shared mode, independent edits, conflict reporting and safe cleanup. Ordinary folders still have a usable shared path.
- [ ] **WORK-06 · Pair review** — Test each CLI as author and reviewer in a supported ticket workflow. Review the intended committed diff, flag stale findings after edits and require explicit continuation or retry. Test cancellation and verify that approval prompts remain under user control.
- [ ] **WORK-07 · Pull requests** — Preview repository, base, branch, diff and outgoing text. With approved test writes, create a draft, retry after a lost response and check for one PR. Verify checks, comments and multi-repository completion without leaking transcript or local path data.
- [ ] **WORK-08 · Missing tools and access** — Remove access to Git, `gh`, each coding CLI and a private repository in isolated test setups. Show the missing prerequisite, offer a working retry and keep unrelated local work usable. Cancellation leaves no unintended push or lost edits.
- [ ] **WORK-09 · Optional integrations** — For each shipping integration exercise the packaged helper against its service. If rooms ship, use two devices, guest access, headphones, speakers, consent, reconnection and one recorder. If excluded, verify controls and offers are absent. Unattended agents stay excluded unless separately approved and tested. See the [standard desktop evidence](desktop-evidence.md#standard-package).

## How to verify

Use the [Windows runner](../../rust/e2e/run_regression.py) with `notes`, `recap`, `recovery`, `projects`, `github`, `people`, `shared`, `direct`, `isolated`, `subsessions`, `code`, `codex` and `pulls`. Repeat customer workflows on both packaged platforms. Attach redacted before and after counts, branch names from test repositories and the observed recovery paths.

| Open GitHub issue | Acceptance evidence to review |
| --- | --- |
| [#1 Meeting to PR](https://github.com/gabrielmendes98/commit-bird/issues/1) | WORK-01, WORK-02, WORK-05, WORK-07 |
| [#2 Projects and local board](https://github.com/gabrielmendes98/commit-bird/issues/2) | WORK-01 through WORK-03 |
| [#3 GitHub workspaces](https://github.com/gabrielmendes98/commit-bird/issues/3) | WORK-03, WORK-08 and [workspace removal](13-workspace-removal.md) |
| [#4 Shared board](https://github.com/gabrielmendes98/commit-bird/issues/4) and [#5 People](https://github.com/gabrielmendes98/commit-bird/issues/5) | WORK-04, WORK-08 |
| [#6 Code](https://github.com/gabrielmendes98/commit-bird/issues/6) | WORK-05, WORK-08 |
| [#7 Pull requests](https://github.com/gabrielmendes98/commit-bird/issues/7) and [#8 Review](https://github.com/gabrielmendes98/commit-bird/issues/8) | WORK-06 through WORK-08 |

## Implementation references

[Recovery](../../rust/docs/MEETINGS.md) · [Workbench](../../rust/docs/WORKBENCH.md) · [Code](../../rust/docs/CODE_PANEL.md) · [Pull requests](../../rust/docs/PULL_REQUESTS.md) · [Voice rooms](../../rust/docs/ROOMS.md)

## Evidence

**WORK-07 · 26 December 2026 · Returning from a preview.** Reproduced the [Windows failure on 2c08928](https://github.com/gabrielmendes98/commit-bird/actions/runs/51864169948/job/160345870857) in a disposable profile. Clicking **Back to draft** left the file preview open. The editor below it still had its text, so a content check alone missed the failed click. The [dialog renderer](../../rust/crates/app/src/ui/kit/layer.rs) now scopes controls to each dialog. All 38 checks in a focused run of the [draft scenario](../../rust/e2e/hidden_desktop_pulls.py) passed with local Git repositories and a fake GitHub CLI. One click closed the preview. Acknowledging only the first warning blocked both writes. A simulated failure on the second repository retried just that PR, with one push and one PR per repository. Full desktop and live GitHub verification remain open.

**WORK-07 commit warnings** · Windows checks passed for 250 core tests, five focused Git and CLI tests and 24 isolated pull request tests. The [draft worker](../../rust/crates/app/src/workbench/pulls.rs) required acknowledgement for a closing keyword below the commit subject. The marker stayed out of the draft and the issue reference stayed out of automation. The [Git parser](../../rust/crates/platform/src/git/parse.rs) also flagged a longer range and rejected incomplete input. The desktop and live-service cases remain open.

**WORK-07 draft comparison** · In the Windows development checkout, the three `draft_preview_` tests in [the pull request workers](../../rust/crates/app/src/workbench/pulls.rs) passed against temporary Git repositories and a simulated GitHub CLI. They cover selected bases, changed tips, update ranges, excluded local edits, draft preservation and redacted state. [The desktop exercise](../../rust/e2e/hidden_desktop_pulls.py) also opens the file preview and returns to the edited draft. Signed builds and authorized external writes still need separate evidence.

[Desktop implementation and verification](delivery-evidence.md) separates automated results from outstanding device and service checks.

Record the item ID, build or commit, environment, observed result and a link to the test or redacted report.
