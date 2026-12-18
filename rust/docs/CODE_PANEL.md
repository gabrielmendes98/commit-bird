# Code panel

## Sessions and git

A code session is the place where one approved ticket is worked on: one folder with `TICKET.md` and one git worktree for every repository the ticket changes. The person's own checkouts are never switched, cleaned or changed.

| Part | Where | What it does |
|---|---|---|
| Names, plan, `TICKET.md`, records | `copilot-core::workbench::sessions` | Pure: files only, no process |
| Git | `copilot-platform::git` | Starts git, reads its answers |
| Check, create, push, close | `copilot-platform::git` (`session.rs`) | Joins the two |

Everything in `copilot-platform::git` blocks. Call it from the workbench runtime with a `Cancel`.

### From a ticket to a session

1. `sessions_root(&settings, data)` gives the folder for all sessions. It is `sessions_folder` of the workbench settings when set (a full path), else `Meeting Copilot/sessions` in the home folder, or in the data folder when `COPILOT_DATA_DIR` is set.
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

`push_tree` pushes the branch of one worktree to the branch of the same name on `origin`. It refuses when another branch is checked out or there is no new commit. The pre-push hook of the repository runs. Nothing tries again by itself: after a timeout, a cancel or a lost connection `GitError::push_unknown()` is true, and the remote has to be read before a second try.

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
git worktree add --no-track -b <ticket branch> <path> <commit>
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
git push --porcelain --no-follow-tags --recurse-submodules=no origin refs/heads/<ticket branch>:refs/heads/<ticket branch>
```

Before each of them except `--version`: `--no-pager -c core.fsmonitor=false`, and `-c core.quotePath=false` for reads. The diff options are `--no-ext-diff --no-textconv --no-color --find-renames --submodule=short --ignore-submodules=none --src-prefix=a/ --dst-prefix=b/`.

There is no shape for checkout, switch, reset, clean, stash, commit, merge, rebase, a deleted branch, a setting or anything with force. The `+` in the fetch moves only the copy of the remote branch. Tests hold the exact list.

Every call has no window and no stdin, a timeout (60 seconds for reads, 3 minutes for a fetch, 15 minutes for a worktree or a push), an output limit of 4 MB and a job object that ends git with everything it started. A patch over the limit is cut and `Patch::cut` says so. Git never asks a question: no terminal, no askpass, no window of the Git Credential Manager. `GIT_...` variables that point git elsewhere or print what it sends are removed. The hooks of a repository (`post-checkout` for a new worktree, `pre-push`) run as they do for the person.

### Signing in

SSH remotes use the person's own key. For https on github.com, give `GitHubAccess { gh, token }`. The call then has

```
-c credential.https://github.com.helper=
-c credential.https://github.com.helper=!"$MEETING_COPILOT_GH" auth git-credential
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
