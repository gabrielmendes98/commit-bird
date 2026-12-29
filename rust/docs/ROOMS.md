# Voice rooms

Standard Windows and Mac packages exclude rooms. The optional build needs both the `voice-rooms`
feature on `commit-bird` and its matching helper. A leftover executable alone cannot enable rooms.
On Mac the packager sets the feature when called with `--with-rooms`. On Windows build the host
from `rust` with `cargo build --release -p commit-bird --features voice-rooms` for lab use.
See [WORK-09 evidence](../../docs/specs/desktop-evidence.md) before enabling a distribution.

Calls use the team’s [LiveKit](https://livekit.com) server. The desktop generates room tokens locally. If someone starts notes, that participant’s configured speech provider also receives the audio.

## How it is built

| Part | What it does |
| --- | --- |
| `rust/room-helper` → `commit-bird-room.exe` | The call: microphone, speakers, echo cancellation, encryption, the LiveKit library. A cargo workspace of its own. |
| `rust/crates/rooms` | What the app and the helper share: the messages on the helper's stdin and stdout, the tokens, guest passes, and the client that starts the helper. No WebRTC in it. |

The calls are in a program of their own for three reasons. The library is large (its prebuilt WebRTC is
a download of 114 MB). It links the C runtime in, which the app does not. And it can end its process on
some network errors ([rust-sdks#1309](https://github.com/livekit/rust-sdks/issues/1309)): then the room
is gone and the app goes on.

The helper gets the address, the token for one room and the passphrase as the first message on its
stdin. They are in no argument, no environment variable and no file. It never gets the key of the room
server. It is ended by Windows when the app ends, also when the app crashes. When Windows cannot promise
that, the helper is not started, and the app says so.

## In the app

**Which room.** Every project has one, in the sidebar. Its name on the server is made from the login of the
workspace and the board repository of the project, so it is the same on every PC of the team. The name says
nothing about either of them.

- A project **without a board repository** has a room that only this PC knows. Colleagues with the same
  project do not meet there; a guest with a pass does. Set the board repository in Projects first.
- Two projects of a workspace with the **same board repository** have the same room.

**Who you are.** In a workspace of GitHub, the login of its account. In Personal, the name from Settings →
Rooms. One identity can be in a room once: joining on another PC ends the call on the first, and it says so.
The others see the identity, never another name that somebody claims. A guest is always shown as "Guest · name".

**The key.** LiveKit advises to keep the secret on a server. Here every member has it, in the Windows
Credential Manager: whoever has it can open every room of that LiveKit project under any name. Use a project
that is only for this team, and replace the key when somebody leaves. The app makes the tokens itself: one
room, ten minutes to join, the microphone and data, and no right to manage anything.

**The passphrase** is optional. With it the calls are encrypted between the PCs, and everybody needs the same
one. Who has another one or none is not heard, and the sidebar says so.

**Notes.** One person takes them for everybody, through their configured transcription provider. The others see "Notes are
on · by …" the whole time, read the lines as they come, and cannot start a second set. Only the PC of the
one who takes them saves the meeting, with the logins as speakers. They end when that person stops them or
leaves.

The live lines that the others read are those of the person who takes the notes, and only as trustworthy as
that person: their app says who said what. The other apps keep to this:

- Lines come only from that person's connection. They are text and start nothing.
- A line has a name only when this PC saw that person in the call. Otherwise it stands there without one.
- At most 50 lines in 5 seconds are taken. What is more is left out on this PC, not in the saved meeting.
- A guest never takes the notes. Their app does not offer it, and every app ignores what a guest's
  connection says about notes. The server vouches for that identity, so a guest cannot choose another one.

**Guests.** "Copy a guest pass" puts a pass for one person on the clipboard. It opens that one room for one
hour and has the passphrase in it, so it is a secret. Every pass begins with `commit-bird-pass-`.

A pass can lead to any server, and whoever made it chose the title of the room. So "Join with a pass" shows
the server first. Nothing is connected before **Join** is pressed, and Enter in the field does not press it.
During the call the server stands in the panel.

**Headphones.** The app asks for them, because an echo is not always taken away (criterion 3 below).

**When the helper ends by itself**, the app says "The room connection ended." and offers to join again. The
lines heard so far stay, and running notes are saved as a meeting.

While this PC is in a room it does not listen to its own sound, and while it listens it joins no room.

## Building the helper

```powershell
Set-Location rust
cargo build --locked --release -p commit-bird --features voice-rooms
Set-Location room-helper
cargo build --locked --release
Copy-Item target\release\commit-bird-room.exe ..\target\release\
```

Cargo reads `.cargo\config.toml` from the folder it runs in, and
this one links the C runtime in, as the library wants it.

The headers of the library have long paths, and Windows takes 260 characters. The build folder can have
at most 68 (`D:\code\commit-bird\rust\room-helper\target` is fine). With a longer one the build stops
with `cannot open include file`. Then set a shorter folder first: `$env:CARGO_TARGET_DIR = "C:\room"`.

## The gate

Before anything was built on them, the calls had to pass six criteria. `python e2e/rooms_gate.py` runs
them again. Microphones and speakers are WAV files with made-up voices, the server is
`livekit-server 1.14.1 --dev` on the same PC. Results of 2026-12-19, Windows 10, MSVC:

| | Criterion | Result |
| --- | --- | --- |
| 1 | The helper builds and leaves the app alone | **Met.** Clean build 290 s with the download, 29.4 MB, build folder 2.0 GB. It imports 17 libraries of Windows and none of the C runtime (the same check finds 10 in the app). `cargo tree -p commit-bird`: 4,320 lines, none with WebRTC or LiveKit. All unit tests of the app's workspace pass. |
| 2 | Two hear each other, every person is a stream of their own | **Met, with a soft start.** Three people talk at once. Over nine runs a stream is 0.85 to 1.00 like what that person's helper sent, and at most 0.46 like another one (1 is the same; loudness over 5 s). The plan names no number; the limit of 0.9 in the script is our own, and the third person missed it in three of the nine runs (0.847, 0.864 and 0.897). With one speaker it is 0.98 to 1.00 like the recording. Microphone to speakers: 43 to 53 ms, without a network between them. |
| 3 | Echo at least 15 dB lower | **Not always met, so rooms ask for headphones.** While only the others speak: 37 to 52 dB lower. While both speak, for five pairs of voices: 36, 28, 22, 15 and 9 dB. The pair with nearly the same pitch misses it. |
| 4 | Data both ways, tokens that open one room | **Met.** 50 of 50 messages in order. A token that was changed, is too old or is signed with another secret is refused (401). With a good one nobody can list, make or close rooms, or put somebody out (401). Tokens of two rooms never meet. |
| 5 | End-to-end encryption | **Met.** With the same passphrase two people hear each other. Without it, or with another one, somebody hears and reads nothing, is not heard, and everybody is told. |
| 6 | Hard endings | **Met.** The helper is killed: the app is told after 2 ms, the others see it after 21 s. The server is killed: "reconnecting" at once, the end after 60 s. No server: the end after 18 s. Leaving without a network: 13 to 16 ms. The same in every run. |

What the numbers do not say:

- A follow-up found that the sender and receiver deliver batches independently. In a recorded 0.864 run, four one-second windows aligned at about 2.32 s, but the full reference ended 20 ms too soon to try that alignment. The gate now collects another second of sender audio while comparing the original five seconds of received audio. The 0.90 threshold and 0.30 separation requirement are unchanged. Three local reruns passed 30 checks each, with third-speaker scores of 0.999, 0.983 and 0.992. This corrects the measurement. It does not change audio processing in the helper.
- A stream begins softly, also in the good run: the first second of the third person arrives 26 dB quieter
  than it was sent. The first word of somebody who just came can be lost.
- Nothing here used a real microphone, real speakers or a network between two PCs. That is for a person.
- The voices are made-up syllables. Echo cancellation was made for speech.
- While others speak, the echo cancellation also cuts into the own voice, with headphones too: 2 to 13 of
  100 loud moments were more than 20 dB quieter, and up to 26 in the first seconds. Without echo
  cancellation it was none. A switch that turns it off for people with headphones would help.
- LiveKit takes the room from the token. "Refused by another room" is therefore proven as: a token whose
  room was changed is refused, and tokens of two rooms never meet.

Two things of the library are handled in the helper, because it does not do so itself. It would play
somebody who is not encrypted in an encrypted call, and the noise of somebody who is in a call without a
passphrase. The helper hears neither and says so.
