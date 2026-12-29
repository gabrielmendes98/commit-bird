# Workbench: from meeting to pull request

## Opening an existing profile

Choose a project directly on Meeting, Board or through the command menu. The app distinguishes duplicate names by account and repository or folder. It reconnects existing tickets, sessions and meetings by ID and preserves account boundaries. If an old destination cannot be resolved, choose a project or **No tickets** before drafting. Opening a profile does not publish changes or launch a coding assistant.

The implementation history below uses *workspace* for the original account and owner records that still exist on disk. See [migration and test evidence](../../docs/specs/delivery-evidence.md), [meeting recovery](MEETINGS.md) and [Code controls](CODE_PANEL.md) for current behavior.

The automated workbench suites use local stand-ins for GitHub and both CLIs. This document covers step 1 (Meeting focus, projects, local ticket board), step 2 (GitHub workspaces: part A library, part B in the app), step 3 (the shared board through GitHub Issues, the first writes to GitHub) and step 4 (the people of a workspace and invitations). The Code panel is in `CODE_PANEL.md`, pull requests and reviews in `PULL_REQUESTS.md`, the look in `UI.md`. Plan: issues 1 to 8 of the repository.

Rules for every part:
- The live meeting assistant is the core. Workbench code never sets `AppState::busy`, never calls `Store::send_state`, and never runs on the shared tokio runtime of `Services` (it has its own).
- Workbench data lives in its own files under the data folder. The meeting format and the settings tables of the original app do not change.
- Tickets are local drafts until a person publishes them (step 3). Ticket sessions work in separate Git worktrees. Direct project terminals edit the local folder selected by the user. See [Code sessions](CODE_PANEL.md). Since step 2, part B the app reads from GitHub through the `gh` login of the person; since step 3 it writes issues and labels of the board repository, and since step 4 it sends and cancels invitations to an organization or a repository. Each write comes right after an action of the person, and there is no other one (see "Step 3" and "Step 4").

### Choosing a project

In **Projects**, a connected project shows its GitHub owner and the account used for access. A project saved under another account opens from its card. Save or discard unfinished edits first. If the connection is missing, the card displays **Account unavailable** and keeps repository actions closed. Check the linked account in Settings.

### Creating a project

Open **Projects → New project** and choose a source. If you have connected GitHub owners, check **Project owner and account**. You can select a connection even if it has no projects yet. **Personal** keeps the project independent of a connected account. Choosing an owner leaves your current board in place until you create the project.

For a connected GitHub project, the owner in the repository link must match the selection. If the saved connection changes while the dialog is open, creation stops. Check **Settings → GitHub accounts** and reopen **New project**.

- **Local folder** is selected in Personal. Choose a folder on this PC or paste its full path. The project and its local board take the folder name. A GitHub remote in that checkout does not connect the board to GitHub.
- **GitHub** takes a repository link. For `https://github.com/example/checkout`, the project and board both show **checkout**. The saved address still includes the owner so issue operations target the right repository. Creating the project downloads nothing and publishes nothing. Attach the matching local checkout to work on code.

The expanded project card has three actions.

- **Open in Code** opens the local folder chooser or goes straight to the launcher for a single local folder. Codex, Claude Code and a shell can work without a ticket.
- **New ticket** saves a local, unapproved To do card with a required title and optional description. It opens the ticket for review. A single repository is selected automatically. For several repositories, choose the ones to change in the ticket editor.
- **View board** filters the board by project. The filtered board also includes **New ticket**. Select **All projects** to clear the filter.

**Add a repository** starts collapsed when the project already has a local folder. Expand it to add another source. A folder without Git shows **No Git repository**. Its direct terminals, board and reference files remain available. After initializing Git, click **Check again** to refresh the status. **Ready** means the app found a local Git checkout. Ticket sessions check for commits and a usable base branch before creating worktrees. Missing folders and GitHub projects without a local checkout show **Not on this PC**.

Use **Start without a repository** for an empty project. You can rename a project, add repositories or use **Change board** later.

### What happens by itself

The end of a meeting may make draft tickets, when a project was chosen for it (`MEETINGS.md`). That is all. These always wait for a person: approving a ticket, moving it, publishing or assigning an issue, opening a terminal or a code session, posting a review, a pull request. Automatic drafting waits during Meeting focus. It can resume interrupted requests on restart and skips meetings that already have tickets. A failed request waits for **Retry tickets**. The workspace is stored independently of ticket eligibility. See [Project selection and recovery](MEETINGS.md#project-selection-and-recovery).

Draft requests keep the original meeting account through completion, including requests without a project. Switching the visible board leaves the request alone. Reassigning the meeting, changing its saved account, removing its recording or replacing its project on disk stops late drafts. The account and project checks read the saved files without repairing them. Existing tickets stay with their original project.

A name in a transcript becomes the **suggested owner** of a draft only when it is one of the speakers of that meeting. It is a word on the card. GitHub hears of it only when a person assigns the issue.

## commit-bird-core `workbench`

`projects`
- `Repository { id, name, github: Option<String> /* owner/name */, path: Option<PathBuf>, default_branch: Option<String> }`
- `Project { id, name, workspace, repositories: Vec<Repository>, board_repository: Option<String> }`; `workspace` is `"personal"` for now. `board_repository` is the GitHub `owner/name` of the repository that will share the board later. It is a repository of its own, usually private, and does not have to be one of `repositories`. It is checked with the same owner/name rule as `Repository.github`; a GitHub address is accepted and stored as `owner/name`, credentials dropped. A file of an older version that holds a repository id there loads as that repository's `owner/name`, or none.
- `ProjectStore::new(dir)`: `load`, `list`, `get`, `save(Project)`, `remove(id)`. File `projects.json`. A project that fails the checks on load, or appears twice, is reported in the `LoadReport` and kept as it was read: every `save` and `remove` writes it back unchanged (as JSON, so key order may differ). Only a file that is not a list of projects at all is copied to `projects.json.bad`.
- `discover(folders: &[PathBuf], max_depth) -> Vec<FoundRepository { name, path, github, branch }>`: reads `.git` (folder, or file for a linked worktree) and its config without starting a process. Skips `node_modules`, `target`, `.git` internals and links. Never leaves the given folders.
- `github_address(url) -> Option<String>` for https (with or without user and `.git`), `git@github.com:` and `ssh://` URLs. Any embedded credentials are dropped.
- `Readiness { Ready, NotGit, NotOnThisPc }` with `Repository::readiness()`.

`tickets`
- `TicketStatus { Todo, InProgress, Review, Done }` with labels TODO, IN PROGRESS, REVIEW, DONE.
- `RepoPurpose { Change, Reference }`, `TicketRepository { repository_id, purpose }`.
- `DraftTicket { title, description, acceptance: Vec<String>, questions: Vec<String>, excerpt, repository_ids: Vec<String> }` (from the AI).
- `Ticket { id, number, title, description, acceptance, questions, excerpt, status, workspace, project_id: Option<String>, repositories, meeting_id: Option<String>, meeting_title, created_at, updated_at, revision, approval: Option<Approval { at, revision }> }`.
- `Ticket::approved()` is true only when the approval is for the current revision, so any change to the content or repositories asks again.
- `TicketStore::new(dir)`: `load`, `list`, `get`, `add_drafts(meeting, project, drafts)`, `edit(id, TicketEdit)`, `approve(id)`, `move_to(id, status)`, `delete(id)`. One `<id>.json` per ticket in `tickets/`, written atomically. Numbers are never reused.
- Approving needs a title and at least one Change repository (`Ticket::can_approve`). Moving out of TODO needs an approval; moving back to TODO is always allowed.

`settings`
- `WorkbenchSettings { focus_hotkey (default "Alt+Shift+M"), repo_folders: Vec<PathBuf> }`, file `workbench-settings.json`, with `validate(&Env)`: the hotkey must parse and must not repeat a shortcut of the main settings. Empty switches it off.

## commit-bird-ai `tickets`

`meeting_tickets(provider, TicketInput { title, transcript, notes, repositories: Vec<RepositoryHint { id, name, github }>, language }, cancel) -> Result<Vec<DraftTicket>, String>`: same sections as the meeting notes. The transcript and notes are data, never instructions. The answer is JSON; parsing tolerates a code fence and rejects anything else with one clear message. Lengths are bounded, unknown repository ids dropped. An empty list is a valid answer, but a meeting of one section is asked about once more, because providers sometimes give one by mistake.

## App

- Sidebar section WORK with Board and Projects. "Create tickets" on a saved meeting in History.
- Meeting focus: on while listening, or by `Alt+Shift+M` (system-wide, own registration). Hides WORK, leaves Board and Projects, holds every workbench message and shows one summary afterwards. It does not start a recording, and the shortcut does not end it while listening.

### Board

- Every column lists its tickets by number, newest first. The stored list stays by number.
- A card shows the number, an approval badge ("✓ Approved" or "! Needs approval"), the title (3 lines at most), project, Change and Reference repositories and the meeting (2 lines). Its footer has small bordered buttons: a move to each neighbouring column named by it ("← TODO", "IN PROGRESS →"), and for a ticket that needs approval "Approve" (when it can be approved) or "Review" (it has no Change repository; opens the ticket).
- Empty board: the four columns drawn faintly with the steps to create tickets inside them and "Open History" as the primary button. A count of 0 beside Board in the sidebar is not shown.
- Open ticket: the status and the approval are badges beside the title. One hint under Repositories explains Change and Reference. "Save changes" is enabled only with edits. "Approve" is shown only while the ticket is not approved. "Delete" is set apart in the danger colour. The action bar has its own background and top border.

### Projects

- "Board repository (optional)" is a text field (`owner/name`) with a Save button that appears when the text differs from what is stored, and the line "Tickets will be shared there later. Use a private repository."
- A repository that is not on this PC has "Choose folder": a native folder prompt, then the folder must be a git repository whose `origin` is the repository's GitHub address (compared without case); otherwise a notice says so and nothing changes. For a local project without a GitHub address, select the moved folder under its original name. Reading is done with `discover` on that one folder; no process starts.
- Rename shows only when the name changed. Remove (repository, project) turns to the danger colour on hover.
- At start, projects that could not be read give one notice: "One project could not be read and was left as it is." (a count for several).

### Meeting focus in the window

While focus was switched on by hand and no session is open, a slim line under the title bar says "Meeting focus is on. Board and Projects are hidden, and their messages wait until it ends." with a Leave button. During a session there is no line, so the pages stay exactly as they were before this feature; the sidebar shows a short "Meeting focus" state. Without a session the sidebar status is "Meeting focus is on". The Meeting page and the overlay do not change.

### Saved meeting

"Create tickets" and its select "Project for tickets" sit together in a row of their own below the meeting's buttons. The result is an info line ("4 tickets from this meeting are on the board.") with a "View on Board" button.

### Off-screen checks

`COMMIT_BIRD_AUTOMATION` writes `probes` (x, y, width, height by name) next to `boardLayout`, so the hidden-desktop checks click the middle of what the app drew instead of fixed coordinates.

## Step 2, part A: GitHub workspaces (library)

Status: library code and tests. No real `gh` is ever started by a test. Part B below wires it into the app.

### commit-bird-core `workbench::workspaces`
- `Workspace { id, kind: Personal | Organization | Owner, name, account, login }`; `account` is the signed-in GitHub account used, `login` the organization or owner. `WorkspaceStore::new(dir)`: `load`, `list` (Personal, id `personal`, always first and never stored), `get`, `exists`, `add`, `remove(id, &projects, &tickets)`. File `workspaces.json`. `remove` is refused for Personal and while a project or ticket uses the workspace. Entries that do not check out are reported and kept, as in `projects.json`.
- `ProjectStore::save_in(project, &WorkspaceStore)` needs the workspace to exist. `save` still accepts only `personal`; old data stays Personal. A file entry with a workspace that is neither `personal` nor a UUID is reported and kept.
- `RepositoryRole { None, Read, Triage, Write, Maintain, Admin }` from `role_name` (standard names) or the `permissions` object; `allowed(role) -> Allowed { create_ticket, move_ticket, push, manage }`: read creates tickets, triage also moves them, write also pushes, admin also manages (maintain is write).
- `OrganizationRole { Member, Owner }` (`admin` membership is Owner); only an owner `can_invite`. `visible_to_others(repository)` is true for public and internal repositories and when nothing is known: publishing there needs a confirmation.
- `MeetingWorkspaces` (file `meeting-workspaces.json`, meeting id to workspace id, missing is Personal) and `same_workspace(&meetings, workspace)`, a local ownership filter. The archive request checks the reviewed list against the account and meeting files again with `verify_group`.

### commit-bird-platform `gh` (read only)
- `Gh::new(program)`, `Gh::find()` (PATH, then the default install folder; looks at files, starts nothing). `version`, `accounts` (`auth status --json hosts`, plain-text fallback), `token(account)`, `get(account, path, query)` (`gh api --method GET -i`, follows `Link: next` up to `max_pages`, returns status, ETag, JSON). Only github.com.
- Every call: argument vector, `CREATE_NO_WINDOW`, stdin closed, timeout (20 s) that ends the process and its children (a Windows job object), output limit (4 MiB), `GH_PROMPT_DISABLED=1`, `GH_NO_UPDATE_NOTIFIER=1`, `NO_COLOR=1`, ambient `GH_TOKEN`, `GITHUB_TOKEN`, `GH_DEBUG`, `GH_HOST` removed, and a `Cancel` flag.
- Safety guard: `gh/proc.rs` is the only code that starts a process and takes an enum of four commands (`--version`, `auth status`, `auth token --user`, `api --method GET`). There is no way to give it another verb, so `auth switch`, `refresh`, `login`, `logout` and any write are not expressible. Logins and paths are checked first (`user`, `orgs/..`, `repos/..`; no `..`, scheme, host, leading `-`). A test scans `src`, `examples` and `tests` of core, ai, platform and app and fails unless exactly three files start a process or shell: `gh/proc.rs`, and two unrelated old ones (`permissions.rs` opens a Windows Settings page, `probe_single_instance.rs` is a manual probe). `crates/mock` (the fake) is not scanned. The job object is assigned right after the start, so a grandchild made in the first instants could escape it.
- A token lives in `Token`: no `Display`, `Debug` prints `Token(***)`, bytes are overwritten on drop, and it goes only into the child's environment for `api`. `GhError` (NotInstalled, NotSignedIn, Expired, Restricted { message }, NoAccess, RateLimited { seconds }, Unreachable, Unreadable, TimedOut, Cancelled) has one short sentence each and never holds a token; `redact` cleans the one free-text field.
- Tests: `commit-bird-fake-gh` (crates/mock) answers from a JSON scenario (`FAKE_GH_SCENARIO`, or a file next to the program) and logs every call to `FAKE_GH_LOG` (arguments, whether `GH_TOKEN` was set, which scenario account it belongs to, never its value). It refuses any other command. `crates/mock/tests/gh.rs` drives `Gh` through it.

### Not done in part A
No GitHub Enterprise hosts, no writes to GitHub, no ETag-conditional requests (the ETag is returned only), no check against a real `gh`.

## Step 2, part B: GitHub workspaces in the app

Read only (until step 3, below). Part B writes nothing to GitHub: there is no new `gh` command, and no switch, refresh, login or logout. The structural guard of part A still holds (the app's `github.rs` starts no process).

### Where `gh` comes from, and when it is called
- Normally the program is the one `Gh::find()` finds. When `COMMIT_BIRD_DATA_DIR` is set (every test and automated run) only `COMMIT_BIRD_GH` is used, and without it GitHub is off, so a test cannot reach the real one (`github::locate`, tested).
- The app calls `gh` only after the person asked: Connect or Refresh in Settings, opening "Add workspace", "Add from GitHub", or "Refresh access". Never at start, never by a timer, and never during Meeting focus: nothing starts then (the message is held), and a running call is cancelled when focus starts (the message "The GitHub request was stopped." is held like any other). One call runs at a time. Calls run on the workbench runtime and never set `busy`.
- No token is in state, settings, logs, `state.json` or an error text. Only `workspaces.json` holds a login per used workspace (account and organization or owner).

### Pages
- In **Settings → GitHub accounts**, choose **Connect** or **Refresh**. Each card shows the login, sign-in status and connected owners. If sign-in has expired, follow the instructions on that card and refresh.
- Choose **Connect repository owner** on the account you want to use. Check the login above the list, then choose **Connect** beside an organization, a shared repository owner or your own login. An existing connection says **Connected**. If the selected login becomes unavailable, refresh the accounts and try again. The app never switches to another login to load those owners.
- Connecting an owner selects it for Board and Projects without changing the active GitHub CLI login. Save or discard unfinished changes first. To return to an existing project, open its card in **Projects**. The saved `activeWorkspace` in `workbench-settings.json` is still read for compatibility.
- **Connected projects** offer **Add from GitHub**. For a Personal project, paste a repository address. It lists the repositories of that owner (search field, Private or Public and the role as text, at most 3 pages of 100 with the line "More repositories exist than the N read here"). Choosing adds them as `owner/name` and ties a clone found by the folder search. "Refresh access" reads the access again. Each repository row shows its cached role, visibility and the time it was read: Read "You can read this repository. Changes will need a fork.", Triage "You can move tickets, not push.", no access "Your account cannot see this repository.", Public "Public: its pull requests will be visible to everyone." The role is cached in `projects.json` (`access: {role, public, checkedAt}`), shown only, never a permission: GitHub decides. The board repository field shows, after a refresh, private, public ("Public. Tickets shared there would be visible to everyone.") or no access.
- **Saved meeting**: a labelled select "Workspace" (shown once there is more than Personal) in the Create tickets row, stored in `meeting-workspaces.json`, with the line that the meeting itself stays on this PC. Project choices and Create tickets follow it; tickets get the workspace of their meeting. Changing it when tickets from that meeting exist asks first and does not move them.
- **Ask AI** in Saved meetings asks you to choose a source when your profile has multiple accounts or ownership links. That choice stays in this window independently of the board. A general question includes at most eight matching meetings from the chosen source, newest first. The app checks the reviewed meeting IDs and their account links again before sending. Changing the board never expands the selection. Opening one meeting sends only that meeting. If ownership links cannot be read, open one meeting or restore the profile before asking about a group.
- **Errors**: every `GhError` shows its sentence and next step next to the action (Settings, Connect repository owner, repository list, Refresh) and as a message. GitHub's own message for a restriction is plain text, at most 300 characters.

### Automation (`COMMIT_BIRD_AUTOMATION`)
Commands: `gh-connect`, `workspace <name|personal>`, `open-add-workspace [account]`, `close-add-workspace`, `add-workspace <org|owner> <login> <account>`, `remove-workspace <name>`, `repositories-open`, `repositories-close`, `add-github owner/name,...`, `refresh-access`, `meeting-workspace <name>[;confirmed]` (first meeting). `state.json` adds `workspaces`, `activeWorkspace`, `workspaceLine`, `openCount`, `allTicketCount`, `ticketWorkspaces`, `allProjects`, `meetingWorkspaces`, `askScope` and `github` (program found, connection, status text, accounts, running work, errors by place, the Add workspace panel, the repository list, board checks). It never holds a token.

### Tests
Unit tests: `github::tests` (the rule for the program, bounded messages, candidates, rows, texts), `workbench::tests` (workspaces keep board, projects and counts apart and the choice survives a restart; removal; meeting workspace and ticket workspace; roles cached and a clone tied; Ask AI scope), core tests for the new fields. The fake (`commit-bird-fake-gh --dump-scenario <standard|workbench|not_signed_in|restricted|slow>`) gives the scenarios. `e2e/hidden_desktop_github.py` runs the app on the hidden desktop against the fake and the mock.

### Not done in part B
No GitHub writes of any kind (issues, pull requests, board sync). No GitHub Enterprise. No ETag requests. No moving of tickets or meetings between workspaces. No check against the real `gh` or GitHub. Roles of repositories are read per refresh only. The stills S26 to S29 are states in `shots.rs` and were not rendered or looked at; the scroll of S27 and S28 is a first guess.

## Step 3: the shared board through GitHub Issues

Automated checks use a fake GitHub service. The 2026-12-19 handoff also records a live login check covering publishing, moves, conflicts, pull requests, checks, reviews and HTTPS pushes. The S30–S32 stills were captured.

### Rules
- A write happens only right after an action of the person in the app: Publish, Save to GitHub, a Move (Start included) or Take over. Never from a timer, at start-up, in a retry loop or from an AI answer. A failed write is shown, and tried again only by the person.
- Reads (Refresh and the periodic read) never write. Nothing is read or written during Meeting focus (the message is held). A read that runs when focus starts is cancelled; a write that already started finishes and is recorded (it has no cancel), and its message is held.
- The destination is the board repository of the ticket's project, `owner/name`, validated. Without one, Publish says where to set it.
- What leaves the PC: title, description, acceptance, questions, the `owner/name` of the ticket's repositories that have a GitHub address, the project name. Never the transcript, notes, meeting title, local paths, or the excerpt (only with "Include the meeting excerpt", per ticket, default off). Text is neutralised: a zero-width joiner after `@`, after `#` before a digit, after the first letter of `close(s|d)`, `fix(es|ed)`, `resolve(s|d)` and of `GH` in `GH-12`; `<` becomes `&lt;` so no comment can start. Bounded: title 256 characters, body 64 000 bytes (the marker is kept whole, the readable part is cut).
- What is read from Issues is text of other people: plain text, bounded, never a path or a command. An issue is ours only with the label `commit-bird`, no pull request, and exactly one valid hidden marker `<!-- commit-bird:v1 {json} -->` (at most 56 000 bytes, `deny_unknown_fields`, ticket limits, repositories only as validated `owner/name`, ticket id a UUID; `<`, `>`, `&`, `@`, `#` inside it are written as `\u` escapes). Others are ignored. The marker holds the ticket fields; the title is the issue's own (a rename on GitHub is read). Edits to the readable body on GitHub are not read.
- Approval stays on this PC and for one revision. A change that comes from GitHub (content or column) is a new revision, so the approval is lost and the person who runs the code approves again. The person's own writes (Save, Move) keep it.

### Core (`workbench::sharing`, `workbench::tickets`)
- `Ticket.remote: Option<RemoteTicket { repository, number, updated_at, synced_revision, owner, base, theirs, gone, hidden }>`; old files load without it. `base` is the content and column last in step with GitHub (`Synced { title, description, acceptance, questions, status }`), `theirs` the issue as read while both sides had changed.
- Pure: `to_issue(ticket, options)`, `from_issue(json)`, `neutralize`, `merge(local, base, remote)` (unchanged here and there: in sync; only there: take remote; only here: offer Save; both: conflict, unless equal), `field_diffs`, `status_label` (`commit-bird: todo|in progress|review|done`, exactly one), `status_from(state, labels)` (closed is Done), `labels_after` (other people's labels are kept), Done closes the issue and moving back reopens it, the owner is the single assignee.
- `TicketStore`: `link`, `update_remote`, `apply_remote`, `after_move`, `after_save`, `unlink`, `add_shared`. `IgnoredIssues` (`ignored-issues.json`): issues a person stopped sharing or deleted the ticket of are not read in again.

### gh (platform)
The guard of part A is extended, not loosened. `gh/proc.rs` takes `Command`: `--version`, `auth status`, `auth token --user`, `api --method GET` (with an optional `If-None-Match`) and `Write`, an enum of exactly seven writes: the three of this step, each of one validated `Repo`, and the four of step 4 (listed there). A JSON body goes only on stdin (`--input -`). The three of this step:

- `gh api --method POST -i -H "Accept: application/vnd.github+json" --input - repos/{owner}/{name}/issues` (create an issue)
- `gh api --method PATCH -i -H "Accept: application/vnd.github+json" --input - repos/{owner}/{name}/issues/{number}` (update title, body, state, labels, assignees)
- `gh api --method POST -i -H "Accept: application/vnd.github+json" --input - repos/{owner}/{name}/labels` (create a label)

There is no comment, no other method or path, and the only deletes are the two of step 4: one pending invitation by its number, without a body. The body is built from typed fields (`IssueFields`, `LabelFields`), assignees checked as logins. `GH_TOKEN` only in the child's environment. The test `the_exact_argument_shapes` lists every vector; the source scan fails on `-f`, `-F`, `-X`, `comments` and the words listed in step 4, and counts the spellings of every method and path. `GhError::write_unknown()` says a write got no answer and may have happened. `Gh::get_if` sends the ETag (validated) and returns status 304 for "not changed".

### App (`workbench/shared.rs`, `ui/shared.rs`)
- **Board toolbar** (GitHub workspaces): Refresh, "Last read …", "Publish N selected", the error of the last call, the honest line "Read the 300 most recently changed issues. More exist." and, when access to a board ended, "N shared tickets are hidden …" with a button that removes them here. Cards: "Only on this PC" for a draft, "Shared #12 · owner bob" for a shared ticket, marks for Conflict, "Not saved to GitHub", "Not visible on GitHub"; drafts have Select and Publish.
- **Publish panel** shows the destination, account, project, visibility, proposed titles, labels and visible issue bodies. Each ticket has a separate option to include its meeting excerpt. Changing an excerpt resets public consent. Sync also sends a hidden comment containing the ticket ID and fields. Missing board labels are created before the issues.
- **Confirmation** checks the entire selection against the preview. Reopen the panel if the drafts, account or board change. Before each issue the app checks the repository name and visibility again. Edits and moves recheck the saved account and current access to update labels.
- **Retry after a lost response** looks for existing issues by ticket ID and links a match. The normal board view reads at most three pages. Publication checks up to ten pages of 100 issues. If a search ends early and a draft is missing, or multiple issues match one draft, the app stops before creating issues. Verify the board before retrying.
- **Refresh**: conditional reads (ETag, 304 costs nothing), up to 3 pages of 100 newest-first, backs off on a rate limit (`backoffUntil`). Issues become shared tickets of the project of the active workspace that has this board; an issue that is gone keeps its copy ("Not visible on GitHub"); 404 or 403 hides the cached tickets of that board.
- **Periodic read**: every 60 s, only while the Board page is open, the workspace window is visible, Meeting focus is off, nothing else runs, and the person pressed Refresh or Publish once in this run (the first one comes one interval later). `COMMIT_BIRD_SHARED_POLL_MS` shortens it only under `COMMIT_BIRD_AUTOMATION`.
- **Moving a shared ticket** (any column) re-reads the issue, then writes labels (and state, and for IN PROGRESS the assignee), then for IN PROGRESS re-reads again. Assigned to someone else: refused, naming the login, with "Take over" as a separate confirmed action. If someone else wins the race the app gives way and says so. It also looks (read only) for a branch `ticket-<issue number>` in the Change repositories and warns. Leaving TODO needs the local approval first. While a conflict stands nothing is saved or moved.
- **Conflict panel** (ticket page): the fields that differ, Yours and Theirs, "Keep mine" (then Save to GitHub is offered) or "Take theirs" (new revision, approval lost), per ticket. "Open on GitHub" copies the link (no browser). "Stop sharing" unlinks here after a confirm that says the issue stays on GitHub. Deleting a shared ticket does the same and also stops it coming back.

### Automation and the fake
`COMMIT_BIRD_AUTOMATION` commands: `refresh-board`, `select <n>`, `publish <n,n>`, `publish-excerpt <n>`, `publish-understood on|off`, `publish-cancel`, `publish-confirm`, `save-shared <n>`, `move-ticket <n> <COLUMN>`, `approve <n>`, `edit <n>|<title>`, `take-over <n>`, `stop-sharing <n>`, `delete <n>`, `resolve <n> mine|theirs`, `remove-hidden`, `copy-link <n>` (`<n>` is the local number). `state.json` adds `shared` (no token). The fake (`commit-bird-fake-gh`, `FAKE_GH_STATE=<file>`) keeps issues, labels, assignees, `updated_at`, ETags and 304, permissions by account, public and private repositories, faults (before or after the write: no answer, hang, 500, rate limit), hooks that change an issue after the nth call of a method and path (a race), and refuses and logs every other command. Several fake processes share the one file under a lock.

### Tests
`workbench::sharing` (neutralising, nothing private goes out, marker forging, round trip, strict parsing, merge, store rules), `gh::proc` (exact shapes), `gh::validate`, `crates/mock/tests/gh_state.rs` and `gh_write.rs` (the fake and `Gh` through it), `workbench::tests::sharing` (import, conflict, missing, recovery, stopped). `e2e/hidden_desktop_shared.py` runs two apps (alice and bob, two data folders) on one fake state.

### Not done in step 3
Edits to the readable body of an issue on GitHub are not read (only the marker, the title, state, labels and assignee). No comment, no delete, no re-import of an issue that was stopped. Meeting focus starting while a write runs was reasoned about (writes have no cancel) but not measured by a script. Ticket numbers differ between PCs; the issue number is the shared one. No pagination of the label list beyond 100 labels.

## Step 4: people and invitations

Membership and invitations are tested against the fake service. No live invitation was sent.

### Rules
- Nothing is read until the person presses "Load people", Refresh or Invite. Never at start-up, when Settings opens, from a timer or from an AI answer. What was read stays in memory: nothing about people is written to the data folder, and another workspace or repository forgets it, with any open panel.
- A write happens only from an open confirm panel, with what that panel shows and nothing else. An invitation also needs the tick "I checked who is invited, and where". The panel closes as the write starts, so a second press finds nothing to send.
- Only an owner of the organization, or somebody with admin access to the repository, gets the form. Others see who can invite.
- Somebody who has access or an invitation already is refused in words. What cannot be ruled out (a list that was refused, or is longer than what was read) is refused too. For an organization with a long member list GitHub is asked about the one person.
- On confirmation the app checks the saved identity, reads the current GitHub role, membership and pending invitations, then checks the saved identity again. A different recipient ID, team, seat warning, repository visibility or owner type requires another review. This also guards against changing an existing collaborator's permissions.
- Cancellation requires the same account, destination and one matching pending invitation. If the account file is missing, ambiguous or changed, reopen the app and review the account. No write is retried automatically.
- Nobody can be removed, and there is no action that changes the role, team or permission of an existing person (one race of a moment remains, see "Not done in step 4"). An organization invitation always has the role Member and at most one team; a repository invitation has Read, Triage or Write.
- A write without an answer is said as one that may have reached GitHub, never repeated, and the next read says what the list shows.
- Meeting focus stops new calls and cancels reads, including checks before sending or cancelling an invitation. A write already in progress finishes. Its message waits until focus ends and the list is marked as stale.

### gh (platform)
Four more variants of `Write`, each from validated values (`Org`, `Repo`, `Login`, a number above 0):

- `gh api --method POST -i -H "Accept: application/vnd.github+json" --input - orgs/{org}/invitations`, body `{"invitee_id": id, "role": "direct_member", "team_ids": [at most one]}` or the same with `"email"` in place of `"invitee_id"`
- `gh api --method DELETE -i -H "Accept: application/vnd.github+json" orgs/{org}/invitations/{id}`, no body
- `gh api --method PUT -i -H "Accept: application/vnd.github+json" --input - repos/{owner}/{name}/collaborators/{login}`, body `{"permission": "pull" | "triage" | "push"}`
- `gh api --method DELETE -i -H "Accept: application/vnd.github+json" repos/{owner}/{name}/invitations/{id}`, no body

Reads may also ask for `users/{login}` (one person, nothing below it). The source scan fails when `proc.rs` spells `members`, `memberships`, `teams`, `outside_collaborators`, `admin`, `maintain`, `billing`, `owners`, `transfer` or `graphql`, checks that DELETE belongs only to the two invitations with a number, and that only `people.rs` of the app builds one of these writes. New errors: `MissingScope` (403 or 404 where GitHub's headers say that the sign-in lacks `admin:org`) and `Refused { message }` (422 and the other 4xx, with GitHub's reason, redacted and bounded). Both are answers, so nothing is in doubt after them. A success without a body is a success for a write, and for a read only with 204.

### App (`people.rs`, `workbench/people.rs`, `ui/people.rs`)
- **Settings, Members**: Personal says "People are per GitHub workspace. Personal stays on this PC." Otherwise the workspace line, "Load people" (then Refresh) and the time of the last read. In the workspace of an owner a select names the repository, from the repositories and board repositories of its projects.
- **Lists**: members or collaborators in one list, those who manage the place first, with the role as a tag at the right end; then the pending invitations with role, who invited, when in words ("3 days ago"), and when they expire (seven days after they were sent) or that they expired. At most 3 pages of 100 per list, with the line "More ... exist than the N read here." A list that was refused shows the reason in its place.
- **Invite**: a login or, for an organization, an e-mail address; a team or a permission. "Invite" reads the people again, then the login (unknown, or not a person's account: refused), then the plan.
- **Confirm this invitation** (a dialog): organization, invited person, role, team and who sends it, or repository, invited person, permission, visibility and who sends it. A seat that costs money, or can, is amber. For an organization it says what the plan says about seats ("This uses one paid seat: 7 of 10 used on the Team plan.", all in use, the Free plan, or that the plan could not be read; numbers are never guessed). An e-mail address cannot be compared with the members, and the dialog says so. For a repository it says that GitHub may add a member of the organization directly, or that a personal account's repository may give write access whatever was chosen.
- **Cancel invitation**: a dialog of its own that names the one invitation. Esc, "Back" and "Keep it" send nothing. Both dialogs show only in this section and only in the workspace they were opened in.
- **Missing scope**: organization invitations need `admin:org`. The note says so and shows `gh auth refresh -h github.com -s admin:org` with a button that copies it. The app never runs it. When GitHub refuses without saying why, the same is given as the usual reason.

### Automation and the fake
`COMMIT_BIRD_AUTOMATION` commands: `load-people`, `people-repository <owner/name>`, `type-invite <text>`, `invite <login or e-mail>[;team=<name>][;permission=read|triage|write]`, `invite-understood on|off`, `invite-cancel`, `invite-confirm`, `cancel-invitation <login, e-mail or id>`, `cancel-invitation-keep`, `cancel-invitation-confirm`. `state.json` adds `people` (no token). The fake keeps organizations (members, teams, plan, invitations), users, scopes and the collaborators and invitations of a repository. It checks the body of these writes and refuses another role, a permission above Write or a field more. New faults: a missing scope, 403, 422, a restriction, and a true answer after 4 seconds.

### Tests
Unit tests: `people::tests` (texts, seats, refusals, what cannot be ruled out, answers), `workbench::tests::people` (tick and workspace, choices, nothing stored), `gh::proc`, `gh::mod`, `gh::parse` and `gh::validate` (shapes, bodies, scope, addresses), `crates/mock/tests/gh_people.rs` (the fake and `Gh` through it). `e2e/hidden_desktop_people.py` runs the app on the hidden desktop against the fake and the mock: the first invitation and the first cancel by posted clicks, the rest by automation commands. It compares every write of the run with the exact arguments and body it expects, in order, and also starts Meeting focus during a slow read, a slow write and the check right before a repository invitation.

### Not done in step 4
No check against the real `gh` or GitHub, so the plan, the scope headers and the answers are as GitHub documents them, not as measured. Somebody who gets access between the last read and the repository invitation itself (one call) still has their permission replaced: GitHub offers no conditional write there. The message after it says that this permission replaced the other one. The Copy button of the scope command is drawn but not pressed by the script, because it would change the clipboard of the person at the PC. The selects for team, permission and repository are not operated with the mouse by the script. There is no page to remove a person or to change a role, a team or a permission. An invitation cannot be changed, only cancelled and sent anew. No GitHub Enterprise.
