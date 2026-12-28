# PEOPLE · Meeting participants

[Technical launch plan](README.md#meeting-experience) · [Launch checklist](../../TODO.md#improve-the-meeting-experience) · P1 · Phase 3

## Starting point

Let a reviewer record who attended and correct who spoke without turning a guest list into a transcript or an assignment. Use [meeting-scoped turn and speaker IDs](21-speech-and-speakers.md). A manual roster can be prototyped independently. This release does not require calendar access, meeting-window inspection, contact matching or voice recognition.

| Concept | Evidence and limits |
| --- | --- |
| Participant | A person the user adds to this meeting. An invitation alone leaves attendance unconfirmed. |
| Listener | A meeting role explicitly recorded by the user. Silence cannot establish presence, attention or role. |
| Audio source | The captured input. A shared microphone or system channel can carry many voices. |
| Speaker | A voice group or an individual turn whose attribution the reviewer can correct. |
| Action owner | A proposed responsibility reviewed separately in [TRACE](24-traceable-actions.md). |

## Acceptance criteria

- [x] **PEOPLE-01 · Optional roster** — Add, edit and remove participants for one live or saved meeting. Record attendance as unknown, invited or confirmed by the user. Allow an explicit listener role. A meeting with no roster can still be captured, searched, corrected and saved.
- [x] **PEOPLE-02 · Honest attribution** — Show a neutral speaker label or unknown when evidence is missing. Never infer participation from a spoken name, a silent input, an invitation or another meeting. Two guests with the same display name remain independently selectable using distinct IDs and a visible differentiator.
- [x] **PEOPLE-03 · Correct a speaker** — Offer one turn or all turns of a verified voice in this meeting. Preview the affected count and preserve unrelated one-turn overrides. Never offer a whole-channel rename. Allow clearing an assignment and undoing the change. Use [revision and recovery rules](23-transcript-editing.md) and invalidate affected draft references.
- [x] **PEOPLE-04 · Remove safely** — Before removing a linked participant, show the affected count and ask for confirmation. Unlink the person and revert affected labels to neutral or unknown. Preserve the spoken text, source and timestamps. A listener with no speech creates no empty transcript rows. Saving or removing a person never edits a contact, ticket or GitHub identity.
- [x] **PEOPLE-05 · Scope and privacy** — Keep roster and correction data local to the original profile and meeting through restart, recovery and project changes. Exclude the roster from provider requests, exports and tickets by default. Respect the user’s selected sharing scope. Delete the companion data with the meeting under the [privacy rules](08-privacy.md).

## How to verify

Create a meeting with two people sharing one microphone, one silent listener and one unconfirmed invitee. Give two people the same display name. Mention an absent teammate in conversation. Verify no inferred attendance or ownership. Correct one turn, then a verified voice group, undo and reopen. Check the affected counts and confirm the untouched turns kept their IDs.

Repeat in another profile with the same names. Remove a linked person in the first meeting and inspect saved data, exported Markdown and mock requests. Verify keyboard access and focus restoration on Windows and macOS.

## Implementation references

[Speaker records](../../rust/crates/core/src/workbench/meetings.rs) · [Transcript](../../rust/crates/app/src/ui/home/transcript.rs) · [Saved meetings](../../rust/crates/app/src/ui/home/meetings.rs) · [Meeting scope](13-workspace-removal.md)

## Evidence

| ID | Owner | State | Commit or build | Environment | Result or blocker | Issue, PR or report |
| --- | --- | --- | --- | --- | --- | --- |
| PEOPLE-01–05 | Codex | Verified | [e53c565](https://github.com/gabrielmendes98/commit-bird/commit/e53c56586a8ba760c1d512b900dd4dd0302aa386) | Synthetic meetings on Windows, native Rust and Mac archive checks | Manual grouping, separate identities, corrections, removal and local scope | [Platform checks](21-speech-and-speakers.md#platform-checks) |

Open **Review** from Meeting, Transcript or a saved meeting. **Add participant** records the attendance and listener role the reviewer chooses. **Speaker** changes one confirmed passage or a recognized group. Sharing a microphone alone never creates a voice group.

- The [desktop test](../../rust/e2e/hidden_desktop_review.py) adds two guests with identical names and separate IDs to one passage. Marking one a listener keeps the count at one passage. Assignment and undo produce revisions 2 and 3. Removing the listener requires confirmation. The other guest and the passage ID survive restart.
- The [group test](../../rust/crates/core/tests/review.rs) uses four people and four passages. One individual override stays intact when three passages change together. One undo restores those three. Removing the linked guest requires the correct affected count and restores the neutral label.
- The [request test](../../rust/e2e/hidden_desktop_projection.py) verifies that the roster stays out of assistant, title, recap and ticket requests. The [archive test](../../rust/e2e/meeting_archive.py) opens and cancels both editors without changing older recordings.

The tests use synthetic names. A two-person listening session and a keyboard-only accessibility pass on physical devices remain manual release checks.
