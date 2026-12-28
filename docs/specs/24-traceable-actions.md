# TRACE · Traceable meeting actions

[Technical launch plan](README.md#meeting-experience) · [Launch checklist](../../TODO.md#improve-the-meeting-experience) · P2 · Phase 4

## Starting point

A reviewer should be able to open the exact words behind a proposed decision or task, verify the wording and choose what to do next. Extend existing meeting and excerpt links with [turn references](21-speech-and-speakers.md). Keep the [original project and account](07-workspaces.md) through retries. Tickets remain optional for coding.

## Example review

| Time | Confirmed words | Expected interpretation |
| --- | --- | --- |
| 16:04 | “Can we ship on Thursday?” | A question. Leave the due date unset. |
| 16:09 | “Only if the staging retries pass.” | A condition on release. Preserve it in the proposal. |
| 16:24 | “I’ll run the checks and report back.” | Propose “Run the staging retry checks” with links to 16:09 and 16:24. Confirm the owner separately. |

## Acceptance criteria

- [x] **TRACE-01 · Link evidence** — Save one or more local references to the original profile, meeting, turn ID and revision for each transcript-backed recap decision, action or draft ticket. Display timestamps when known. A generated quote or timestamp alone cannot establish a link. Distinguish an unverified suggestion or manually entered task from a sourced action.
- [x] **TRACE-02 · Open and return** — Open the exact supporting passage with nearby lines highlighted in context. Navigate multiple references and return to the same recap or draft with edits and scroll position intact. For older records, offer the original meeting or excerpt where available. Never fabricate timing or search another meeting for matching text.
- [x] **TRACE-03 · Review changes** — Validate every reference before accepting a proposal and again before publication. If [wording or attribution changes](23-transcript-editing.md), show the affected passage and require renewed review. When a meeting is deleted or inaccessible, mark the source unavailable without exposing another profile’s content. Preserve the draft and require explicit review before proceeding without a source.
- [x] **TRACE-04 · Review destination** — Show wording, conditions, proposed date, project, board, repository and account before creating or publishing work. Leave uncertain owners and dates blank. Never map a [speaker or listener](22-meeting-participants.md) to an assignee automatically. Changing the visible board or signing in elsewhere cannot redirect a draft. Missing access blocks publication until the destination is reviewed.
- [x] **TRACE-05 · Separate actions** — Keep proposal, local ticket approval, GitHub publication and starting Code distinct. Viewing a transcript, following a link or retrying a recap cannot send a GitHub write or launch a CLI. Preview outgoing content and exclude private notes, internal paths and local source IDs. Respect the user’s excerpt choice. Keep direct Codex and Claude Code access available without tickets under existing account checks.
- [x] **TRACE-06 · Safe retry** — Persist a stable proposal identity and its accepted ticket link. Repeated clicks, retries and recovery after a lost response must produce at most one ticket per accepted proposal at its confirmed destination. Reconcile an uncertain remote result before retrying. If it cannot be verified, leave the write pending and show a recovery action.

## How to verify

Use the sample above and two disposable projects with similar names under different accounts. Follow both links. Change one word and a speaker, undo one edit and attempt publication. Verify the new revision requires review. Switch boards and restart between acceptance and publication. Simulate a lost response after a successful remote create and retry twice. Count local records, remote issues and CLI launches.

Repeat with a deleted meeting, revoked access, an imported transcript with no timestamps and a distinctive private note. Test the review flow on Windows and macOS. Confirm no text leaks across accounts, no duplicate issue appears and both ticket-free launchers still work. Use a fake GitHub service for failure injection and separate evidence for an authorized sandbox run.

## Implementation references

[Recap](../../rust/crates/app/src/ui/home/recap.rs) · [Draft review](../../rust/crates/app/src/ui/home/tickets.rs) · [Ticket records](../../rust/crates/core/src/workbench/tickets.rs) · [Project selection](13-workspace-removal.md) · [Recap checks](../../rust/e2e/hidden_desktop_recap.py) · [Workbench checks](../../rust/e2e/hidden_desktop_workbench.py)

## Evidence

| ID | Owner | State | Commit or build | Environment | Result or blocker | Issue, PR or report |
| --- | --- | --- | --- | --- | --- | --- |
| TRACE-01–06 | Codex | Verified | [e53c565](https://github.com/gabrielmendes98/commit-bird/commit/e53c56586a8ba760c1d512b900dd4dd0302aa386) | Local proposals, Windows desktop, simulated issue publication and native Rust tests | Explicit passage links, stale review, pinned destination and reconciliation | [Platform checks](21-speech-and-speakers.md#platform-checks) |

Open **Sources** beside a decision or action, or **Meeting sources** on a draft. Review the surrounding speech, select one or more passages and save the links. A generated time hint leaves the suggestion unverified. Changed wording or a changed speaker requires fresh review. Deleted or inaccessible sources suppress the excerpt and require an explicit decision to publish without the source.

- In a separate Windows walkthrough, two meetings held identical text from the conditional release example. Linking the condition and commitment left the Thursday question out of the action. **Next source** moved to the commitment. Cancel kept both links. A decision and action linked to the condition both became stale after editing it. The second meeting stayed byte-for-byte unchanged. No provider calls or tickets resulted from reading and editing links.
- The [recap test](../../rust/e2e/hidden_desktop_recap.py) selects one action, creates one local ticket and verifies its ID against the reserved ID. Editing the source keeps the original reference until the user confirms the new revision. An imported decision stays untimed even when its text contains a suggested time.
- The [retry test](../../rust/crates/core/tests/review.rs) links two passages, changes a speaker, undoes it and rejects both stale versions. It reserves two IDs, saves the first ticket, reloads and retries the whole batch twice. Two proposals yield two local tickets. Changing the account or workspace blocks redirection. The generated IDs remain inside the disposable test profile.
- The [publication test](../../rust/e2e/hidden_desktop_shared.py) separates local approval and GitHub publication. A lost response produces one simulated issue. An incomplete search blocks another write. A complete search finds the original beyond the first three pages and links it without a second create. The preview checks the account, board, issue body, visibility and explicit excerpt selection.
- Following a reference opens a local dialog. It does not launch a CLI. Direct Codex and Claude Code sessions still work without tickets.

This verification creates no real GitHub issues. It uses the local GitHub test service for failure and retry scenarios.
