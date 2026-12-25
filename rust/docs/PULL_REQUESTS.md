# Pull requests and reviews

## Check what the draft will share

Review the repository, destination branch, title and text before sending. The preview warns about public repositories, unknown visibility, meeting text and private board references even when Git cannot verify the remote. If **I have read this** is disabled, resolve the repository or account warning and retry the check. Read the warnings again after changing the destination branch or switching from an update to a replacement draft.

## Optional pair programming

Enable **Settings → Code and reviews → Pair programming** to review a ticket from Code. Claude Code can review Codex changes and vice versa. Review reads the open pull request if one exists, otherwise local commits. Push any newer commits explicitly to include them in the open pull request.

Read the review before sending it. The app writes quoted findings to `FINDINGS.md` and opens a new author terminal with a fixed instruction. An existing terminal requires a choice to close it or copy the instruction for manual paste. No keys are sent to an approval prompt. A failed terminal launch leaves the round available to retry. Copying the instruction counts as a handoff. Repeating a handoff for the same review counts once.

After three rounds with unresolved findings, choose **Go on** to allow more. A changed commit requires a fresh review. Unknown authors cannot receive findings. These steps do not post a review or push changes.

## Implementation

The libraries behind "Create pull request", the diff, the state of a ticket from its pull requests, and the review by a second CLI. The app wires them; nothing here opens a window, sets `busy` or runs on the UI thread.

| Part | File |
| --- | --- |
| Reading, the diff, the text of a pull request, the column of the ticket | `core/src/workbench/pulls.rs` (pure) |
| Who reviews, the files for the reviewer, its answer, the comment, the store | `core/src/workbench/reviews.rs` (pure, and files in `reviews/`) |
| The two writes and the six reads | `platform/src/gh/{proc,mod,reads,validate}.rs` |
| The fake `gh` with pull requests, the fake CLI | `mock/src/{gh_pulls,cli}.rs` |

## What can be written to GitHub

`platform::gh` can express nine writes, and two of them are about pull requests:

| Request | Command | Body |
| --- | --- | --- |
| `WriteRequest::CreatePullRequest { repo, title, body, head, base }` | `POST repos/{o}/{n}/pulls` | `{title, body, head, base, "draft": true}` |
| `WriteRequest::ReviewPullRequest { repo, number, commit, body }` | `POST repos/{o}/{n}/pulls/{number}/reviews` | `{commit_id, body, "event": "COMMENT"}` |

- `draft` and `event` are constants in `WriteRequest::build`. No field of a request changes them, so a pull request is always a draft and a review is always a comment.
- `head` is a `TicketBranch`: `ticket-<number>` or `ticket-<number>-<slug>`, at most 120 characters, no `:`. It cannot name a fork or `main`. `base` follows git's rules for branch names and is not the head. `commit` is a full commit id.
- An empty title, a title over 256 characters, control characters in a title, an empty review, or a text over 64 000 bytes is refused before a process starts.
- Nothing can merge, approve, request changes, close, edit, mark as ready or delete a pull request. A person does that on GitHub.
- Where a repository has no drafts, GitHub answers 422 and the app shows it. There is no second try without the draft.

The structural tests in `platform/src/gh/mod.rs` hold this: `a_pull_request_is_only_opened_as_a_draft_and_commented_on` counts the two fixed words and bans the words of every other action, `only_named_files_build_the_writes_near_a_pull_request` lists the files that build these requests. It has one file: `app/src/workbench/pulls.rs`.

**A limit to know:** GitHub counts a pull request as an issue (docs.github.com/en/rest/issues/issues), so `UpdateIssue` with the number of a pull request could change its title, text or state. The guard cannot see the difference in a number. The app reads the issue first and `sharing::from_issue` refuses one with `pull_request`; a test keeps `UpdateIssue` in `app/src/workbench/shared.rs`, and the fake refuses and logs such a write.

## Reading

`Gh::read_pull(account, &PullRead, etag, cancel)` goes through the one GET. `PullRead` is `OfBranch`, `One`, `Files`, `Reviews`, `CheckRuns` or `Status`; the parsers are in `core`.

- `pulls_of_branch`: the branch and the repository are compared again, so a fork with a branch of the same name does not count. First an open one, else the newest. An older merged one does not hide a later one that was closed.
- A create without an answer (`GhError::write_unknown()`): read `OfBranch` first. If the pull request is there, it worked; do not send it again. For a review, the app filters to comments by the selected account before `already_posted` compares commit and text. The search includes reviews beyond the first 300 shown in the UI. When the GitHub page limit leaves the search incomplete and no match is found, posting stops.
- `parse_checks` puts check runs and statuses together. "Passed" is only said when all of them were read and all passed. A word that is not known counts as failed.
- Addresses are built from the checked repository and the number. `html_url` is never used.

## The diff

`parse_diff` reads `git diff`, `parse_files` reads GitHub's list of files. Both give the same `Diff`. The line counts of the `@@` headers alone decide what belongs to a hunk, so a line of a file cannot pass for a header. Run git with `--no-ext-diff --no-textconv --no-color --src-prefix=a/ --dst-prefix=b/`: the person's settings can change the prefixes.

Limits: 4 MiB, 1 000 files, 5 000 lines in a file, 50 000 in all, 2 000 characters in a line. A file past a limit says "too large to show"; a diff that was cut has `cut`. Control characters, characters that reorder text and invisible ones are shown as `U+FFFD`.

## The text of a pull request

`pull_text(ticket, commits, options)`: the title of the ticket, the first lines of the commit messages, and `Refs owner/board#12`. Never the meeting title, the excerpt, the questions or a local path.

- `PullOptions::suggested(ticket, place)` is what is ticked at first. The ticket text (description and acceptance criteria) is off. The reference is off when the code repository is public, or not known to be private, and the board is not public.
- `warnings(ticket, commits, place, options)`: the repository is public or it is not known, text from the meeting would be public, a private board would be named, a commit message closes an issue on merge. Give it whole commit messages; the app cannot change those.
- `quiet` makes outside text harmless: no mention, reference, closing word, HTML, entity, link, image, Markdown or `/command` at the start of a line.

## The column of the ticket

`ticket_progress(&[ChangeRepository])`, filled by the app from the session:

- **Review**: every Change repository has an open or merged pull request or is marked "no change needed", and there is at least one pull request.
- **Done**: all pull requests are merged, and the other repositories are marked.
- **Working**: anything else. `notes` says what is missing, also "was closed without a merge".

`status_step(status, shared, progress)` gives `Move` for a local ticket and `Offer` for a shared one, because there the move is a write to GitHub. It only goes forward, and never out of TODO.

## The review

1. `reviewer_for(author, installed)` gives a CLI that did not write the code. With only the author installed it says which one is missing, and nothing runs.
2. `review_files(ticket, diffs)` gives `files` to write into an empty folder (`REVIEW.md`, `diffs/<repository>.patch`) and a `scope`. Keep the scope. Give it every Change repository, also one without changes, so that a later change there makes the review out of date. A patch is cut at 512 KiB, all together at 2 MiB, and both the patch and `REVIEW.md` say so.
3. Run the CLI headless and read-only in that folder, and take the text out of its output (the `result` of Claude Code, the last message of Codex).
4. `parse_review(text, &scope)`: only the agreed JSON, in a code fence or not. Anything else is an error and never a verdict. A finding about another repository or a path outside the diff is left out and counted in `dropped`. "Ready" about a diff that was cut becomes "Unsure".
5. `Review::new(..)`, kept by `ReviewStore` in `reviews/<id>.json`. `out_of_date(heads)` is true as soon as a commit changed.
6. `review_comment(&review, repository)` is the text a person may post on that pull request, with `head_of(repository)` as the commit. It says which CLI wrote it, that a person posted it, and that it is not an approval. It only has the findings of that repository; with several repositories the summary is left out, because it could tell about private code.

Each review gets a [private working directory](../crates/core/src/capture_temp/review.rs) under the current profile’s `review-runs`. The desktop holds an exclusive lock beside it until the CLI exits. After a crash, reopening that profile or starting the next review cleans up the prompt and patches in an inactive, marked run. Active reviews, unrelated files and older folders without a marker are left alone. The Codex last message has a separate temporary file with its own lock. A saved review remains in `reviews`.

The reviewer is told that the ticket and the diffs are data, but that is a request to a model and not a guarantee. A diff can still talk it into "ready". So a verdict moves nothing and posts nothing by itself.

### Posting a review

At confirmation the app holds the ticket claim and rereads the session. It checks the original project account, session ID, repository ID, branch and pull request number. The account needs current repository access. The pull request must be open on the reviewed commit and both sides must still belong to the expected repository. The local identity is checked again before sending the comment.

If a reply was lost, the next press checks the original and edited text. A matching comment from another author or a matching approval does not count as delivery. The app sends only a comment and never approves the pull request.

## The app side

`app/src/workbench/pulls.rs`. The page reads `state.workbench.pulls` (`PullsState`) and sends `WorkbenchAction::Pull(PullAction)`. It does nothing else, and no page calls GitHub, git or a CLI by itself.

- It has a runner of its own, apart from the Board's: a refresh of the Board and a create do not wait for each other. Of its own writes (create, post) only one runs at a time. A newer read replaces the same read that still runs.
- A write starts in `ConfirmCreate`, `RetryCreate`, `ConfirmPost` or `AcceptDone`, and nowhere else. The page opening, Refresh, the read every 5 minutes, the end of Meeting focus and a verdict write nothing to GitHub.
- A worker gets a clone of the session store. It writes a pull request into the session file under the claim of the ticket, and the app loads the sessions again after it.
- The account is the one of the workspace. In Personal the dialog starts with the first account of the CLI that can push to every repository of the ticket, and the person can choose another. Reads in Personal remember which account can see a repository. The active account of the CLI is never changed.
- The dialog lists commit subjects. When preparing a draft it also checks the full messages of up to 200 outgoing commits for issue-closing keywords. The first matching reference requires acknowledgement. For longer ranges a separate warning asks for review of older commits in Git. The message bodies stay out of the dialog state and the generated draft. Automation reports a warning without the reference. Ordinary history reads still request subjects alone.

### Reviewing committed files

Choose **View changes** beside the commit count for a repository. Use the file menu or the previous and next buttons to read each patch. **Back to draft** returns to the same title, base and edited text. Opening or closing the file preview reads local Git objects and makes no GitHub request or push.

For a new draft the comparison starts at the common ancestor with the locally fetched base. The session's original base can use its recorded starting commit when the tracking ref is missing. Fetch any other base before selecting it. For an existing open pull request the comparison starts at its last known published commit. The displayed short commit IDs identify the range. Staged, unstaged and untracked edits are excluded. A partial preview requires checking the full patch in Git.

The app rejects a changed checkout, branch, commit or comparison base. Reopen the draft to review the new range. A changed pull request head also blocks a push. When a push response was lost, a retry can recognize the exact reviewed commit already on the remote.

### Rechecking a draft

The draft keeps its original ticket, saved account, repository ID, checkout, branch and commit. Reopening the session file under the ticket claim catches a changed destination. Before a push and again before a new draft, the app checks the saved identity, asks GitHub for the selected account’s current write permission and compares the repository name and visibility with the preview. A board reference also requires unchanged board visibility.

The preview distinguishes updating an open pull request from replacing a closed one. A replacement shows the proposed body. Before pushing, the app checks the effective Git URLs and the pull requests on that branch. If an open pull request disappears, the app asks for another preview before creating a replacement.

Git pushes the reviewed commit ID. When the push succeeds, a retry first looks for an existing pull request. A new draft requires the tip returned by `GET repos/{owner}/{name}/branches/{ticket-branch}` to match the reviewed commit. A changed branch needs another preview. A lost response still requires a read before the next write. GitHub can change again between a check and the write.

### The column of the ticket in the app

`state.pulls.tickets` has the progress of every ticket with a session, worked out new each time and never stored. A local ticket moves after a create, or after a read that changed something for it. A shared ticket moves to REVIEW after the press on Create; when the Board has a call running, the move waits for its end (`moving`). Everything else of a shared ticket, so also DONE, is only offered (`offer`) until `AcceptDone`. A move that still waited when Meeting focus started or when the app was closed is not sent later: the step is offered again.

### Meeting focus

Nothing starts, and reads stop. A push or a create that runs finishes and is recorded; the repositories after it are not sent, and the dialog says so. The end of Meeting focus sends nothing: a shared ticket whose last pull request came during it is offered REVIEW. A review that runs goes on and does not ask GitHub again at its end. Messages are held until Meeting focus ends.

### What happens when it fails in the middle

| Where | What is there then | What the person sees and can do |
| --- | --- | --- |
| The push is refused, or a hook stops it | Nothing on GitHub | The reason at that repository; the others go on. Try again pushes |
| The push gets no answer | Maybe the branch | "may be on GitHub". Try again fetches first, and pushes only when the commit is not there |
| The create is refused after the push | The branch | "The branch was pushed, but the pull request was not created". Try again does only the create |
| The create gets no answer | Maybe the pull request | Try again reads the pull requests of the branch first, and takes the one it finds |
| The second repository fails | The first pull request, kept in the session | The ticket stays IN PROGRESS until every repository is there |
| The session file cannot be written | The pull request | The dialog says so. The next read finds it and keeps it |
| The app ends during a create | What was sent | The next read finds it |
| The move to REVIEW fails | The pull requests | The Board says why, and the step is offered |
| A review fails, is cancelled or takes 15 minutes | No review | Local recovery instructions. The CLI and its children stop, and the desktop removes the temporary folder. The next profile startup retries interrupted cleanup. |
| A commit arrives during a review | The review, out of date from the start | The message names the repository |
| The comment gets no answer | Maybe the comment | The next press looks for that text first, also when it was changed since |
| The branch got new commits before the post | Nothing new | "Nothing was posted. Review it again." |

### Automated runs

With `COMMIT_BIRD_AUTOMATION` the commands of `pulls_command` do the same as the page, and `pulls` in `state.json` has what the page shows, with the length and a fingerprint in place of each text. `CopyLink` then leaves the clipboard alone, because it belongs to the person at this PC; `copied` has the link. `COMMIT_BIRD_PULLS_POLL_MS` shortens the periodic read there. With `COMMIT_BIRD_DATA_DIR` git uses the data folder as its home, and only `COMMIT_BIRD_GH`, `COMMIT_BIRD_CLAUDE` and `COMMIT_BIRD_CODEX` are started.

## Tests and fakes

- `cargo test -p commit-bird-core -p commit-bird-platform -p commit-bird-mock`. `mock/tests/pull_flow.rs` is the whole way with two repositories; it uses `git` with temp folders and an empty configuration.
- The fake `gh` (`FAKE_GH_STATE`) keeps `pulls`, `heads`, `files` and `checks` for each repository, can read the heads from a local bare repository (`git`), can be without drafts (`no_drafts`), and lets a hook merge, close or push (`mutate: {repo, pull, set}`). The format is in the module doc of `mock/src/gh.rs`. Every other shape or body is refused with exit 2 and logged.
- `commit-bird-fake-cli`, copied as `claude.exe` or `codex.exe`, runs the steps of `fake-cli-scenario.json` next to it: print, wait, flood, ask and wait for `y`, commit in the worktrees, start a child, answer or review in the output format of that CLI. It logs arguments, folder and names of environment variables, never a value. The format is in the module doc of `mock/src/cli.rs`.
- The app: `cargo build -p commit-bird-mock`, then `cargo test -p commit-bird pulls`. The tests run the workers against both fakes, local bare repositories and worktrees in a temp folder.
- `e2e/hidden_desktop_pulls.py <app.exe> <commit-bird-fake-gh.exe> <workdir>` runs the app on a hidden desktop and counts every write in the log of the fake.

## Not proven here

Nothing here was run against the real GitHub, Claude Code or Codex. Before a release, by hand, on a test repository: a draft, a comment review, the same in a repository without drafts, checks from GitHub Actions, and one review by each CLI.
