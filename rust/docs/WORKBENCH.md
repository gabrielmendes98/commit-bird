# Workbench: from meeting to pull request

Status: step 1 (Meeting focus, projects, local ticket board). Plan: issues 1 to 8 of the repository.

Rules for every part:
- The live meeting assistant is the core. Workbench code never sets `AppState::busy`, never calls `Store::send_state`, and never runs on the shared tokio runtime of `Services` (it has its own).
- Workbench data lives in its own files under the data folder. The meeting format and the settings tables of the original app do not change.
- Tickets are local drafts. Nothing here touches GitHub, git working copies or a CLI.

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
