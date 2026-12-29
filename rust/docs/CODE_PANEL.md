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

Right-click a session to **Rename session** or **Delete session…**. Assistant tabs follow the session name, with the ticket title used for an unnamed ticket session. Shell tabs retain their own titles. Deleting a session requires confirmation. It leaves the original folder in place and checks isolated worktrees before removal.

**Changes** lists the current checkout’s tracked changes against HEAD and its untracked paths. Isolated sessions also show committed changes from the merge base. The session bar reports CLI process state. An explicit bell or terminal notification requests attention. A process exit carries no claim about task success.

Commit Bird checkpoints tab IDs, kinds, groups and selection in `terminal-layout.json` as tabs open, change or close. The window layout keeps split orientation, order and sizes. Closing a tab or a session ends its processes. Closing the app with idle shells keeps them available. If a program is running, choose **Keep terminals running** to leave it working or **Stop and quit** to end all shells and their children.

Each tab has a local helper that owns the PTY, process tree and terminal emulator. Reopening the app after a disconnect or desktop crash reattaches to the same shell, current directory, running jobs, CLI conversation, screen and up to 10,000 lines of scrollback. The helper accepts a single desktop connection over loopback. A private file under `terminal-services` in the local profile holds a random connection key and the tab’s original scope. Startup checks the project, folder, session and terminal kind before reattaching. Keep the profile private. Commands, terminal output and generated titles stay out of the layout files. No command is replayed.

A machine shutdown or stopping the helper ends live processes and clears their in-memory screens. Tabs still reopen in their groups. **Reopen** starts a fresh process in the validated project or worktree. **Resume chat** opens the Claude Code or Codex conversation picker after the normal subscription check. Several tabs can share one checkout, so Commit Bird never guesses which conversation is yours.

### Isolated project sessions

`ProjectFolder.folder` remains the registered project path. `ProjectFolder.path()` selects the working directory for terminals, prompts, path copying and diffs. An isolated folder records its parent branch, starting commit and worktree under `<app data>/parallel/<session UUID>`. Restoration validates the path against that UUID. The generated local branch is `commit-bird/session-<UUID>`. Renaming the session has no effect on Git refs. Only the ticket branch type is accepted by the push command.

**Merge into parent branch** reviews a local merge. Diverged branches use a disposable detached worktree to check for conflicts on older Git versions. The merge requires both clean checkouts, the original parent branch and the two reviewed commits. Divergent histories get a merge commit in the temporary checkout. The parent advances with a fast-forward only. Changes made during review require a new review.

After merge or confirmed close, the app checks that all session commits reached the parent and refuses to discard changed, untracked or ignored files. It stops the selected terminals, repeats the checks, removes the registered worktree without force, then retires only its generated branch using the expected commit ID. A failed check retains the workspace. If a user already removed the worktree externally, closing forgets the session without changing any ref.

On Windows, CLI detection tries PATH and normal installer locations first. It also checks for bundled CLI executables in the Codex and Claude desktop installations. A missing tool leaves the shell and any installed tool available. After installing a CLI, choose **Check again**.

## Ticket sessions and Git

For work tracked by an approved ticket, Code creates a folder with `TICKET.md` and one Git worktree for every repository the ticket changes. The original checkouts stay on their existing branches.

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

### What Git may do

See the [command definitions](../crates/platform/src/git/proc.rs), [ticket lifecycle](../crates/platform/src/git/session.rs) and [parallel merge checks](../crates/platform/src/git/parallel.rs). Review any change that expands the set of allowed operations.

Only the temporary merge checkout uses a non-fast-forward merge or abort. The only ref deletion is the merged project session branch at its verified tip. The worktree workflow never force-pushes or resets the parent checkout. The `+` in the fetch moves only the copy of the remote branch. Tests hold the exact list.

Git runs without stdin and with bounded runtime and output. On Windows the process tree is managed with a job object. A patch over the limit is cut and `Patch::cut` says so. Git never asks a question: no terminal, no askpass, no window of the Git Credential Manager. `GIT_...` variables that point git elsewhere or print what it sends are removed. The hooks of a repository (`post-checkout` for a new worktree, `pre-push`) run as they do for the person.

### Signing in

The draft checks Git’s effective fetch and push destinations when showing the preview and before contacting the remote. Each must resolve to one URL for the reviewed repository. An additional push URL, an embedded HTTPS login or a different repository stops the push. The check leaves Git configuration unchanged. Only isolated tests recognize the local bare repositories of the fixtures.

SSH remotes use the person's own key. The preview explains this when the push uses SSH. For https on github.com, give `GitHubAccess { gh, token }`. The call then has

```
-c credential.https://github.com.helper=
-c credential.https://github.com.helper=!"$COMMIT_BIRD_GH" auth git-credential
```

and `GH_TOKEN` in the environment of that one fetch or push. The first line switches off the person's helpers for this host and this call; other hosts keep theirs and never see the token. The active account of `gh` is not switched.

### Limits

- Files git does not track, such as `.env`, are not in a new worktree.
- Submodules are not filled, and git does not remove a worktree that has them filled.
- The base branch cannot be chosen yet, and a deleted worktree cannot be made again on its old branch.
- The pre-push hook of a repository can read `GH_TOKEN` during a push over https, as it can read the person's other credentials.
- An SSH key with a passphrase needs the SSH agent. Without it the call ends at the timeout.
- A repository with very long file names needs a short sessions folder: git for Windows stops at 260 characters unless `core.longpaths` is on.

## Terminal

Each tab uses a [terminal helper](../crates/term/src/service.rs). A reconnect and a fresh shell have different effects on running work. See [direct terminals](#direct-project-terminals) before stopping a helper.

### Safety

- [CLI launches](../crates/term/src/cli.rs) use fixed instructions referring to `TICKET.md` or `FINDINGS.md`. User text and repository content stay out of shell command construction. The [launcher](../crates/term/src/launch.rs) passes paths separately.
- Planning uses Claude Code plan mode or Codex read-only mode. Work uses Claude Code default permissions or Codex workspace-write with on-request approvals. Keep interactive confirmation available.
- [Environment filtering](../crates/core/src/child_env.rs) removes app settings and named service secrets. A general interactive shell can still inherit the user's own credentials. Git and GitHub commands have additional filters.
- Treat terminal output as untrusted. Keep titles and links as text and block clipboard writes through OSC 52. Review multiline pastes because a newline can execute a command.
- Terminal lifetime belongs to the helper. Closing a window or losing the desktop connection can leave work running. See [reconnecting](../../docs/commit-bird-workspace.md#picking-up-where-you-left-off).

### The review run

Review runs use a disposable folder containing `REVIEW.md` and patches under `diffs/`. Claude Code gets Read, Grep and Glob without project hooks or MCP servers. Codex uses a read-only sandbox with search, connectors, plugins and hooks disabled. Read-only execution still requires care with sensitive inputs. See [scope, cleanup and posting checks](PULL_REQUESTS.md#the-review).

### Meeting assistant

[Meeting requests](../crates/term/src/meeting.rs) use the selected Codex or Claude Code sign-in with project tools disabled. They can include meeting text and images. A CLI that cannot enforce these restrictions should fail closed. Check [arguments](../crates/term/src/cli.rs) and [child environment](../crates/term/src/environment.rs) when upgrading either CLI.

### Windows console behavior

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

### Pair programming

See [pair review and handoff](PULL_REQUESTS.md#optional-pair-programming). Inspect the receiving session before pasting a response. An interactive terminal may be waiting at a confirmation prompt.

### Recovery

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

After an interrupted start, inspect existing folders and run `git worktree list` from the repository before taking any cleanup action. Preserve local edits and unpushed commits.

### Verification

Run the [desktop suite](../TESTING.md#windows-regression-suite) for `direct`, `layout`, `subsessions`, `terminal`, `code` and `pulls`. The local doubles exercise the app workflow. Check real CLI sign-in and OS-specific console behavior separately.
