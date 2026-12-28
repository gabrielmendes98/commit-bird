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

- [x] **TURN-01 · Durable identity** — Give a passage a stable ID when confirmed. Reuse it across save, load, checkpoint recovery and edits. Keep partial recognition separate. A retried result for the same captured passage cannot create another turn. Two actual utterances of the same words must both survive.
- [x] **TURN-02 · Time and order** — Use capture offsets rather than response arrival times. Preserve overlap, use a stable tie-breaker for equal offsets, and keep display order after reopening. Reject invalid ranges. Paused audio contributes no words. Imported text without timing stays untimed.
- [x] **TURN-03 · Source evidence** — Label single-source recognition from the verified input. Show Mixed audio when inputs were combined, even if only one meter moved. Use Unknown when the path supplies no evidence. Device changes affect only later passages. Never infer a speaker from volume or channel alone.
- [x] **TURN-04 · Voice identity** — Assign neutral labels such as Speaker 1 only when the provider distinguishes voices or a reviewer confirms a grouping. Keep ambiguous turns unassigned. Scope IDs to the meeting and handle ID reuse across provider restarts. Never match a voice to a contact, participant or GitHub user automatically.
- [x] **TURN-05 · Compatibility** — Open old saved meetings, imported text and existing speaker metadata without rewriting originals on read. Render the plain transcript when the optional record is missing, corrupt or unsupported. Preserve the unreadable record for recovery, indicate unavailable features and disable unsafe source links.
- [x] **TURN-06 · Consistent writes** — Save turns, events and the plain transcript as one recoverable revision. Interrupt each write step and reopen. Recover the last complete revision or a newer complete checkpoint. Never pair stale text with a newer source reference. Apply the [profile compatibility rules](01-desktop.md) before changing formats.
- [x] **TURN-07 · Split-input experiment** — Keep mixed recognition as the default while measuring separate streams behind an explicit test option. For the same recorded fixture compare missing and duplicated words, overlapping speech, billed minutes, cost, CPU, memory and latency. Record the provider, language and sample size. Require a documented cost and quality decision before enabling split processing by default.

## How to verify

Feed mic-only, system-only, mixed and unknown inputs through deterministic fixtures. Deliver the third response first, resend the second and repeat one sentence at a later timestamp. Verify the expected IDs, order, sources and transcript after restart. Repeat with a timed pause, an unsupported record version and a provider that supplies no speaker information.

Use the same consented two-voice script on Windows and macOS. Report platform and provider limitations separately. Do not retain raw meeting audio as part of this feature.

## Implementation references

[Audio](../../rust/crates/ai/src/audio.rs) · [Live recognition](../../rust/crates/ai/src/live.rs) · [History](../../rust/crates/core/src/history.rs) · [Speaker metadata](../../rust/crates/core/src/workbench/meetings.rs) · [Live tests](../../rust/crates/ai/src/tests/live.rs)

## Evidence

| ID | Owner | State | Commit or build | Environment | Result or blocker | Issue, PR or report |
| --- | --- | --- | --- | --- | --- | --- |
| TURN-01–07 | Codex | Verified | [e53c565](https://github.com/gabrielmendes98/commit-bird/commit/e53c56586a8ba760c1d512b900dd4dd0302aa386) | Native Rust tests, Windows desktop and offline speech | Stable IDs, timing, source changes, legacy history, recovery and an opt-in comparison | [Platform checks](#platform-checks) |

### What changed

The local history file still contains the readable transcript. Its optional version 1 review stores passages, participants, editing history, interruptions and references. [History](../../rust/crates/core/src/history.rs) writes one complete revision. Provider and export code reads the public meeting fields. Existing meetings keep their original bytes until the reviewer saves. Corrupt or newer review data disables editing and linking while preserving readable text and the original record.

[Live tests](../../rust/crates/ai/src/tests/live.rs) delay a result, repeat a sentence and change the capture route. [Review tests](../../rust/crates/core/tests/review.rs) deliver the third passage first, repeat the second ID and check equal offsets, overlap, invalid ranges and untimed imports. A failed save before the final write leaves no searchable meeting. [Recovery tests](../../rust/e2e/hidden_desktop_recovery.py) cover interrupted writes and two restarts.

### Mixed or separate recognition

**Keep mixed recognition as the default.** The second phrase survived on separate inputs in this fixture. That path processed 1.90 times as much audio. The experiment uses a closed grammar and provides no basis for predicting commercial speech quality, billing rounding or latency.

[Reproduce the comparison](../../rust/e2e/compare_inputs.ps1) from the Rust directory on Windows with Microsoft David Desktop, Microsoft Zira Desktop and the en-US System.Speech recognizer. Build the [mixer probe](../../rust/crates/ai/examples/input_probe.rs) with `cargo build --locked -p commit-bird-ai --example input_probe`. Run `pwsh -NoProfile -File e2e/compare_inputs.ps1 -Mode mixed` and repeat with `-Mode split`. Each process synthesizes the same two four-word sentences in memory at 16 kHz. The second begins 350 ms after the first. No meeting audio is retained.

| Input | Submitted audio per trial | Missing / extra words | Recognition wall time | CPU time | Peak host memory | Billed minutes / cost |
| --- | --- | --- | --- | --- | --- | --- |
| Mixed | 2.990 s | 4 / 0 | 114 ms | 125 ms | 136.8 MiB | 0 / $0 |
| Separate | 5.695 s | 0 / 0 | 135 ms | 156 ms | 139.8 MiB | 0 / $0 |

One synthetic script, five trials per mode, alternating order. Word counts were identical across trials within each mode. Timing and memory are medians for the recognition host. The timer excludes synthesis and mixing. The extra count includes any duplicated words.

### Platform checks

| System | Checks and results |
| --- | --- |
| Windows 10 Pro x64 build 19045 | 559 checks in 17 isolated desktop suites plus 69 in the terminal. Ten additional checks covered the conditional release example. A further seven keyboard and focus checks covered Escape, editor focus, draft retention across a page switch and returning to the recap. 392 core and AI tests passed. |
| [Windows Server 2025](https://github.com/gabrielmendes98/commit-bird/actions/runs/52393097849/job/162062373179) | 1,167 Rust tests, 32 bridge and packaging tests and 2,292 desktop checks in 38 suites passed. The 84 simulated board checks include publication after a lost response. |
| [macOS 26 arm64 tests](https://github.com/gabrielmendes98/commit-bird/actions/runs/52393097849/job/162062372821) | 1,168 Rust and 32 bridge and packaging tests passed. The source switch test waits for the audio worker to acknowledge its command. |
| [macOS 26 arm64 package](https://github.com/gabrielmendes98/commit-bird/actions/runs/52393097849/job/162062373589) | 72 native desktop checks passed. |
| [macOS 26 Intel package](https://github.com/gabrielmendes98/commit-bird/actions/runs/52393102635/job/162062388856) | 72 native desktop checks passed. |
| [macOS 15 arm64 package](https://github.com/gabrielmendes98/commit-bird/actions/runs/52393211590/job/162062761354) | 72 native desktop checks passed with unsupported local speech handled. |

The standard Rust runs skip the separate API contract and public avatar smoke tests on each platform. They are outside the counts above. The hosted Mac environments reported local speech as unsupported.

**Faults observed during verification.** An offset at the start of a word caused the transcript reader to miss a confirmation. The corrected offset starts at the separator and the listening replay passed all 21 checks. A fixed sleep in the audio test caused an intermittent extra cut on macOS. Waiting for the worker passed 50 consecutive Windows repetitions and the Mac suite. A separate Mac run left an idle dialog waiting for a frame. Opening and closing a dialog now requests one native display pass. The three package checks used the original timeout.

**Timing variation.** Windows file reading exceeded the existing 50 ms UI limit during concurrent tests (86 ms) and on an isolated attempt (52 ms). Two isolated reruns measured 22 ms and 45 ms, the latter on the final build. The earlier hosted terminal check dropped a character on shell startup. Both the local rerun and final hosted run passed 69/69.

The meeting regressions use isolated profiles, simulated capture, local providers and a simulated GitHub service. Native Mac package checks exercise the archived meeting UI without starting capture. A consented two-person headset recording on physical Windows and Mac devices and a metered provider comparison remain separate release checks. Neither was performed for these results.
