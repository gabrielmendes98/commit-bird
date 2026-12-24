# Rust app readiness

## What changed

- Terminal titles can change without moving adjacent tabs, their close buttons or the add button. Other tabs keep their natural widths.
- Use **Projects → Open in Code** or the same action on an empty project board. Start Codex, Claude Code or a shell in a local folder without a ticket. This works for ordinary folders and Git checkouts. A GitHub URL needs a local working folder before Code can start there.
- Enable **Settings → Code and reviews → Pair programming** for ticket sessions. The other CLI reviews committed changes. Every send, retry and continuation after three rounds is explicit. An open author terminal requires a choice before it can be closed. The app never types into an approval prompt.
- Context imports check duplicates, parse, serialize and flush a temporary snapshot on a worker. The window checks that the request is still current before publishing it. Cancelling a file discards its pending write. A removal or a notes change invalidates an older snapshot.
- Closing an idle app exits it. During capture, the close dialog offers the tray or an explicit end and quit. The floating overlay can be dismissed independently. Unattended agents remain unavailable in standard builds.

## Reproducing the checks

See [TESTING.md](../rust/TESTING.md) for the Windows suite. Run the [LiveKit gate](../rust/docs/ROOMS.md) separately on a local test server. All terminal interactions in the automated runs use stand-ins or disposable shells. The GitHub write tests use the fake service.

### Windows results on 2026-12-21

| Scope | Result |
| --- | --- |
| Rust workspace | 965 passed, 0 failed. The separately enabled public GitHub user and organization avatar check also passed. |
| Desktop regression | 1,783 checks passed across 23 scripts, including 212 Workbench, 48 Stage, 71 Home and 32 Speed checks. |
| Context imports | Two isolated Home runs passed all 71 checks each. The longest observed pauses during import were 18 and 22 ms against the unchanged 50 ms limit. The desktop total counts Home once. |
| Terminal load | With two terminals printing during a meeting, the synthetic transcript segment measured 8.0 ms with and without load. The local mock measures app responsiveness, not cloud response times. |
| Room helper | 30 of 30 checks passed on each of three runs against a local LiveKit server using generated audio. |

### Focused results

- Two complete Code runs passed 189 checks each. The title test changes the second terminal from a one-character title to an overflowing one and compares both tabs, their close buttons and Add.
- The direct project tests passed 30 checks. Pull requests passed 196, including both reviewer directions, cancellation, malformed output, missing authors, stale findings, the three-round pause and local commits newer than the open pull request.
- All 80 starts with a fresh process and repeated hard stops of the same disposable profile succeeded. The slowest took 1.98 seconds. No cause was established for the earlier isolated startup failure. Repeat with `python e2e/hidden_desktop_restart.py target/debug/commit-bird.exe target/debug/commit-bird-mock.exe target/new-restart 80`.
- Each of three local room runs passed all 30 checks. The third speaker scored 0.999, 0.983 and 0.992. The test now collects enough reference audio for the original five-second comparison. This change concerns the test's recording window.

## Before release

- Build the release on Windows and macOS. Follow the [Windows signing and clean installation checks](windows-release.md). Sign the macOS bundle with Developer ID, notarize it and verify Keychain and login items in a disposable account.
- Run the [receiver checks](stealth-compatibility.md) for each sharing app and target. With consent, check microphone and system audio separately and together, including permission denial, recovery and local transcription on macOS 26+.
- Verify authenticated calls for each supported provider. If distributing a build with unattended agents enabled, run the [meeting integration checks](../rust/docs/MEETINGS.md) with consent and include that service in the data-flow review.
- Test overlapping voices on two physical computers with headphones and speakers. Synthetic audio does not establish microphone quality, and the first second of a newly joined participant can still sound quiet. Check device changes and voice levels in the meeting and overlay on the target hardware.
- Run an authenticated Codex and Claude Code pair review in a disposable repository with a person present for any tool approvals. No authenticated review, GitHub invitation, push or live meeting was part of this run.
- Keep the landing page at the static review stage. Before publishing, review the data-flow description for GitHub, the team room server and the transcription provider. Keep the description aligned with the features actually enabled in the distributed build.
