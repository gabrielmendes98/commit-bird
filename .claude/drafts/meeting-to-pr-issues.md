# Draft GitHub issues: meeting to pull request

Not published. Target if approved: one parent issue and seven sub-issues, label `enhancement`.

---

## 0. [Parent] From meeting to pull request: Board, Code and PRs

Extend the Rust app so a discussion in a meeting can become documentation, tickets, code changes and pull requests.

Flow: meeting -> notes and tickets -> approve a ticket -> plan or start in a terminal -> pull requests -> review -> done.

The live meeting assistant stays the core of the app. Everything here is optional, and nothing from the new panels may interrupt a meeting or affect the overlay.

Steps:
1. Meeting focus, projects and a local ticket board
2. GitHub workspaces through the `gh` login
3. Shared board through GitHub Issues
4. People and invites
5. Code panel with an embedded terminal
6. Pull request panel
7. Auto-review

Rules for every step:
- The existing Rust tests keep passing, and the saved meeting format does not change.
- Tickets are drafts until someone publishes them. Transcripts and recordings stay local.
- A person approves every ticket before code starts. The app never merges.

---

## 1. Meeting focus, projects and a local ticket board

- Meeting focus: `Alt+Shift+M` from any program, on automatically while listening, shows only Meeting, Transcript, History, Context library, Modes, Settings and the overlay. It does not start recording.
- Projects: a group of repositories, found in folders the person chooses and matched by their GitHub address.
- Tickets: created from a saved meeting, then edited, approved and moved. Approval is a status only until the Code panel exists.
- A ticket lists the repositories it affects, each marked Change or Reference. The AI suggests them and the person confirms.
- Board page: TODO, IN PROGRESS, REVIEW, DONE, stored locally in its own files.

Done when:
- Ticket creation works against the mock server.
- New features do not use the shared busy flag or open the overlay.
- The new settings live in their own list, so the parity checks still pass.

---

## 2. GitHub workspaces through the gh login

- Use the existing `gh` login; the app stores no token.
- Support several organizations and accounts, and any repository the person can access as a collaborator.
- Never switch the active `gh` account.
- Show only the actions the person's GitHub role allows.
- A Personal workspace keeps today's behavior. "Ask AI" does not mix workspaces.

Done when: each workspace uses its own account, and missing permissions show GitHub's message with the next step.

---

## 3. Shared board through GitHub Issues

- Each project has a code repository and a board repository.
- The board repository must be private unless the person confirms otherwise.
- A ticket becomes an Issue only when someone publishes it, and the destination is always named.
- Column is a label, owner is the assignee. Changes are fetched periodically.
- Starting work checks that nobody else already started.

Done when: two people see the same board, and an unpublished draft never leaves the PC.

---

## 4. People and invites

- Settings section listing the members of the organization or the collaborators of the repository.
- Owners can invite and cancel, with a confirmation that names the organization, role, team and paid seat.
- Everyone else sees who can invite.

Done when: tested in a spare organization, with no invite sent from automated tests.

---

## 5. Code panel with an embedded terminal

- Terminal tabs per ticket, with a choice of shell and CLI (Claude Code or Codex).
- Approving a ticket opens the session; the person picks "Create a plan" or "Start working". Opening it moves the ticket to IN PROGRESS.
- One session folder per ticket, with one worktree and branch for each Change repository.
- Ticket text is passed as a file, never on the command line.
- The CLI's own permission prompts stay on.
- During Meeting focus, terminals are not drawn and no new session can start.

Start with a test of one terminal tab in GPUI on Windows. An external terminal window is the fallback.

Done when: overlay response, transcription delay and time to first answer stay within the agreed limit while two terminals produce heavy output.

---

## 6. Pull request panel

- One draft pull request for each Change repository, all linked to the ticket.
- List, diff and checks in the app.
- The ticket moves to REVIEW when every Change repository has an open pull request or is marked "no change needed", and to DONE when all are merged.
- Use plain references, because a closing keyword could close the ticket on the first merge.
- Warn before a public pull request includes meeting text.

Done when: a ticket with two repositories reaches DONE only after both merges.

---

## 7. Auto-review

- A different CLI from the author reviews all of the ticket's pull requests together and returns a structured verdict.
- The verdict is shown in the app. Posting it to GitHub needs a click.

Done when: no review is posted and nothing is merged without a person's action.
