# Pull requests and reviews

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

The structural tests in `platform/src/gh/mod.rs` hold this: `a_pull_request_is_only_opened_as_a_draft_and_commented_on` counts the two fixed words and bans the words of every other action, `only_named_files_build_the_writes_near_a_pull_request` lists the files that build these requests. **That list is empty now.** The change that wires the app adds its one file there.

**A limit to know:** GitHub counts a pull request as an issue (docs.github.com/en/rest/issues/issues), so `UpdateIssue` with the number of a pull request could change its title, text or state. The guard cannot see the difference in a number. The app reads the issue first and `sharing::from_issue` refuses one with `pull_request`; a test keeps `UpdateIssue` in `app/src/workbench/shared.rs`, and the fake refuses and logs such a write.

## Reading

`Gh::read_pull(account, &PullRead, etag, cancel)` goes through the one GET. `PullRead` is `OfBranch`, `One`, `Files`, `Reviews`, `CheckRuns` or `Status`; the parsers are in `core`.

- `pulls_of_branch`: the branch and the repository are compared again, so a fork with a branch of the same name does not count. First an open one, else the newest. An older merged one does not hide a later one that was closed.
- A create without an answer (`GhError::write_unknown()`): read `OfBranch` first. If the pull request is there, it worked; do not send it again. For a review, `already_posted` compares the commit and the text.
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

The reviewer is told that the ticket and the diffs are data, but that is a request to a model and not a guarantee. A diff can still talk it into "ready". So a verdict moves nothing and posts nothing by itself.

## Tests and fakes

- `cargo test -p copilot-core -p copilot-platform -p copilot-mock`. `mock/tests/pull_flow.rs` is the whole way with two repositories; it uses `git` with temp folders and an empty configuration.
- The fake `gh` (`FAKE_GH_STATE`) keeps `pulls`, `heads`, `files` and `checks` for each repository, can read the heads from a local bare repository (`git`), can be without drafts (`no_drafts`), and lets a hook merge, close or push (`mutate: {repo, pull, set}`). The format is in the module doc of `mock/src/gh.rs`. Every other shape or body is refused with exit 2 and logged.
- `copilot-fake-cli`, copied as `claude.exe` or `codex.exe`, runs the steps of `fake-cli-scenario.json` next to it: print, wait, flood, ask and wait for `y`, commit in the worktrees, start a child, answer or review in the output format of that CLI. It logs arguments, folder and names of environment variables, never a value. The format is in the module doc of `mock/src/cli.rs`.

## Not proven here

Nothing here was run against the real GitHub, Claude Code or Codex. Before a release, by hand, on a test repository: a draft, a comment review, the same in a repository without drafts, checks from GitHub Actions, and one review by each CLI.
