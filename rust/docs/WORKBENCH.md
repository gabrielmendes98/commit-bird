# Projects, boards and GitHub access

## Opening an existing profile

Choose a project directly on Meeting, Board or through the command menu. The app distinguishes duplicate names by account and repository or folder. It reconnects existing tickets, sessions and meetings by ID and preserves account boundaries. If an old destination cannot be resolved, choose a project or **No tickets** before drafting. Opening a profile does not publish changes or launch a coding assistant.

The profile keeps owner and account records for compatibility. A project is the target for new work. See [migration evidence](../../docs/specs/delivery-evidence.md) and [meeting recovery](MEETINGS.md#project-selection-and-recovery).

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

Right-click a Board card or open its **…** menu to choose **Edit ticket** or **Delete ticket**. Check the ticket number and title before confirming deletion. Deleting a shared ticket leaves its GitHub issue in place and stops Commit Bird from importing it again.

### What happens by itself

A meeting with a selected project can [produce local drafts](MEETINGS.md#automatic-tickets) when it ends. Publishing, assigning an issue and starting work require an explicit action. Ticket progress can also follow session and pull request state. Automatic drafting waits during Meeting focus. It can resume interrupted requests on restart and skips meetings that already have tickets. A failed request waits for **Retry tickets**. The workspace is stored independently of ticket eligibility. See [Project selection and recovery](MEETINGS.md#project-selection-and-recovery).

Draft requests keep the original meeting account through completion, including requests without a project. Switching the visible board leaves the request alone. Reassigning the meeting, changing its saved account, removing its recording or replacing its project on disk stops late drafts. The account and project checks read the saved files without repairing them. Existing tickets stay with their original project.

For long meetings, [ticket drafting](../crates/ai/src/tickets.rs) and [meeting notes](../crates/ai/src/notes.rs) use overlapping transcript sections so a decision near a boundary keeps its context. Each section uses one answer and combining the results takes one more. If a single-section meeting returns no ticket drafts, Commit Bird asks once more. The final list can still be empty.

A name in a transcript becomes the **suggested owner** of a draft only when it is one of the speakers of that meeting. It is a word on the card. GitHub hears of it only when a person assigns the issue.

## GitHub accounts

- In **Settings → GitHub accounts**, choose **Connect** or **Refresh**. Each card shows the login, sign-in status and connected owners. If sign-in has expired, follow the instructions on that card and refresh.
- Choose **Connect repository owner** on the account you want to use. Check the login above the list, then choose **Connect** beside an organization, a shared repository owner or your own login. An existing connection says **Connected**. If the selected login becomes unavailable, refresh the accounts and try again. The app never switches to another login to load those owners.
- Connecting an owner selects it for Board and Projects without changing the active GitHub CLI login. Save or discard unfinished changes first. To return to an existing project, open its card in **Projects**. The saved `activeWorkspace` in `workbench-settings.json` is still read for compatibility.
- Connected projects offer **Add from GitHub**. Use **Refresh access** to update the cached role and visibility. GitHub decides current permissions. Before publishing, check whether the board repository is public.
- In **Saved meetings**, use **Link project** to associate a meeting without a ticket. **Create tickets** lets you review the project separately. Existing tickets stay in their original project.
- **Ask AI** in Saved meetings asks you to choose a source when your profile has multiple accounts or ownership links. That choice stays in this window independently of the board. A general question includes at most eight matching meetings from the chosen source, newest first. The app checks the reviewed meeting IDs and their account links again before sending. Changing the board never expands the selection. Opening one meeting sends only that meeting. If ownership links cannot be read, open one meeting or restore the profile before asking about a group.

The [GitHub CLI adapter](../crates/platform/src/gh/mod.rs) uses the selected login for each operation. It does not switch the active `gh` account. Only validated requests can be sent. Keep tokens out of profiles, diagnostics and test logs. See [Git authentication](CODE_PANEL.md#signing-in) for fetch and push.

## Shared boards

- A write happens only right after an action of the person in the app: Publish, Save to GitHub, a Move (Start included) or Take over. Never from a timer, at start-up, in a retry loop or from an AI answer. A failed write is shown, and tried again only by the person.
- Refresh and periodic reads never write. Meeting focus cancels reads and blocks new work. A write already in progress finishes and its message waits until focus ends.
- The destination is the board repository of the ticket's project, `owner/name`, validated. Without one, Publish says where to set it.
- What leaves the PC: title, description, acceptance, questions, the `owner/name` of the ticket's repositories that have a GitHub address, the project name. Never the transcript, notes, meeting title, local paths, or the excerpt (only with "Include the meeting excerpt", per ticket, default off). Text is neutralised: a zero-width joiner after `@`, after `#` before a digit, after the first letter of `close(s|d)`, `fix(es|ed)`, `resolve(s|d)` and of `GH` in `GH-12`; `<` becomes `&lt;` so no comment can start. Bounded: title 256 characters, body 64 000 bytes (the marker is kept whole, the readable part is cut).
- What is read from Issues is text of other people: plain text, bounded, never a path or a command. An issue is ours only with the label `commit-bird`, no pull request, and exactly one valid hidden marker `<!-- commit-bird:v1 {json} -->` (at most 56 000 bytes, `deny_unknown_fields`, ticket limits, repositories only as validated `owner/name`, ticket id a UUID; `<`, `>`, `&`, `@`, `#` inside it are written as `\u` escapes). Others are ignored. The marker holds the ticket fields; the title is the issue's own (a rename on GitHub is read). Edits to the readable body on GitHub are not read.
- Approval stays on this PC and for one revision. A change that comes from GitHub (content or column) is a new revision, so the approval is lost and the person who runs the code approves again. The person's own writes (Save, Move) keep it.

Use the GitHub issue number across computers. Local ticket numbers can differ. The [sharing format](../crates/core/src/workbench/sharing.rs) and [synchronization code](../crates/app/src/workbench/shared.rs) define conflict and retry handling. Refresh after an uncertain write before trying again. Pull requests use a [separate draft and review workflow](PULL_REQUESTS.md).

## People and invitations

- Nothing is read until the person presses "Load people", Refresh or Invite. Never at start-up, when Settings opens, from a timer or from an AI answer. What was read stays in memory: nothing about people is written to the data folder, and another workspace or repository forgets it, with any open panel.
- A write happens only from an open confirm panel, with what that panel shows and nothing else. An invitation also needs the tick "I checked who is invited, and where". The panel closes as the write starts, so a second press finds nothing to send.
- Only an owner of the organization, or somebody with admin access to the repository, gets the form. Others see who can invite.
- Somebody who has access or an invitation already is refused in words. What cannot be ruled out (a list that was refused, or is longer than what was read) is refused too. For an organization with a long member list GitHub is asked about the one person.
- On confirmation the app checks the saved identity, reads the current GitHub role, membership and pending invitations, then checks the saved identity again. A different recipient ID, team, seat warning, repository visibility or owner type requires another review. This also guards against changing an existing collaborator's permissions.
- Cancellation requires the same account, destination and one matching pending invitation. If the account file is missing, ambiguous or changed, reopen the app and review the account. No write is retried automatically.
- Organization invitations grant Member access and at most one team. Repository invitations offer Read, Triage or Write. Existing collaborators cannot be edited or removed here. **Race condition** — If someone gains access after the last check but before the invitation reaches GitHub, the requested permission can replace their new one. Review the result with a repository administrator.
- If the response is lost, refresh the invitation list. The request may have reached GitHub. The app does not retry it automatically.
- Meeting focus stops new calls and cancels reads, including checks before sending or cancelling an invitation. A write already in progress finishes. Its message waits until focus ends and the list is marked as stale.

See [permission checks](../crates/app/src/people.rs) and [invitation handling](../crates/app/src/workbench/people.rs). Use the [Windows regression suite](../TESTING.md#windows-regression-suite) with the `github`, `projects`, `shared` and `people` cases for local verification. These cases use a GitHub stand-in.
