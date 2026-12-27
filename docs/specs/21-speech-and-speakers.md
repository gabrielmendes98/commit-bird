# TURN · Speech and speakers

[Technical launch plan](README.md#meeting-experience) · [Launch checklist](../../TODO.md#improve-the-meeting-experience) · P1 · Phase 2

## Starting point

The current cloud path mixes input frames before recognition. Separate meters cannot tell us who spoke. A turn is a confirmed passage of speech. Preserve its position, evidence and identity so [search](19-live-transcript.md), [corrections](23-transcript-editing.md) and [action links](24-traceable-actions.md) can refer to the same words.

## Proposed data contract

Keep the current plain transcript readable. Add an optional, versioned record scoped to the local profile and meeting. The field names below describe the contract. Choose the storage representation during implementation.

| Field | Meaning |
| --- | --- |
| Meeting ID + turn ID | Stable reference within a profile, independent of list position, timestamp, wording or person name |
| Start and end offsets | Elapsed milliseconds from capture start, including pauses in the clock. Keep unavailable timing unknown. |
| Source | Microphone, system audio, mixed audio or unknown, derived from the actual recognition input |
| Speaker ID | Optional identity for a distinct voice within this meeting. A person can later confirm or correct a label. |
| Text and revision | Confirmed wording and a monotonically increasing revision for changes to text or attribution |
| Interruption events | Separate time ranges and states from [LISTEN](20-listening-intelligence.md), never synthetic speech turns |

## Acceptance criteria

- [ ] **TURN-01 · Durable identity** — Give a passage a stable ID when confirmed. Reuse it across save, load, checkpoint recovery and edits. Keep partial recognition separate. A retried result for the same captured passage cannot create another turn. Two actual utterances of the same words must both survive.
- [ ] **TURN-02 · Time and order** — Use capture offsets rather than response arrival times. Preserve overlap, use a stable tie-breaker for equal offsets, and keep display order after reopening. Reject invalid ranges. Paused audio contributes no words. Imported text without timing stays untimed.
- [ ] **TURN-03 · Source evidence** — Label single-source recognition from the verified input. Show Mixed audio when inputs were combined, even if only one meter moved. Use Unknown when the path supplies no evidence. Device changes affect only later passages. Never infer a speaker from volume or channel alone.
- [ ] **TURN-04 · Voice identity** — Assign neutral labels such as Speaker 1 only when the provider distinguishes voices or a reviewer confirms a grouping. Keep ambiguous turns unassigned. Scope IDs to the meeting and handle ID reuse across provider restarts. Never match a voice to a contact, participant or GitHub user automatically.
- [ ] **TURN-05 · Compatibility** — Open old saved meetings, imported text and existing speaker metadata without rewriting originals on read. Render the plain transcript when the optional record is missing, corrupt or unsupported. Preserve the unreadable record for recovery, indicate unavailable features and disable unsafe source links.
- [ ] **TURN-06 · Consistent writes** — Save turns, events and the plain transcript as one recoverable revision. Interrupt each write step and reopen. Recover the last complete revision or a newer complete checkpoint. Never pair stale text with a newer source reference. Apply the [profile compatibility rules](01-desktop.md) before changing formats.
- [ ] **TURN-07 · Split-input experiment** — Keep mixed recognition as the default while measuring separate streams behind an explicit test option. For the same recorded fixture compare missing and duplicated words, overlapping speech, billed minutes, cost, CPU, memory and latency. Record the provider, language and sample size. Require a documented cost and quality decision before enabling split processing by default.

## How to verify

Feed mic-only, system-only, mixed and unknown inputs through deterministic fixtures. Deliver the third response first, resend the second and repeat one sentence at a later timestamp. Verify the expected IDs, order, sources and transcript after restart. Repeat with a timed pause, an unsupported record version and a provider that supplies no speaker information.

Use the same consented two-voice script on Windows and macOS. Report platform and provider limitations separately. Do not retain raw meeting audio as part of this feature.

## Implementation references

[Audio](../../rust/crates/ai/src/audio.rs) · [Live recognition](../../rust/crates/ai/src/live.rs) · [History](../../rust/crates/core/src/history.rs) · [Speaker metadata](../../rust/crates/core/src/workbench/meetings.rs) · [Live tests](../../rust/crates/ai/src/tests/live.rs)

## Evidence

Attach the compatibility results and mixed versus split measurements using the [tracker format](README.md#how-to-track-work).
