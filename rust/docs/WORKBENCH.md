# Workbench: from meeting to pull request

Status: step 1 (Meeting focus, projects, local ticket board). Plan: issues 1 to 8 of the repository.

Rules for every part:
- The live meeting assistant is the core. Workbench code never sets `AppState::busy`, never calls `Store::send_state`, and never runs on the shared tokio runtime of `Services` (it has its own).
- Workbench data lives in its own files under the data folder. The meeting format and the settings tables of the original app do not change.
- Tickets are local drafts. Nothing here touches GitHub, git working copies or a CLI.

## copilot-core `workbench`

`projects`
- `Repository { id, name, github: Option<String> /* owner/name */, path: Option<PathBuf>, default_branch: Option<String> }`
- `Project { id, name, workspace, repositories: Vec<Repository>, board_repository: Option<String> }`; `workspace` is `"personal"` for now.
- `ProjectStore::new(dir)`: `load`, `list`, `get`, `save(Project)`, `remove(id)`. File `projects.json`.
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
- Approving needs a title and at least one Change repository. Moving out of TODO needs an approval; moving back to TODO is always allowed.

`settings`
- `WorkbenchSettings { focus_hotkey (default "Alt+Shift+M"), repo_folders: Vec<PathBuf> }`, file `workbench-settings.json`, with `validate(&Env)`: the hotkey must parse and must not repeat a shortcut of the main settings. Empty switches it off.

## copilot-ai `tickets`

`meeting_tickets(provider, TicketInput { title, transcript, notes, repositories: Vec<RepositoryHint { id, name, github }>, language }, cancel) -> Result<Vec<DraftTicket>, String>`: same sections as the meeting notes. The transcript and notes are data, never instructions. The answer is JSON; parsing tolerates a code fence and rejects anything else with one clear message. Lengths are bounded, unknown repository ids dropped, an empty list is a valid answer.

## App

- Sidebar section WORK with Board and Projects. "Create tickets" on a saved meeting in History.
- Meeting focus: on while listening, or by `Alt+Shift+M` (system-wide, own registration). Hides WORK, leaves Board and Projects, holds every workbench message and shows one summary afterwards. It does not start a recording, and the shortcut does not end it while listening.
