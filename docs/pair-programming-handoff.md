# Pair programming mode: what is left to do

> Update of 2026-12-20: parts of steps 1 and 6 are out of date. Read task 3 in [open-work-handoff.md](open-work-handoff.md) first.

**Agent handoff · built and committed, not merged · branch `cook/pair`, commit `288f6be`, on top of `rust-app` `3a2ed80`**

The mode lets Claude Code and Codex review each other's work. One wrote the code, the other reviews it, and the findings go back to the author. It is off until the person switches it on in **Settings → Code and reviews → Pair programming**.

The code is finished and passes its tests with stand-in tools. Left: the checks of the combined version, some missing test cases, four docs, one round with the real tools, and the merge.

## Where things are

| What | Where |
|---|---|
| Code of the mode | worktree `.claude/worktrees/cook-meeting`, branch `cook/pair`, nothing uncommitted |
| Step logic, sending, copying | `rust/crates/app/src/workbench/code/pair.rs` |
| The bar over the terminals | `rust/crates/app/src/ui/code/pair.rs` |
| The question when the author is still open | `rust/crates/app/src/ui/code/questions.rs` |
| `FINDINGS.md` and the rounds | `rust/crates/core/src/workbench/sessions.rs`, `reviews.rs` |
| First message of the new terminal | `FIX` and `Task::Fix` in `rust/crates/term/src/cli.rs` |
| Description of the design | `rust/docs/CODE_PANEL.md`, section "Pair programming" (on the branch) |
| Log of all decisions | `cook/ROUNDS.md` in this worktree, git-ignored, section "PAIR MODE" |

This worktree (`rust-app` folder) is on `codex/meeting-reply-actions`. The branch `rust-app` itself is not checked out anywhere.

## Rules that must stay

1. **The app never types into a terminal that is open.** The console of Windows 10 removes the marks that tell a program "this is a paste". Pasted letters arrive as key presses, so an "a" or "y" in the text can approve a question of the CLI. The findings therefore go into a file, and a new terminal starts with a fixed sentence about it. If the author is still open, the person closes it through the dialog or pastes the sentence.
2. The findings go to the author named in the review, never to the reviewer. A review without an author, or with two, is not sent.
3. A review that is older than the code is not sent.
4. Every step is a press. Nothing is posted, pushed or moved by itself. After three rounds the person decides.
5. Off is the default, also when the setting is missing in the file.

## What is tested

On the commit before the rebase (`1041658`, on `eaad025`):

- 635 unit tests of core, term, platform and app.
- `hidden_desktop_pulls.py`: 179 passed. 22 of them are a full round of the mode, with a stand-in CLI that waits at a yes/no question. The question was never answered.
- `hidden_desktop_people.py` 275 of 275, `hidden_desktop_code.py` 184.
- Pictures of the bar and the dialog in White and Dark, the bar in both and the setting in Original.

After the rebase onto `3a2ed80` (meeting layouts):

- It builds without errors.
- `hidden_desktop_stage.py` 48 of 48, `hidden_desktop_home.py` 64 of 64.
- `hidden_desktop_workbench.py` 197 of 198, see step 1.
- **Not repeated yet on this version:** the unit tests and the scripts `_pulls`, `_people`, `_code`, `_shared`, `_github`, `_codex`, `_terminal` and the base script.

## Left to do

### 1. Finish the checks that were open

In the full check of `eaad025`, the scripts for the Board, the embedded terminal area and Home had failures while other test runs were busy. Repeated alone, the last two pass completely, so that was timing.

One failure is left, and it is an outdated expectation, not a fault of the app. The meeting layouts store a new key `"meetingLayout": "conversation"` when the settings are saved, and the test compares the whole file:

- `rust/e2e/hidden_desktop_workbench.py`, line 806: add the key to the expected settings.
- `rust/e2e/hidden_desktop_people.py`, lines 873 and 882: the same comparison. It will probably fail for the same reason, but it was not run on this version.

`cook/pair` already has the correction of `_people` for the theme (`"appearance": "dark"`).

### 2. Test cases that only exist as unit tests, or not at all

Add them to the pair programming section of `rust/e2e/hidden_desktop_pulls.py`:

- **Codex as the author**, Claude Code as the reviewer. The off-screen round only covers the other direction.
- **An open pull request.** The review then reads the pull request and not the local commits. The bar must say when newer commits are not pushed.
- **Three rounds**, then "3 rounds are done" and **Go on**.
- **Cancel review**, and a review that fails: the bar shows why and offers "Try again".
- A review that names no author: the Send button is off and says why.

Known weak point, please judge it: `pair_send` writes the file and stores the review as sent before the new terminal starts. If the start fails, the bar says that the author has the findings. "Send again" is the way out.

### 3. Docs

`rust/README.md` and `rust/docs/CODE_PANEL.md` are done. Still without the mode: `rust/TESTING.md`, `rust/docs/PULL_REQUESTS.md`, `rust/docs/PARITY.md`, `rust/docs/spec/settings.md` (key `pairProgramming` in `workbench-settings.json`).

### 4. Full check of the combined version

```bash
bash cook/full_check.sh <worktree> <target folder> <new output folder>
```

- It deletes the output folder first, so give it a new name.
- Run it when no other test run or build is going. Two runs of the same script use the same global shortcut and fail. The second one also disturbs the timing of `_home`, `_stage` and `_workbench`.
- `cook/pair_only.py <pulls script> <out.py>` makes a script with only the pair programming section. It takes about one minute.
- `_pulls` uses `Ctrl+Alt+F24` now, because another program on this PC holds `Ctrl+Alt+F22`.

### 5. One round with the real Claude Code and Codex

Not done yet. The local test copy is in `%TEMP%\copilot-live`, its data in `cook/live/data`, and `cook/live/open-test-app.ps1` opens the app with it. With `COPILOT_DATA_DIR` set, only programs given as absolute paths in `COPILOT_CLAUDE`, `COPILOT_CODEX` and `COPILOT_GH` count. Keep it that way: it protects the person's real tools from the tests.

Check that the review of the real CLI reaches the bar, that Send starts the real author with the sentence, and that it reads `TICKET.md` and `FINDINGS.md`. **Stop at its first approval question.** An agent may not answer it. "Fix and commit" with the real tools is for the person: add it to `cook/LIVE-CHECKS.md` as a new check after 18.

### 6. Merge

1. Look at `git status` and the log of this folder and of `rust-app` first. Do not stash, commit or overwrite work that is not yours.
2. `codex/meeting-reply-actions` changes `controller.rs` and `shots.rs`, and `cook/pair` changes `shots.rs` too. Expect a small conflict there and keep both sides.
3. Rebase `cook/pair` on the newest `rust-app`, repeat the full check, then merge locally.
4. Do not push and do not open a pull request. The person decides that.

### 7. Records

Update `cook/REPORT.md` and `cook/LIVE-CHECKS.md` with the results.

## Limits the person has set

- Only the plan limits of the Claude and Codex logins. No extra usage, no API key, no paid API.
- Nothing new on GitHub: no issues, pushes, pull requests, comments or invitations without asking. One of the `gh` logins on this PC is a work account. Never write with it, and never run `gh auth switch`.
- Never approve a trust or permission question of a CLI for the person.
- Tests run on a hidden desktop with posted messages. They never use the person's mouse, keyboard, clipboard or real keys.
- A running `meeting-copilot.exe` can belong to the person. Stop only programs you started.
- The Electron app (`src/`, `native/`, `tests/`) and the checkout `D:\meeting-copilot` (landing page) stay as they are.
- Before any push: scan for keys, accounts and personal data. The repository is public.

## Only with a clear yes of the person

Remove `%TEMP%\copilot-live`, `cook/live/data*` and the finished worktrees. `cook-button` goes last, because it holds the shared build folder.
