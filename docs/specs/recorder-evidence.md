# Meeting recorder verification

## Scope

The initial Wispr Flow inspection was read-only. The meeting was already running. The [invitation](25-meeting-invitation.md) is a Commit Bird design. The [recorder](26-meeting-recorder.md) and [tools](27-recorder-tools.md) adapt the controls visible during that call. The inspection did not start or stop a recording, send a question, share a note or retain meeting content.

Windows development build from the local working tree on `b59ec43`. The final tested executable had SHA-256 `9741916974F299590D465F9892BDE25A1A877F2DED6B288DAFA84BFA4CA03F93`. This identifies a local build that includes pre-existing work in the checkout. No signed or published package was tested.

## Results

| Test | Passed | Coverage |
| --- | ---: | --- |
| [Recorder desktop](../../rust/e2e/hidden_desktop_meeting_recorder.py) | 41/41 | Synthetic calls, dismissal, setup, explicit start, live and saved reopening, typing while speech arrives, local search, translation, questions, slash actions, stop, stealth, failed edits and clipboard copies |
| [Detection](../../rust/e2e/hidden_desktop_detection.py) | 22/22 | Existing and new activity, preference changes, missing activity, session guards and setup |
| [Review](../../rust/e2e/hidden_desktop_review.py) and [private data](../../rust/e2e/hidden_desktop_projection.py) | 38/38 and 17/17 | Corrections, local notes, recovery, export and deletion |
| [Live transcript](../../rust/e2e/hidden_desktop_live.py), [listening](../../rust/e2e/hidden_desktop_listening.py) and [tray](../../rust/e2e/hidden_desktop_listener.py) | 27/27, 21/21 and 25/25 | Reading, pause, audio faults, tray and close |
| [Recap](../../rust/e2e/hidden_desktop_recap.py), [recovery](../../rust/e2e/hidden_desktop_recovery.py) and [answers](../../rust/e2e/hidden_desktop_answers.py) | 26/26, 50/50 and 27/27 | Saved output, ownership, retries and answer handling |
| Rust core and AI | 393 | History, filing, transcript integrity and existing suites |
| Rust desktop | 432 | Two additional tests are opt-in and remained ignored. They require a local account contract fixture and GitHub’s avatar service. |

The Windows suites ran during implementation with temporary profiles, synthetic audio, a private test clipboard and a local mock provider. The final recorder replay includes the failure path for a folder longer than 60 characters. A failed edit pauses capture immediately on Stop. Discard requires confirmation. The three focused recorder unit tests passed again after the final changes. Counts exclude repeated runs.

## Reproduction

Run from `rust` on Windows with the existing mock binary and locked Cargo dependencies.

```powershell
cargo build --locked -p commit-bird --bins
cargo test --locked -p commit-bird-core -p commit-bird-ai
cargo test --locked -p commit-bird --bin commit-bird
python e2e/hidden_desktop_meeting_recorder.py target/debug/commit-bird.exe target/debug/commit-bird-mock.exe
python e2e/hidden_desktop_detection.py target/debug/commit-bird.exe target/debug/commit-bird-mock.exe
```

## Outstanding release checks

- Run the [packaged Mac test](../../rust/e2e/macos_desktop.py) on a Mac. Its assertions now cover the invitation, saved window and stealth dismissal. Only Python syntax was checked on Windows.
- On both systems, use a disposable Google Meet with consent. Check foreground focus, workspace, microphone and system sound, headset changes, positioning at different display scales, and screen-share exclusion. Repeat in both themes.
- Confirm real transcription and translation quality using an approved provider and disposable speech. The mock checks behavior and request excerpts. It cannot assess translation quality.
