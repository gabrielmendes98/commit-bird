# Code panel

## Personal coding subscriptions

Before opening a coding assistant or handing off instructions, Commit Bird checks the selected CLI's signed-in account. Use `codex login` with an eligible paid personal ChatGPT account or `claude auth login` with Claude Pro or Max. If the check fails, confirm the login and connection, then retry. A provider API key alone cannot unlock this path. Meetings, local tickets and ordinary shell tabs are independent of this check.

For a ticket with pair review, confirm the proposed handoff. The app rechecks the checkout and reviewed commit before sending work back to the author. If the branch or commit changed, inspect the changes and refresh the review. CLI approval prompts still require your decision.

## Desktop controls

**Code** is always available from the sidebar outside Meeting focus. Use **Ctrl+K** and search for a local project to open its folder directly. **F11** toggles fullscreen and **Shift+F11** hides navigation. These shortcuts work while a terminal has focus.

Use **Sessions** in the sidebar or search for a session name or ticket number in **Ctrl+K**. A project row opens its last selected session for that repository. A session row opens that specific session. Changing boards clears the selected terminal but keeps the links to other work in the same local profile. Reopening a session selects its last tab without relaunching a CLI. If the folder or ticket has changed, check the original project or board before opening a new session.

Use the two controls beside **+** to place terminals side by side or stack them. Splitting one tab adds a shell. With two or more tabs, the active tab shares the space with another tab in the same session. Click a pane to focus it, drag the divider to resize it and select the active split control to return to one pane.

From a saved meeting, open the code action beside an unfinished task. Review the text and destination before opening Codex or Claude Code. **Review and paste** requires confirmation. The app keeps the instructions in memory for the new tab. When you confirm, it checks that the same terminal is active and a program is running in its shell. If the assistant exits during review, reopen the action in a new tab. You can also copy the text or review a ticket draft.

## Direct project terminals

**Projects → Open in Code** works without a ticket. If there are multiple local repositories, choose a folder. Check its path before starting Codex, Claude Code or a shell. The terminal starts in the folder itself, including an ordinary folder without Git. Any edits there affect the local files and current checkout.

Direct terminals use the same tabs, keyboard shortcuts, confirmation prompts and process cleanup as ticket sessions. The **+** in the tab strip opens another shell or CLI. **New session** creates a named group of terminals under the current folder. Each group owns a separate session ID and restores its own tabs and split layout. New sessions default to **Isolated workspace** when the original checkout is on a local branch with a commit. **Shared** uses the original checkout, including uncommitted changes and the active Git branch. Ordinary folders and unborn branches support Shared. Reopening the project returns to its last selected group.

A new project starts with **New session**. An unnamed session gets a short local title from its first suitable Codex or Claude Code request. For example, “Could you please fix checkout retries?” becomes **Fix checkout retries**. Only the label is saved for naming. No additional assistant request is made. The app skips shell tabs, slash commands and obvious secrets. Give a session a name up front to opt out. The Git branch and folder stay unchanged.

Previously saved tabs keep their names, including **Main**. Use the Code session menu to switch, rename or close a group. The sidebar and **Ctrl+K** can also open named sessions. Closing the last tab leaves an empty launcher. Confirming **Close session** stops only the group's terminals. The original shared folder always stays in place. An isolated session must pass the cleanup checks below.

**Changes** lists the current checkout’s tracked changes against HEAD and its untracked paths. Isolated sessions also show committed changes from the merge base. The session bar reports CLI process state. An explicit bell or terminal notification requests attention. A process exit carries no claim about task success.

Commit Bird checkpoints tab IDs, kinds, groups and selection in `terminal-layout.json` as tabs open, change or close. The window layout keeps split orientation, order and sizes. Closing a tab or a session ends its processes. Closing the app with idle shells keeps them available. If a program is running, choose **Keep terminals running** to leave it working or **Stop and quit** to end all shells and their children.

Each tab has a local helper that owns the PTY, process tree and terminal emulator. Reopening the app after a disconnect or desktop crash reattaches to the same shell, current directory, running jobs, CLI conversation, screen and up to 10,000 lines of scrollback. The helper accepts a single desktop connection over loopback. A private file under `terminal-services` in the local profile holds a random connection key and the tab’s original scope. Startup checks the project, folder, session and terminal kind before reattaching. Keep the profile private. Commands, terminal output and generated titles stay out of the layout files. No command is replayed.

A machine shutdown or stopping the helper ends live processes and clears their in-memory screens. Tabs still reopen in their groups. **Reopen** starts a fresh process in the validated project or worktree. **Resume chat** opens the Claude Code or Codex conversation picker after the normal subscription check. Several tabs can share one checkout, so Commit Bird never guesses which conversation is yours.

`ProjectFolder` is separate from stored `CodeSession` worktrees. It uses `Task::Open` with the CLI's usual interactive permissions and no initial prompt. Opening a terminal never generates a ticket, writes `TICKET.md` or updates the board. A meeting action can target a named project session directly.

### Isolated project sessions

`ProjectFolder.folder` remains the registered project path. `ProjectFolder.path()` selects the working directory for terminals, prompts, path copying and diffs. An isolated folder records its parent branch, starting commit and worktree under `<app data>/parallel/<session UUID>`. Restoration validates the path against that UUID. The generated local branch is `commit-bird/session-<UUID>`. Renaming the session has no effect on Git refs. Only the ticket branch type is accepted by the push command.

**Merge into parent branch** reviews a local merge. Diverged branches use a disposable detached worktree to check for conflicts on older Git versions. The merge requires both clean checkouts, the original parent branch and the two reviewed commits. Divergent histories get a merge commit in the temporary checkout. The parent advances with a fast-forward only. Changes made during review require a new review.

After merge or confirmed close, the app checks that all session commits reached the parent and refuses to discard changed, untracked or ignored files. It stops the selected terminals, repeats the checks, removes the registered worktree without force, then retires only its generated branch using the expected commit ID. A failed check retains the workspace. If a user already removed the worktree externally, closing forgets the session without changing any ref.

On Windows, CLI detection tries PATH and normal installer locations first. It also checks for bundled CLI executables in the Codex and Claude desktop installations. A missing tool leaves the shell and any installed tool available. After installing a CLI, choose **Check again**.

For a reproducible Windows test, run `python e2e/hidden_desktop_direct.py target/debug/commit-bird.exe target/debug/commit-bird-mock.exe` from the Rust directory. Build `commit-bird-fake-cli.exe` alongside the mock first. The test uses disposable folders, real shells and local CLI stand-ins.

Run `python e2e/hidden_desktop_layout.py target/debug/commit-bird.exe target/debug/commit-bird-mock.exe` to test the keyboard shortcuts, meeting handoff, panes and session restoration using the same fixtures.

Run `python e2e/hidden_desktop_subsessions.py target/debug/commit-bird.exe target/debug/commit-bird-mock.exe` to exercise sidebar resizing, session management, restart and cleanup.

## Ticket sessions and Git

For work tracked by an approved ticket, Code creates a folder with `TICKET.md` and one Git worktree for every repository the ticket changes. The original checkouts stay on their existing branches.

| Part | Where | What it does |
|---|---|---|
| Names, plan, `TICKET.md`, records | `commit-bird-core::workbench::sessions` | Pure: files only, no process |
| Git | `commit-bird-platform::git` | Starts git, reads its answers |
| Check, create, push, close | `commit-bird-platform::git` (`session.rs`) | Joins the two |

Everything in `commit-bird-platform::git` blocks. Call it from the workbench runtime with a `Cancel`.

### From a ticket to a session

1. `sessions_root(&settings, data)` gives the folder for all sessions. It is `sessions_folder` of the workbench settings when set (a full path), else `Commit Bird/sessions` in the home folder, or in the data folder when `COMMIT_BIRD_DATA_DIR` is set.
2. `plan_session(&ticket, project, &root)` says what will be made, or every `Problem` in plain words: not approved, no Change repository, a repository that is not on this PC, a folder that exists already, a path that is too long. Nothing is made.
3. `check_plan(&git, plan, access, &cancel)` looks at the repositories with git, fetches the default branch and fills in where the work starts. `plan.notes` has one line for each thing the person should know. Show the plan and the notes before the next step.
4. `create_session(&git, &plan, &mut store, &cancel)` makes the folder, the worktrees one after the other, `TICKET.md` and the record.

The folder is `<root>/ticket-<number>-<slug>/`, with one folder per Change repository, named after it. The branch is `ticket-<number>-<slug>`, where the number is that of the GitHub issue when the ticket is shared, else the local one. When the repository or its remote has such a branch already, the new one ends in `-2`, `-3` and so on, and a note says so.

`TICKET.md` has the ticket as clearly marked data, the repositories with their folders, and fixed rules: work only in the Change folders, commit on the branch that is checked out, do not push, do not open pull requests. The meeting excerpt is in it only when `include_excerpt` is set. Reference repositories are listed with their path and not copied.

**Where the work starts.** The first of these that exists on the remote: the default branch the clone knows (`origin/HEAD`), `main`, `master`, the branch the project remembers. What is checked out does not matter. When the fetch does not work (no network, no access, no remote) the last known copy on this PC is used, then a local branch. The note then says why, and from which branch and commit the work starts.

**When a start fails.** The worktrees made by this call are removed again when they are clean, then the empty folder. `StartError` names the repository and lists what is left. The new branches stay, because the app never deletes a branch. A cancel is looked at between the repositories and not in the middle of a checkout.

**A second start** of a ticket with an open session gives `Started::Existing`. Two starts at the same moment, also from two programs, are kept apart by a lock file per ticket: one makes the session, the other gets it or reads that the ticket is being started.

### Records

`SessionStore::new(dir)` keeps one `sessions/<id>.json` per session, written atomically, with `"version": 1`. A file that cannot be read, or that a newer version wrote, is reported by `load`, stays as it is, and blocks a new session for its ticket. `update(id, |session| ...)` changes a stored session; `claim(ticket_id)` is the lock for longer work.

### Pushing and closing

`push_tree` pushes the branch of one worktree to the branch of the same name on `origin`. It refuses when another branch is checked out or there is no new commit. Drafts call `push_reviewed_tree` with the commit shown in the dialog. A change before the push stops it. Git receives the exact commit ID as the source of the refspec, so a later change to the local branch cannot include unseen work. The pre-push hook still runs and receives that ID as its local ref. Nothing tries again by itself: after a timeout, a cancel or a lost connection `GitError::push_unknown()` is true, and the remote has to be read before a second try.

`check_close` gives one `TreeState` per worktree:
- `Gone`: the folder was deleted by hand.
- `Removable { ignored }`: everything is committed and pushed, or nothing was done. `ignored` are files git ignores, such as `.env`. They are deleted with the folder, so show them before the confirm.
- `Stays { reason }`: files that are not committed, commits that are not pushed, another branch, an original repository or a drive that is not there.

`close_session` takes what the person saw, looks again, and removes only worktrees that are still removable, show no new ignored file and are not in use by a program. Close the terminals of the session first. A session is closed when no worktree is left. Its record, its branches and an edited `TICKET.md` stay.

Commits count as pushed when the remote branch or the remote base branch (as last fetched) has them, or when they are the head of the pull request in the record.

### What git may do

`git/proc.rs` is the only file that starts git. It takes an enum, and these are all its shapes. `<commit>` is always a full id, `<branch>` a checked name, `<path>` a full path.

```
git --version
git worktree list --porcelain
git worktree add --no-track -b <ticket or project session branch> <path> <commit>
git worktree add --detach <temporary path> <commit>
git merge --no-ff --no-edit --no-autostash --no-overwrite-ignore --no-stat (--no-commit | -m <generated message>) <commit>
git merge --abort
git diff --name-only --diff-filter=U -z --
git merge --ff-only --no-edit --no-autostash --no-overwrite-ignore --no-stat <commit>
git update-ref -d refs/heads/commit-bird/session-<UUID> <expected merged commit>
git worktree remove <path>
git fetch --no-tags --no-recurse-submodules --no-auto-maintenance --no-write-fetch-head origin +refs/heads/<branch>:refs/remotes/origin/<branch>
git status --porcelain=v2 --branch -z --untracked-files=normal --ignore-submodules=none --ignored=no|traditional
git rev-parse --verify --quiet HEAD^{commit} | refs/heads/<branch>^{commit} | refs/remotes/origin/<branch>^{commit}
git rev-parse --verify --quiet --symbolic-full-name refs/remotes/origin/HEAD
git merge-base <commit> <commit>
git rev-list --count <commit>..<commit>
git log -z --format=... --no-color --no-decorate --no-show-signature --encoding=UTF-8 --max-count=<n> <commit>..<commit> --
git diff --numstat -z <diff options> <commit>..<commit>|HEAD --
git diff --patch --unified=3 <diff options> <commit>..<commit>|HEAD --
git remote get-url --all origin
git remote get-url --push --all origin
git push --porcelain --no-follow-tags --recurse-submodules=no origin <full commit ID>:refs/heads/<ticket branch>
```

Before each of them except `--version`: `--no-pager -c core.fsmonitor=false`, and `-c core.quotePath=false` for reads. The diff options are `--no-ext-diff --no-textconv --no-color --find-renames --submodule=short --ignore-submodules=none --src-prefix=a/ --dst-prefix=b/`.

Only the temporary merge checkout uses a non-fast-forward merge or abort. The only ref deletion is the merged project session branch at its verified tip. There is no command for checkout, switch, reset, clean, stash, commit, rebase, changing settings or force-pushing. The `+` in the fetch moves only the copy of the remote branch. Tests hold the exact list.

Every call has no window and no stdin, a timeout (60 seconds for reads, 3 minutes for a fetch, 15 minutes for a worktree or a push), an output limit of 4 MB and a job object that ends git with everything it started. A patch over the limit is cut and `Patch::cut` says so. Git never asks a question: no terminal, no askpass, no window of the Git Credential Manager. `GIT_...` variables that point git elsewhere or print what it sends are removed. The hooks of a repository (`post-checkout` for a new worktree, `pre-push`) run as they do for the person.

### Signing in

The draft checks Git’s effective fetch and push destinations when showing the preview and before contacting the remote. Each must resolve to one URL for the reviewed repository. An additional push URL, an embedded HTTPS login or a different repository stops the push. The check leaves Git configuration unchanged. Only isolated tests recognize the local bare repositories of the fixtures.

SSH remotes use the person's own key. The preview explains this when the push uses SSH. For https on github.com, give `GitHubAccess { gh, token }`. The call then has

```
-c credential.https://github.com.helper=
-c credential.https://github.com.helper=!"$COMMIT_BIRD_GH" auth git-credential
```

and `GH_TOKEN` in the environment of that one fetch or push. The first line switches off the person's helpers for this host and this call; other hosts keep theirs and never see the token. The active account of `gh` is not switched.

That `gh auth git-credential get` answers from `GH_TOKEN`:
- [`gitcredential/helper.go`](https://github.com/cli/cli/blob/v2.62.0/pkg/cmd/auth/gitcredential/helper.go): `get` takes the active token of the host. When it comes from a `..._TOKEN` variable the user is `x-access-token`. `store` and `erase` do nothing.
- [`go-gh/pkg/auth/auth.go`](https://github.com/cli/go-gh/blob/trunk/pkg/auth/auth.go): for github.com `GH_TOKEN` is read first.
- [`gh help environment`](https://cli.github.com/manual/gh_help_environment): `GH_TOKEN` comes before stored credentials.
- [`gitcredentials`](https://git-scm.com/docs/gitcredentials): an empty helper resets the list, `!` starts a shell line, and a setting can be for one address.

### Limits

- Checked with real git on temporary repositories and a small stand-in for `gh`. Not yet with GitHub or the real `gh`.
- Files git does not track, such as `.env`, are not in a new worktree. The plan says so.
- Submodules are not filled, and git does not remove a worktree that has them filled.
- The base branch cannot be chosen yet, and a deleted worktree cannot be made again on its old branch.
- The pre-push hook of a repository can read `GH_TOKEN` during a push over https, as it can read the person's other credentials.
- An SSH key with a passphrase needs the SSH agent. Without it the call ends at the timeout.
- A repository with very long file names needs a short sessions folder: git for Windows stops at 260 characters unless `core.longpaths` is on.

## Terminal

Status: library, crate `commit-bird-term` in `rust/crates/term`. The automated tests use the real shells of one Windows 10 PC (build 19045) and a fake CLI. The real ones were tried by hand on 2026-12-19 in Windows PowerShell: Claude Code 2.1.353 (plan, work, review) and Codex 0.179.0-alpha.5.1 of the desktop app (start in a terminal, review).

Built on `portable-pty` (the pseudo console) and `alacritty_terminal` (the screen). The crate docs have a short example with the snapshot and the events.

### What it gives the app

- `shells() -> Vec<Shell { id, name, program }>`: Windows PowerShell, PowerShell 7, Command Prompt, Git Bash, only those that are there. Git Bash is found beside git, never by its name: the `bash.exe` in System32 starts WSL. Looks at files, starts nothing.
- `find_cli(Cli::ClaudeCode | Cli::Codex) -> Option<PathBuf>`: PATH, then the folders of the installers, then the newest `codex.exe` in `%LOCALAPPDATA%\OpenAI\Codex\bin\<build>`, where the desktop app of Codex keeps it. With `COMMIT_BIRD_DATA_DIR` set only `COMMIT_BIRD_CLAUDE` and `COMMIT_BIRD_CODEX` count, so an automated run cannot reach a real CLI.
- `Session::start(Start, events) -> Result<Session, StartError>`: a shell in a folder, with a CLI in it when `Start::run` is set. Call it from a worker. Every other call returns at once and may come from the UI thread.
- `Session`: `write`, `key`, `paste`, `focus`, `wheel`, `resize`, `scroll`, `scroll_to_bottom`, `select_start`, `select_word`, `select_line`, `select_extend`, `select_all`, `select_clear`, `selected_text`, `snapshot`, `generation`, `title`, `exit`, `is_running`, `processes`, `kill`, `set_palette`. Dropping a session ends it.
- `Event { Changed, Title, Bell, Exited { code, killed } }` through one callback: at most one `Changed` per frame (60 a second), the last change is always told, `Exited` is the last event.
- `Snapshot`: rows of `TextRun { column, columns, text, style }`, the cursor, the scroll position, the modes and a `generation`. A wide character is a run of its own with two columns, so every run is drawn at its own column. Colours are names (`Default`, `Indexed`, `Rgb`); the palette belongs to the UI.
- `HeadlessRun { cli, kind, cwd, timeout, output_limit }.run(&Cancel) -> Result<String, RunError>`: one review without a terminal.
- `MeetingRun { cli, text, images, model, timeout, output_limit }.run(&Cancel) -> Result<String, MeetingError>`: one answer of Codex for the meeting assistant.

### Safety

- Nothing from a ticket, a repository or a meeting is part of a command line. A CLI gets one of two fixed sentences that name `TICKET.md`, the review one that names `REVIEW.md` and `diffs`. `Run` has no field for any other text.
- The path of the CLI and the folder are not written into the line of the shell either. They go through environment variables that the line names and removes, so a folder called `a & b`, `100%` or `it's` needs no escaping.
- The CLI starts in the folder of the session or not at all. The line goes there once more after the start-up files of the person, which can have left it. Windows PowerShell does not even start in a folder with `[` in its name.
- The questions of the CLI stay on. Plan: `--permission-mode plan` (Claude Code), `--sandbox read-only --ask-for-approval on-request` (Codex). Work and Open: `--permission-mode default`, `--sandbox workspace-write --ask-for-approval on-request`. These are named because Claude Code starts in its auto mode without the flag since version 2.1.283, where a classifier answers instead of the person. A test lists every argument vector and looks for the words that switch questions off.
- The Codex of the desktop app gets `--no-daemon` in a terminal: it has no background server and refuses to start without the flag. Others do not get it, because older versions do not know it.
- The variables of the app (`COMMIT_BIRD_*`, `AGENT_*`, `STT_*`, `COMMIT_BIRD_*`) reach neither the shell nor the CLI nor the review, so its API keys stay in the app. `OPENAI_*`, `GROQ_*`, `ANTHROPIC_*`, `GH_TOKEN` and `GITHUB_TOKEN` are the person's and go on.
- Processes start in two modules only: `session.rs` and `headless.rs`. A test looks for others.
- Each session is in a job object: ending it ends everything started in it, also after a crash of the app, and all of it runs below normal priority. The console host of Windows, which does most of the work of heavy output, is in it too.
- Programs cannot read or write the clipboard (OSC 52). Titles are plain text of at most 200 characters. The address of a link is given as plain text and never opened.
- A paste loses its control characters except tab and new line. In a shell every line but the last runs at once, so the UI should ask before it pastes several lines.

### The review run

Claude Code runs with `-p`, JSON output, the tools Read, Grep and Glob, no MCP servers, and without the settings of the project, because hooks in a repository would run even in a folder nobody trusted. Codex runs `exec` with the read-only sandbox, without the person's own configuration, its rules and web search, and writes its last message to a file. No window, a timeout, an output limit, a cancel, and nothing is left running afterwards.

`cwd` should hold only `REVIEW.md` and `diffs`. The sandbox of Codex limits writing, not reading.

Two more things are named for Codex. On Windows `windows.sandbox`: Codex takes it from the person's configuration, which a review leaves out, and without it every command waits for an approval that nobody can give. It is the value of the person when there is one, else `unelevated`, which needs no administrator. And `features.apps`, `features.plugins` and `features.hooks` are off: the connectors of the ChatGPT account (267 tools on the PC of the tests) are outside of the sandbox, and a diff is written by others. A Codex that does not know one of these names refuses to start.

### The meeting run

`MeetingRun` is for the assistant (`app/src/codex.rs`), not for code. It shares the process handling of the review and nothing else: there is no repository, no `REVIEW.md` and no terminal.

- What was said can contain instructions, so Codex gets no tool at all. Besides what the review switches off, these are off: `multi_agent`, `image_generation`, `shell_tool`, `unified_exec`, `code_mode_host` and `view_image`. With the real Codex 0.179.0-alpha.5.1 no tool ran, also not on a direct order or on one hidden in the transcript. If an event of a tool comes anyway, the answer is dropped. A version that does not know one of the names refuses to start, and the app says that it is too old.
- The text goes over stdin between two lines with a random name, never in an argument. Pictures are files in a folder of the run, which is gone afterwards, also after Stop, a timeout and quitting.
- Every `OPENAI_*` and `CODEX_*` variable stays out, except where Codex keeps its files and certificates. So a key on the PC never pays for an answer.
- Codex drops a picture it cannot read and answers without it. The app checks the picture before.
- Errors are sentences of ours. The text of the CLI is never shown, because it can repeat what was said.

### What to know

- The console of Windows can drop lines when a program writes faster than it draws. This is so in every terminal that uses it. Do not count lines of a terminal, and write what must be complete to a file.
- A program with a window that is started from the terminal (`code .`, or a browser that opens for a sign-in when none was running) is in the job too and ends with the session. `processes()` says what is still open: ask before closing.
- A terminal keeps 10 000 lines. A line costs 24 bytes per column, so a full terminal of 120 columns uses about 30 MB.
- On Windows AltGr arrives as Ctrl and Alt. When the system gives a character for the key press, `write` it and do not call `key`.
- Windows PowerShell drops typed text when its prompt is exactly as wide as the terminal. This is its line editor, and one column more or less is enough.
- A size that comes in the first moment of a terminal waits for the first text of the shell, two seconds at most. So the UI can start a terminal and give it its real size at once. Without the wait the console kept the old height for its programs in about four of ten terminals: `less` drew too few rows and dropped the first keys.
- Seen once and not explained: a line that a test typed into Git Bash right after a new size stood at the prompt and did not run. 200 more tries, and 200 on the console without this crate, did not show it again.
- `less` can hang at its end, and with it `git log` and `git diff`. It takes three things: PowerShell or Command Prompt started it, the terminal changed its size while it was open, and no arrow key was pressed between that and `q`. It then leaves its screen but never ends, so no prompt comes. The cause is the `less` of Git (seen with Git 2.35.1) in the pseudo console of Windows 10: the same happens there without the session and the screen of this crate. A console window and Windows Terminal were not tried. What a person does: press an arrow key before `q`. When it hangs already, no key helps: close the terminal and open a new one. Git Bash does not have the problem. The app does not press the key for the person, because in a shell the same key means something else.
- Other systems than Windows have the code, but it was neither compiled nor tested. There is no job object there; the process group is ended instead.

### The console of Windows 10

Between a program and the screen sits the console of Windows. It draws a screen of its own and sends on what changed there. This is what arrives from build 19045. A test prints it, so it can be looked at on another version. Windows 11 was not tried.

| A program sends | What arrives |
| --- | --- |
| Title, bell, cursor shape | As sent. The title starts as the path of the shell |
| Bold, italic, underline, strikethrough, 24-bit colours | As sent. Bold text in the default colour is also bright white (`Indexed(15)`) |
| Inverse | Black on white (`Indexed(0)` on `Indexed(7)`), not the `inverse` flag |
| Colours 16 to 255 | The same colour as `Rgb` |
| Dim, links (OSC 8) | Plain text, without the style or the address |
| Marked pastes, focus | The mode is seen. The way back is closed: of a paste only the text reaches the program, and it is not told about the focus |
| Alternate screen, application cursor, mouse | Never seen: `Modes` says false. The program itself works, with the keyboard |
| A wrapped row | Ends like a line. A row that is full to its last column therefore counts as wrapped, as in xterm.js, except when it ends with the frame of a box. A line exactly as wide as the terminal is copied together with the next one |

What follows for the UI:
- A light theme needs a colour 15 that can be read on its background.
- The wheel scrolls the scrollback also in a pager or an editor, because the terminal does not know that one is open. For the same reason the pages of a pager stay in the scrollback.
- In `less` (`git log`, `git diff`) the arrow keys work through four variables the session sets (`LESS_TERMCAP_ku` and so on). Home and End do nothing there, `g` and `G` do.

### Not tested

- Windows PowerShell and Command Prompt with the start-up files of a person. The tests start them without, and Git Bash with a profile in a temporary folder.
- PowerShell 7, because the PC of the tests has none. It gets the same line as Windows PowerShell.
- The answers of a person to the real Codex in a terminal (trust, approvals), a Codex installed by npm or by its own installer, and a real Codex in Command Prompt or Git Bash.

### Measured

On the PC of the tests (16 threads, Windows 10), with `cargo test -p commit-bird-term -- --nocapture`, three runs in a row while other builds ran now and then. The terminals are 160 by 30.

- Two terminals that write without a pause, both drawn at every change: a thread that sleeps 10 ms wakes 0.5 to 1.0 ms late (median), 1.1 to 1.2 ms (99th percentile), 1.7 to 5.1 ms (worst of about 750). Without them: 0.9 to 1.0, 1.1 and 1.1 to 1.2 ms. In an earlier run beside heavier work of other programs the 99th percentile was 11 ms with the terminals and 18 ms without.
- `snapshot()` took at most 2.2 ms during the heaviest output, 9 ms once in that earlier run.
- 200,000 lines, written one by one, take 30 to 38 s in every shell. The terminal keeps the last 10,000, with no line missing among them.
- A resize with a full scrollback shows after 17 to 26 ms.
- `kill()` returns in less than 0.3 ms, and the end follows in 5 to 34 ms while a program writes without a pause. Ctrl+C leads back to the prompt in 21 to 54 ms.

## The app side

Status: state, actions and workers, in `crates/app/src/workbench/code.rs` and `code/terminals.rs`. The page that draws them is in `crates/app/src/ui/code`.

Every step has three parts. `begin_*` looks at the state and gives a job or says why not. The job blocks on a worker of the workbench runtime. `finish_*` writes down what happened. So everything but the glue in `impl Store` is tested without a window.

A worker never changes the session store of the app. It gets a clone, and afterwards the app loads the files again and publishes them. While a worker makes or closes the session of a ticket, the ticket is locked: every other change of its record is refused with a sentence.

### What the page reads

`state.workbench.code` is a `CodeState`. It is cloned for every frame, so it holds no live terminal.

| Field | What it is |
|---|---|
| `ticket`, `current()` | The ticket on the page, and its open session if there is one |
| `setup` | Only without a session: phase, checked plan with notes, problems each with a `fix`, `error`, folders that are `left`, the chosen shell and CLI, `include_excerpt`, how many folders are `made`, `cancelling`. `can_start()` switches the two start buttons |
| `tabs`, `active` | All terminals of all sessions; `tabs_of(session)` are those of one. `program` says that something runs in the shell, `starting` that there is nothing to draw yet |
| `work` | Per session the last read: branch, commits ahead, files with lines, files that are not committed, "No change needed here", an error per repository |
| `close`, `close_tab`, `quit` | The open questions. Texts: `close_running_text`, `close_tab_text`, `quit_lines` |
| `moves` | Tickets whose move to IN PROGRESS waits, runs or failed |
| `clis`, `shells` | What is installed |

### Drawing a terminal

- `store.terminal(tab)` gives the live `commit_bird_term::Session`. The view takes its snapshot and sends it keys. It never goes through an action.
- `store.on_terminal_output(tab, draw)` calls `draw` when there is something new, usually `view.update(cx, |_, cx| cx.notify())`. Keep what it returns in the view: dropping it ends the calls. `draw` must not change the store.
- `store.terminal_cursor(tab, inside)` is for the grid to say when it gets and loses the keyboard.

Output does not touch the state and does not notify the store. All terminals send into one channel that one task reads. A terminal has at most one output message waiting in it, so a flood cannot fill it. A view is called only while its tab is the one on the open page and Meeting focus is off. Titles are written twice a second at most. An event of a terminal that was closed or started again is dropped, because every start has a number.

Whether a program runs in a shell is not an event. The app counts the processes of each terminal once a second on a worker, while there are terminals. A shell alone is one process, Git Bash is two. A CLI counts as running for its first 15 seconds even when it was not seen yet.

### Where a terminal is drawn

GPUI draws a view again together with every view it lies in, so a terminal inside the workspace view would build the whole window for every piece of output. The view of the main window is a `Stage` (`ui/code/stage.rs`): it holds the workspace and, next to it, the terminals.

- The page puts `code::slot(view.into(), cx)` where a terminal goes. It fills its parent. A view without a slot is not drawn, and `code::is_shown(id, cx)` says so.
- `code::open_menu_at(id, position, entries, window, cx)` opens a menu of the kit in a terminal. Menus, dialogs and the message of the app lie over it.
- While a page has a slot, the workspace is drawn again only when something of its own changes: the store, the workspace view, or an entity that is drawn as a view, like the text fields. Any other entity must notify the workspace view when it changes. The select of the kit does that itself. Pages without a slot are drawn as before.
- A text field with the focus builds the workspace twice a second, because its cursor blinks.

`e2e/hidden_desktop_stage.py` proves it with a stand-in that draws with every frame. With `COMMIT_BIRD_KEEP_WORKSPACE=1` in an automated run every page is kept like this, so the other scripts check that no page misses a change.

### The view of a terminal

`ui/code/terminal.rs` draws one session and sends it text, keys and the mouse. The page needs little:

- `TerminalView::open(&store, tab, window, cx)` makes the view of a tab, and gives `None` while the tab starts. It hears of output, tells the store when it has the keyboard, and asks before it pastes. A tab that was started again has a new session and needs a new view.
- `code::slot(view.clone().into(), cx)` shows it. The slot sets the size, and the shell gets its columns and rows from that. A view without a slot takes no picture and draws nothing.
- `TerminalEvent::Tab(TabKey)` comes for Ctrl+Shift+T (`New`), Ctrl+Shift+W (`Close`), Ctrl+Page Up (`Previous`) and Ctrl+Page Down (`Next`).
- `window.focus(&view.read(cx).focus_handle(), cx)` gives it the keyboard, for example after another tab was chosen.
- `copy`, `paste` and `paste_now` are there for buttons.

With the keyboard in a terminal every key goes to the program, except those four, Ctrl+Shift+C and Ctrl+Shift+V, Ctrl+C while something is selected, and Shift+Page Up and Shift+Page Down. Text comes from Windows as characters, so accents, AltGr and input methods work. Ctrl+Enter reaches a program of Windows as a plain Enter. A paste of several lines always asks first: the console of Windows 10 removes the marks with which a shell could tell a paste from typing.

A row is laid out once (`grid.rs`) and found again when it moved. Frames and blocks are drawn by `boxes.rs` to the edges of their cells. A colour of the palette (`theme::terminal_palette`) is made lighter or darker when it could not be read on its background; a colour that a program mixed itself stays.

`e2e/hidden_desktop_terminal.py` types, pastes, selects, copies, scrolls and resizes with real shells. With `measure` as its last argument it prints the time of a frame, the CPU and the time from a key to its character. A still is made with `COMMIT_BIRD_TRIAL=<file> commit-bird --shot TERM --out <png> --size 1280x800`; the file is described in `ui/code/bench.rs`.

### The page

| File | What it draws |
| --- | --- |
| `page.rs` | Chooses: the ticket before the start, its session, or nothing. Keeps what the page remembers (`CodeView`) |
| `setup.rs` | The plan, its problems, and the bar at the bottom with "Create a plan" and "Start working" |
| `tabs.rs` | The tabs, the open terminal, how it ended, the menus of the session |
| `changes.rs` | The column with the commits and files of every repository, and the dialog with the changes of a file. Under 1100 px it takes turns with the terminal |
| `questions.rs` | The dialogs before a terminal, a session or the app ends. Called for every page, because Quit asks everywhere |

- A session has all the width of the window (`Frame::full_width`), so a terminal gets more columns. The terminal, "Create pull request" and the panel of the person end on one edge.
- The sidebar shows the open sessions. A ticket with a plan stands there with a ring while its page is open, and on every page while its folders are made (`places::code_sessions`).
- "No change needed here" is asked only of a repository without commits and without open changes. When it was set and work came later, the repository is still left out, and the column says so with Undo. What counts as ready for review did not change.
- The list of the changes is read again in the background when a program ends or a tab closes. While a button of the mouse is down on the column it keeps what it shows (`Changes::held`), so that no row moves away under a press. Refresh can be pressed during a read; it then reads once more.
- The line above "Create pull request" says how many commits go in and how many files are not committed. Without commits the button is off and the line says why.
- Nothing on the page moves by itself while a terminal is open: no spinner, no running clock, no text field. Each would build the whole window again.
- A tab keeps its view while it lives. The view of a tab that comes to the page gets the keyboard after that picture was made, not during it: a focus that moves while a picture is made is not told to the view.
- Terminal tabs keep a fixed width of 196 px and pin the close button to the right. Hover to read a truncated title. Tabs follow the title of a program at most twice a second. A program that changes its title all the time builds the page that often, and cmd does so for every line of a `for` loop (19 builds in ten seconds). Output without a new title builds nothing.
- `e2e/hidden_desktop_code.py` presses the buttons, and counts the builds during ten seconds of output in two tabs.

### Pair programming

Off until the switch under **Settings → Code and reviews** is on (`pairProgramming` in `workbench-settings.json`). Then a bar lies over the terminals of a session. `app/src/workbench/code/pair.rs` works out its step from what is there already, `pair_of`: nothing of it is stored but the reviews that were sent (`pairSent` in the session file).

1. **Review**: the review of the Pull requests page, by the CLI that did not write the code. It reads committed work; with an open pull request it reads the pull request, so the bar says when newer commits are not pushed.
2. **Send**: the findings go into `FINDINGS.md` beside `TICKET.md`, with our rules first and the words of the reviewer as a quote, and a new terminal of the author starts with a fixed sentence about that file (`Task::Fix`). It asks before it acts, as always. A `FINDINGS.md` that somebody wrote in is kept under another name.
3. **Review again** after the commit. After three rounds the person reads what is left and chooses to go on.

- Every step is a press. Nothing is posted, pushed or moved.
- The app never types into a terminal that is open. A CLI can wait at a question, and the console of Windows 10 takes out the marks of a paste, so letters of the message could say yes. With the author still open the app asks: close it and start a new one, or copy the message and paste it yourself.
- Who gets the findings is in the review, never guessed from the session, and it is never the reviewer. A review that names no author, or two, is not sent.
- A review that is older than the code is not sent.

### The move to IN PROGRESS

The ticket moves only after its session is written down. A local ticket moves at once. A shared one goes through `WorkbenchAction::MoveTicket`, with its write and the check of the owner. When another GitHub call runs, the move waits (`TicketMove::Waiting`) and follows when that call is done. A ticket that someone else has is not taken from them.

### Shortcuts

The everyday Ctrl shortcuts of the app are registered system-wide while the overlay shows or a window of the app is in front. They are released while the cursor is in a terminal: the workspace is in front, the Code page is open, Meeting focus is off, and the grid of the open tab has the keyboard. This is worked out anew each time and never stored, so it cannot be left over from a tab that is gone. The overlay in front always has its shortcuts. The other shortcuts stay as they are.

### Quitting

Quit shows the number of busy terminals on any page. The meeting is saved before the desktop releases the terminals. A system shutdown stops all terminal processes without a prompt.

### When something fails in the middle

| What | Then |
|---|---|
| The check is stopped or Meeting focus starts | `Failed` with the reason. After Meeting focus it runs again when the Code page is opened |
| The ticket or project changed after the check | The start is refused and the plan is checked again |
| A start is cancelled | The repository it is at is finished, then everything is taken away again. Nothing was started and the ticket did not move. The same plan can be started again |
| The second repository fails | What was made is taken away when it is clean. `error` and the message name every folder that is still there, and `left` lists them. The ticket did not move. While a folder is left, the next start says that it exists already |
| The session was made and the terminal does not open | The session stays and the ticket moves. The message says why, and "New terminal" tries again |
| No CLI is installed | The session opens with a shell, and a message says so |
| The chosen CLI is not installed, another one is | The setup page names it, with its install line. No other one takes its place. "Check again" looks without a new start of the app |
| The CLI ends within three seconds | It is not noted as an author of the changes, so it can still review them |
| The move fails | The session and its terminal stay. The message says that GitHub has the old state, or, when no answer came, that the move may have reached it. `RetryMove` tries again |
| Meeting focus starts while a move waits | It does not follow by itself later. It is offered again with `RetryMove` |
| Meeting focus starts while folders are made | They are finished and the session is written down. No terminal opens, and a shared ticket is offered to move after it |
| A repository cannot be read | Its row has the error, the others are shown |
| Closing cannot remove everything | The session stays open. The message names what stays, its folder and the reason |
| The app ends while folders are made | Git ends with it. Nothing was written down, so the next start says that the folder exists already. Move it away or delete it |

### Automated runs

With `COMMIT_BIRD_DATA_DIR` set, git has the data folder as its home (`gitconfig` in it is the only one), sessions are made in it, shells start without the files of the person, and only `COMMIT_BIRD_CLAUDE` and `COMMIT_BIRD_CODEX` count as CLIs. The commands start with `code-` (see `code_action` in `automation.rs`), and `terminal-text <n> <text>` types into a terminal. `state.json` has a `code` object with paths, names and states, never the content of a file or a terminal. `storeNotified` in it counts how often the store told the windows to draw.

Tests: `workbench::code::tests` (real git in a temporary folder, terminals without a process), `controller::tests` and `shortcuts::tests` (the everyday shortcuts). `e2e/hidden_desktop_code.py` runs the whole flow on a hidden desktop with a fake GitHub and a fake CLI:

```
python e2e/hidden_desktop_code.py target/debug/commit-bird.exe target/debug/commit-bird-mock.exe <an empty folder>
```

One script at a time on a PC: every automated app registers Ctrl+Alt+Shift+F24 for the whole PC, and the second one shows an error in its overlay instead. The work folder must be short (125 characters at most), or the paths of the sessions pass the 260 characters of Windows.
