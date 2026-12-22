# Open work after the meetings merge

**Agent handoff · 2026-12-20 · branch `rust-app`, commit `ac03edb` · nothing is pushed**

This lists what the last agent could not finish, and why. The meetings plan (draft tickets, speaker names, agents in remote meetings, voice rooms) is built and merged into local `rust-app` with `6eef63c`.

Read this first, then the two plans it points to:

- [terminal-tabs-fix-plan.md](terminal-tabs-fix-plan.md): a bug with a known cause and a ready plan.
- [pair-programming-handoff.md](pair-programming-handoff.md): a finished feature on its own branch. Part of it is out of date, see task 3.

## Overview

| # | Task | Who | State |
|---|---|---|---|
| 1 | Terminal tabs move under a click | Agent | Cause proven, fix not built |
| 2 | Full check of the newest version | Agent | Not done |
| 3 | Merge pair programming (`cook/pair`) | Agent | Built, not merged |
| 4 | Loading files stops the window for about 50 ms | Agent | Measured, not solved |
| 5 | One start of the app failed | Agent | Cause not found |
| 6 | The third voice in a room arrives changed in some runs | Agent | Cause not found |
| 7 | Documents that are out of date | Agent | Not done |
| 8 | Five decisions | Person first | Open |
| 9 | Checks with real accounts and devices | Person only | Open |

Do 1, 2 and 3 in this order. Then one full check of the merged version covers all three.

## Tasks for an agent

### 1. Terminal tabs

A tab is as wide as its title, so a new title moves the tabs beside it. A click can miss the close button or close the wrong terminal. Until this is fixed, `hidden_desktop_code.py` fails now and then, which makes every full check unclear. Follow the plan. Its line numbers are still right at `ac03edb`.

### 2. Full check of the newest version

The last version checked completely is `d901894`: 926 unit tests and all scripts passed, except `hidden_desktop_code.py` because of task 1. Not checked by the last agent:

- `0d2c5f5`, the onboarding.
- `ac03edb`, audio checks and device recovery. It changes `platform/src/audio.rs`, `controller.rs` and the Meeting page, which rooms, agents and normal listening all use. Look at `_rooms`, `_agent`, `_home`, `_stage` and the base script first.

The chain is ready. In Git Bash, from the `rust-app` folder:

```bash
bash cook/final_tip.sh D:/meeting-copilot/.claude/worktrees/rust-app/cook/live/<new folder>
```

- It builds, runs the unit tests and the scripts in groups, then the four that measure time alone. At `d901894` it took about 30 minutes.
- **Add `audio` and `onboarding` to one of its groups first.** Both scripts are newer than the chain, so it leaves them out.
- The folder has to be new. The chain copies the scripts into it, so a merge by somebody else does not change a run.

### 3. Merge pair programming

The branch is `cook/pair`, `288f6be`, in the worktree `cook-meeting`. Its hand-off still holds for the rules, the missing test cases, the documents and the round with the real tools. These points have changed since it was written:

- The folder `rust-app` is on the branch `rust-app` now.
- The outdated expectations in its step 1 are already corrected on `rust-app`, in `_workbench` and `_people`.
- `rust-app` has gained rooms, agents, the overlay layouts, the onboarding and the audio checks.

The merge was tried in a throwaway copy at `ac03edb`. Use this option:

```bash
git merge --no-commit -Xignore-space-at-eol cook/pair
```

Without it, all of `settings.rs` conflicts, because the file has LF line endings on `rust-app` and CRLF on the branch. With it, three short conflicts are left. Keep both sides in each:

| File | What meets |
|---|---|
| `rust/README.md`, near line 42 | The section about voice rooms and the one about pair programming |
| `rust/README.md`, near line 199 | The table of test scripts. Keep the rows for agents and rooms, and take the new words for `_pulls` |
| `rust/crates/core/src/workbench/settings.rs`, near line 345 | Two new functions in the same place: `keep_live_layouts` and `pairs` |

Not tried: whether the result builds and passes. After the merge, check that saving a layout in the Meeting header does not switch pair programming off, because both write the same settings file.

### 4. Loading files stops the window

`hidden_desktop_home.py` allows 50 ms during "the window does not stop while files are read". On a calm PC:

| Version | Measured |
|---|---|
| Before the meetings merge | 56, 58, 47, 60 ms |
| After it | 38, 55, 57, 54 ms |

The merge did not cause it. Find what runs on the window's thread at that moment. Do not raise the limit only to make the check pass.

### 5. One start of the app failed

In one run of `hidden_desktop_agent.py`, the app did not come up right after the script had stopped it hard. After that, 76 repeats all started. A lock that the old process still held was the first idea. It was wrong: in 36 hard stops, the process was gone within 0.04 s.

Since `16476a6`, `hidden_app.py` says how the app ended when it does not start. If it happens again, begin with that line. There is nothing else to go on.

### 6. The third voice in a room

`rust/e2e/rooms_gate.py` compares what arrives with what was sent. In three of nine runs the third person was at 0.847, 0.864 and 0.897. The limit of 0.9 was chosen by the last agent and is not in the plan. What is known:

- The first second of somebody who just joined arrives about 26 dB quieter. This also happens in runs that pass, so it does not explain the misses.
- In the two runs looked at closely, every second after the first two was at 0.94 or more.

Results and setup are in `rust/docs/ROOMS.md`. The test server is in `cook/livekit`.

### 7. Documents that are out of date

- `rust/docs/WORKBENCH.md`, lines 123 and 166, say "Not checked against the real `gh` or GitHub". On 2026-12-19, publishing, moving, conflicts, pull requests, checks, reviews and pushing over https passed with a real login. Still true: no real invitation was ever sent. Line 123 also says that the stills S30 to S32 were not made. They exist.
- `docs/codex-cli-provider.md` and `docs/codex-terminal-parity.md` read like open plans. The work was merged with `eaad025`, but nobody ticked the boxes. Compare each box with the code before you tick it.
- `rust/docs/CODE_PANEL.md`, "Not tested", is still right: Codex installed by npm, and the real Codex in Command Prompt or Git Bash.

## 8. Decisions: ask the person before you start

| Question | Recommendation of the last agent | Where |
|---|---|---|
| Accept the newer links `teams.microsoft.com/meet/<id>` and `zoom.us/j/<id>`? The plan refuses them, but both exist today. | Yes. First look up whether Skribby and Vexa take them. | `MeetingLink` in `rust/crates/ai/src/meeting_agent.rs`, tests in `rust/crates/mock/tests/agent.rs` |
| A switch that turns echo cancellation off for people with headphones? It cuts into your own voice while others speak. | Yes, on by default. | `Echo` in `rust/room-helper/src/desk.rs` |
| Ignore the second click of a double click on a tab's close button? With equal tabs, it could close two terminals. | Try it after task 1, then decide. | See the tab plan |
| What to do about a real first name in the history? It is in a test from `c2ebd76` to `fc80898`, in `rust/crates/mock/tests/agent.rs`, and gone since `645a2ce`. The author line of these commits has the same name. | Leave the history as it is. Rewriting it breaks every other branch. | Has to be settled before any push |
| Update the website? "What goes where" says that the app talks only to the AI provider. That is no longer true. | Yes, before `rust-app` is pushed. | Branch `landing-page`, `site/src/lib/i18n.ts`, line 197 and after. The folder `D:\meeting-copilot` has uncommitted work that is not yours. |

The website needs to name these as well:

- GitHub, for the Board and pull requests.
- The bot service, which gets the sound of a meeting when an agent is sent.
- The team's own room server, which carries the voices of a room.
- The transcription provider of whoever takes the notes. It gets every voice in the room.

## 9. Only the person can do these

They need a real account, a second person or real devices. An agent must not do them or tick them off.

1. **A room on two PCs**, with headphones and with speakers. The real microphone and speakers were never used in a room.
2. **An agent in a real Google Meet and a real Teams meeting**, and Zoom once. With Skribby, see whether lines come while people speak. If its live connection is outside `skribby.io`, the app does not open it and says so in the log.
3. **What one hour costs**, at the bot service and for the notes of a room with four people.
4. **The sentence about consent**, read by somebody who does not know the feature.
5. **The audio check with real devices**, as in the last part of `docs/kite-audio.md`.
6. **Screen and keyboard**: checks 12 to 18 in `cook/LIVE-CHECKS.md`. Check 5 could not be provoked, and the person skipped check 9.
7. **Pair programming with the real tools** beyond the first approval question.

## Traps that cost time

- **Build folder.** Set `CARGO_TARGET_DIR=D:/meeting-copilot/.claude/worktrees/cook-rooms/rust/target`. Never build into `rust/target-fix`. The room helper needs a path of at most 68 characters.
- **`_home`, `_workbench`, `_stage` and `_speed` measure time.** Run each alone, without builds or other tests beside it.
- **Each script has a fixed shortcut.** The same script cannot run twice at once. `cook/run_script.py` waits for its turn.
- **The state file lists only places drawn in the last frame.** Change the size of the window to have everything drawn again.
- **`_home` listens to the sound of the PC for a few seconds** and sends it only to the local mock. Music that is playing can add a meeting and fail a check. It does not use the microphone.
- **Other agents merge into `rust-app` while you test.** Note the commit you built, and test from a copy of the scripts.

## Limits the person has set

- Only the plan limits of the Claude and Codex logins. No extra usage, no API key, no paid API.
- No push without being asked, and never a pull request. Nothing new on GitHub without asking. One `gh` login on this PC is a work account: never write with it, and never run `gh auth switch`.
- Never answer a trust or permission question of a CLI for the person.
- Tests use stand-ins and a hidden desktop. They never use the person's microphone, mouse, keyboard, clipboard or keys.
- Stop only programs you started. A running `meeting-copilot.exe` can belong to the person.
- The Electron app (`src/`, `native/`, `tests/`) stays as it is.
- Do not stash, commit or overwrite uncommitted work of others.
- Before any push: scan for keys, accounts and personal data. Do not delete worktrees or test data without a clear yes.

## Where the notes are

Only on this PC, not in git, in the `rust-app` folder: `cook/MEETINGS-REPORT.md` (result and known limits), `cook/ROUNDS.md` (log), `cook/LIVE-CHECKS.md`, and `cook/live` (logs of the test runs). The meetings plan is `D:\meeting-copilot\docs\meeting-rooms-and-agents.md`.
