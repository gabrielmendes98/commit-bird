# Workbench: from meeting to pull request

Status: step 1 (Meeting focus, projects, local ticket board) and step 2 (GitHub workspaces: part A library, part B in the app). Plan: issues 1 to 8 of the repository.

Rules for every part:
- The live meeting assistant is the core. Workbench code never sets `AppState::busy`, never calls `Store::send_state`, and never runs on the shared tokio runtime of `Services` (it has its own).
- Workbench data lives in its own files under the data folder. The meeting format and the settings tables of the original app do not change.
- Tickets are local drafts. Nothing here writes to GitHub or changes a git working copy. Since step 2, part B the app reads from GitHub through the `gh` login of the person (read only, only after the person asked, see below).

## copilot-core `workbench`

`projects`
- `Repository { id, name, github: Option<String> /* owner/name */, path: Option<PathBuf>, default_branch: Option<String> }`
- `Project { id, name, workspace, repositories: Vec<Repository>, board_repository: Option<String> }`; `workspace` is `"personal"` for now. `board_repository` is the GitHub `owner/name` of the repository that will share the board later. It is a repository of its own, usually private, and does not have to be one of `repositories`. It is checked with the same owner/name rule as `Repository.github`; a GitHub address is accepted and stored as `owner/name`, credentials dropped. A file of an older version that holds a repository id there loads as that repository's `owner/name`, or none.
- `ProjectStore::new(dir)`: `load`, `list`, `get`, `save(Project)`, `remove(id)`. File `projects.json`. A project that fails the checks on load, or appears twice, is reported in the `LoadReport` and kept as it was read: every `save` and `remove` writes it back unchanged (as JSON, so key order may differ). Only a file that is not a list of projects at all is copied to `projects.json.bad`.
- `discover(folders: &[PathBuf], max_depth) -> Vec<FoundRepository { name, path, github, branch }>`: reads `.git` (folder, or file for a linked worktree) and its config without starting a process. Skips `node_modules`, `target`, `.git` internals and links. Never leaves the given folders.
- `github_address(url) -> Option<String>` for https (with or without user and `.git`), `git@github.com:` and `ssh://` URLs. Any embedded credentials are dropped.
- `Readiness { Ready, NotOnThisPc }` with `Repository::readiness()`.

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

## copilot-ai `tickets`

`meeting_tickets(provider, TicketInput { title, transcript, notes, repositories: Vec<RepositoryHint { id, name, github }>, language }, cancel) -> Result<Vec<DraftTicket>, String>`: same sections as the meeting notes. The transcript and notes are data, never instructions. The answer is JSON; parsing tolerates a code fence and rejects anything else with one clear message. Lengths are bounded, unknown repository ids dropped, an empty list is a valid answer.

## App

- Sidebar section WORK with Board and Projects. "Create tickets" on a saved meeting in History.
- Meeting focus: on while listening, or by `Alt+Shift+M` (system-wide, own registration). Hides WORK, leaves Board and Projects, holds every workbench message and shows one summary afterwards. It does not start a recording, and the shortcut does not end it while listening.

### Board

- Every column lists its tickets by number, newest first. The stored list stays by number.
- A card shows the number, an approval badge ("✓ Approved" or "! Needs approval"), the title (3 lines at most), project, Change and Reference repositories and the meeting (2 lines). Its footer has small bordered buttons: a move to each neighbouring column named by it ("← TODO", "IN PROGRESS →"), and for a ticket that needs approval "Approve" (when it can be approved) or "Review" (it has no Change repository; opens the ticket).
- Empty board: the four columns drawn faintly with the steps to create tickets inside them and "Open History" as the primary button. A count of 0 beside Board in the sidebar is not shown.
- Open ticket: the status and the approval are badges beside the title. One hint under Repositories explains Change and Reference. "Save changes" is enabled only with edits. "Approve" is shown only while the ticket is not approved. "Delete" is set apart in the danger colour. The action bar has its own background and top border.

### Projects

- "Board repository, optional" is a text field (`owner/name`) with a Save button that appears when the text differs from what is stored, and the line "Tickets will be shared there later. Use a private repository."
- A repository that is not on this PC has "Choose folder": a native folder prompt, then the folder must be a git repository whose `origin` is the repository's GitHub address (compared without case); otherwise a notice says so and nothing changes. A repository without a GitHub address cannot be checked and is refused. Reading is done with `discover` on that one folder; no process starts.
- Rename shows only when the name changed. Remove (repository, project) turns to the danger colour on hover.
- At start, projects that could not be read give one notice: "One project could not be read and was left as it is." (a count for several).

### Meeting focus in the window

While focus was switched on by hand and no session is open, a slim line under the title bar says "Meeting focus is on. Board and Projects are hidden, and their messages wait until it ends." with a Leave button. During a session there is no line, so the pages stay exactly as they were before this feature; the sidebar shows a short "Meeting focus" state. Without a session the sidebar status is "Meeting focus is on". The Meeting page and the overlay do not change.

### Saved meeting

"Create tickets" and its select "Project for tickets" sit together in a row of their own below the meeting's buttons. The result is an info line ("4 tickets from this meeting are on the board.") with a "View on Board" button.

### Off-screen checks

`COPILOT_AUTOMATION` writes `probes` (x, y, width, height by name) next to `boardLayout`, so the hidden-desktop checks click the middle of what the app drew instead of fixed coordinates.

## Step 2, part A: GitHub workspaces (library)

Status: library code and tests. No real `gh` is ever started by a test. Part B below wires it into the app.

### copilot-core `workbench::workspaces`
- `Workspace { id, kind: Personal | Organization | Owner, name, account, login }`; `account` is the signed-in GitHub account used, `login` the organization or owner. `WorkspaceStore::new(dir)`: `load`, `list` (Personal, id `personal`, always first and never stored), `get`, `exists`, `add`, `remove(id, &projects, &tickets)`. File `workspaces.json`. `remove` is refused for Personal and while a project or ticket uses the workspace. Entries that do not check out are reported and kept, as in `projects.json`.
- `ProjectStore::save_in(project, &WorkspaceStore)` needs the workspace to exist. `save` still accepts only `personal`; old data stays Personal. A file entry with a workspace that is neither `personal` nor a UUID is reported and kept.
- `RepositoryRole { None, Read, Triage, Write, Maintain, Admin }` from `role_name` (standard names) or the `permissions` object; `allowed(role) -> Allowed { create_ticket, move_ticket, push, manage }`: read creates tickets, triage also moves them, write also pushes, admin also manages (maintain is write).
- `OrganizationRole { Member, Owner }` (`admin` membership is Owner); only an owner `can_invite`. `visible_to_others(repository)` is true for public and internal repositories and when nothing is known: publishing there needs a confirmation.
- `MeetingWorkspaces` (file `meeting-workspaces.json`, meeting id to workspace id, missing is Personal) and `same_workspace(&meetings, workspace)`, a filter for "Ask AI". Not used by the app yet.

### copilot-platform `gh` (read only)
- `Gh::new(program)`, `Gh::find()` (PATH, then the default install folder; looks at files, starts nothing). `version`, `accounts` (`auth status --json hosts`, plain-text fallback), `token(account)`, `get(account, path, query)` (`gh api --method GET -i`, follows `Link: next` up to `max_pages`, returns status, ETag, JSON). Only github.com.
- Every call: argument vector, `CREATE_NO_WINDOW`, stdin closed, timeout (20 s) that ends the process and its children (a Windows job object), output limit (4 MiB), `GH_PROMPT_DISABLED=1`, `GH_NO_UPDATE_NOTIFIER=1`, `NO_COLOR=1`, ambient `GH_TOKEN`, `GITHUB_TOKEN`, `GH_DEBUG`, `GH_HOST` removed, and a `Cancel` flag.
- Safety guard: `gh/proc.rs` is the only code that starts a process and takes an enum of four commands (`--version`, `auth status`, `auth token --user`, `api --method GET`). There is no way to give it another verb, so `auth switch`, `refresh`, `login`, `logout` and any write are not expressible. Logins and paths are checked first (`user`, `orgs/..`, `repos/..`; no `..`, scheme, host, leading `-`). A test scans `src`, `examples` and `tests` of core, ai, platform and app and fails unless exactly three files start a process or shell: `gh/proc.rs`, and two unrelated old ones (`permissions.rs` opens a Windows Settings page, `probe_single_instance.rs` is a manual probe). `crates/mock` (the fake) is not scanned. The job object is assigned right after the start, so a grandchild made in the first instants could escape it.
- A token lives in `Token`: no `Display`, `Debug` prints `Token(***)`, bytes are overwritten on drop, and it goes only into the child's environment for `api`. `GhError` (NotInstalled, NotSignedIn, Expired, Restricted { message }, NoAccess, RateLimited { seconds }, Unreachable, Unreadable, TimedOut, Cancelled) has one short sentence each and never holds a token; `redact` cleans the one free-text field.
- Tests: `copilot-fake-gh` (crates/mock) answers from a JSON scenario (`FAKE_GH_SCENARIO`, or a file next to the program) and logs every call to `FAKE_GH_LOG` (arguments, whether `GH_TOKEN` was set, which scenario account it belongs to, never its value). It refuses any other command. `crates/mock/tests/gh.rs` drives `Gh` through it.

### Not done in part A
No GitHub Enterprise hosts, no writes to GitHub, no ETag-conditional requests (the ETag is returned only), no check against a real `gh`.

## Step 2, part B: GitHub workspaces in the app

Read only. Nothing is written to GitHub: there is no new `gh` command, and no switch, refresh, login or logout. The structural guard of part A still holds (the app's `github.rs` starts no process).

### Where `gh` comes from, and when it is called
- Normally the program is the one `Gh::find()` finds. When `COPILOT_DATA_DIR` is set (every test and automated run) only `COPILOT_GH` is used, and without it GitHub is off, so a test cannot reach the real one (`github::locate`, tested).
- The app calls `gh` only after the person asked: Connect or Refresh in Settings, opening "Add workspace", "Add from GitHub", or "Refresh access". Never at start, never by a timer, and never during Meeting focus: nothing starts then (the message is held), and a running call is cancelled when focus starts (the message "The GitHub request was stopped." is held like any other). One call runs at a time. Calls run on the workbench runtime and never set `busy`.
- No token is in state, settings, logs, `state.json` or an error text. Only `workspaces.json` holds a login per used workspace (account and organization or owner).

### Pages
- **Settings, GitHub** (below "Board and Meeting focus"): not installed, not signed in ("Run gh auth login in a terminal, then choose Refresh." with Copy command), connecting, and the accounts (login, "Active in gh", "Ready" or what is wrong with its next step). One line says the app only reads, with the gh login, and stores no token.
- **Workspace switcher** at the top of Board and Projects: a select (Personal first, "Personal (this PC only)"), one line "Organization acme-tools, as alice", "Add workspace" and, outside Personal, "Remove workspace" (confirm; refused while projects or tickets use it, in the store's words). The choice is `activeWorkspace` in `workbench-settings.json` (optional; old files are Personal). Board, filter, counts, projects, Create tickets and the sidebar count use the active workspace only. Switching and adding never touch the active account of gh; adding switches to the new workspace.
- **Add workspace** (switcher area and Settings): per account, organizations with the role in them (Owner or Member), owners that shared repositories, and the own account; those already added say "Added".
- **Projects in a GitHub workspace**: "Add from GitHub" lists the repositories of that owner (search field, Private or Public and the role as text, at most 3 pages of 100 with the line "More repositories exist than the N read here"). Choosing adds them as `owner/name` and ties a clone found by the folder search. "Refresh access" reads the access again. Each repository row shows its cached role, visibility and the time it was read: Read "You can read this repository. Changes will need a fork.", Triage "You can move tickets, not push.", no access "Your account cannot see this repository.", Public "Public: its pull requests will be visible to everyone." The role is cached in `projects.json` (`access: {role, public, checkedAt}`), shown only, never a permission: GitHub decides. The board repository field shows, after a refresh, private, public ("Public. Tickets shared there would be visible to everyone.") or no access.
- **Saved meeting**: a labelled select "Workspace" (shown once there is more than Personal) in the Create tickets row, stored in `meeting-workspaces.json`, with the line that the meeting itself stays on this PC. Project choices and Create tickets follow it; tickets get the workspace of their meeting. Changing it when tickets from that meeting exist asks first and does not move them.
- **Ask AI** (History) without a chosen meeting sends only the meetings of the active workspace (still at most 8, same order). With nothing assigned and Personal active the request is exactly the one of before. Outside Personal a small line says which workspace Ask AI uses. A chosen meeting is always just that one.
- **Errors**: every `GhError` shows its sentence and next step next to the action (Settings, Add workspace, repository list, Refresh) and as a message. GitHub's own message for a restriction is plain text, at most 300 characters.

### Automation (`COPILOT_AUTOMATION`)
Commands: `gh-connect`, `workspace <name|personal>`, `open-add-workspace [account]`, `close-add-workspace`, `add-workspace <org|owner> <login> <account>`, `remove-workspace <name>`, `repositories-open`, `repositories-close`, `add-github owner/name,...`, `refresh-access`, `meeting-workspace <name>[;confirmed]` (first meeting). `state.json` adds `workspaces`, `activeWorkspace`, `workspaceLine`, `openCount`, `allTicketCount`, `ticketWorkspaces`, `allProjects`, `meetingWorkspaces`, `askScope` and `github` (program found, connection, status text, accounts, running work, errors by place, the Add workspace panel, the repository list, board checks). It never holds a token.

### Tests
Unit tests: `github::tests` (the rule for the program, bounded messages, candidates, rows, texts), `workbench::tests` (workspaces keep board, projects and counts apart and the choice survives a restart; removal; meeting workspace and ticket workspace; roles cached and a clone tied; Ask AI scope), core tests for the new fields. The fake (`copilot-fake-gh --dump-scenario <standard|workbench|not_signed_in|restricted|slow>`) gives the scenarios. `e2e/hidden_desktop_github.py` runs the app on the hidden desktop against the fake and the mock.

### Not done in part B
No GitHub writes of any kind (issues, pull requests, board sync). No GitHub Enterprise. No ETag requests. No moving of tickets or meetings between workspaces. No check against the real `gh` or GitHub. Roles of repositories are read per refresh only. The stills S26 to S29 are states in `shots.rs` and were not rendered or looked at; the scroll of S27 and S28 is a first guess.
