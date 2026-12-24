//! `commit-bird-fake-room`: the stand-in for `commit-bird-room`, the program for voice rooms. It opens no
//! microphone, no speakers and no connection. The app starts it with almost no environment, so
//! everything is in files next to it:
//!
//! - `fake-room.json`, read when the app joins: `{"others": [{identity, name}], "end": "notAllowed"}`.
//!   With `end` it does not get in.
//! - `fake-room-steps.jsonl`, followed while the call runs. Each line that is appended happens: an
//!   event as the helper sends it (`{"is": "came", "who": {..}}`, also `ended`), a voice
//!   (`{"sound": "ben", "seconds": 2}`, only while the app wants sound), or `{"crash": true}`.
//! - `fake-room-log.jsonl`, written: `join` with what the token says (room, identity, name, seconds,
//!   rights) and whether a passphrase came, `command` for each command, and `sound` with whether
//!   the app got it. The token, the passphrase and the values of variables are never in it.
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use commit_bird_rooms::protocol::{read_command, write_event, write_sound};
use commit_bird_rooms::{Command, End, Event, Person, SOUND_RATE, Sound, wav};
use serde_json::{Value, json};

/// Sound comes in pieces this long, as from the helper.
const PIECE_MS: u64 = 100;
/// After a voice: long enough for the app to see that the sentence is over.
const QUIET_MS: u64 = 1_500;

fn beside(name: &str) -> PathBuf {
    std::env::current_exe().ok().and_then(|me| Some(me.parent()?.join(name))).unwrap_or_else(|| name.into())
}

fn log(line: Value) {
    if let Ok(mut out) = std::fs::OpenOptions::new().create(true).append(true).open(beside("fake-room-log.jsonl")) {
        let _ = out.write_all(format!("{line}\n").as_bytes());
    }
}

fn steps() -> Vec<String> {
    let text = std::fs::read_to_string(beside("fake-room-steps.jsonl")).unwrap_or_default();
    // A line without its end is still being written.
    text.split_inclusive('\n').filter(|line| line.ends_with('\n')).map(|line| line.trim().to_string()).collect()
}

/// What is inside a token. Nobody checks its signature here; the gate does that with a real server.
fn claims(token: &str) -> Value {
    token.split('.').nth(1).and_then(|part| URL_SAFE_NO_PAD.decode(part).ok()).and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or(Value::Null)
}

/// The exit code.
pub fn main_exit() -> i32 {
    let (send, commands) = channel();
    std::thread::spawn(move || {
        let mut stdin = std::io::stdin().lock();
        while let Ok(Some(command)) = read_command(&mut stdin) {
            if send.send(command).is_err() {
                return;
            }
        }
    });
    let mut out = std::io::stdout().lock();
    let Ok(Command::Join { address, token, passphrase }) = commands.recv() else { return 2 };
    let began = Instant::now();
    let claims = claims(&token);
    let of = |key: &str| claims[key].as_str().unwrap_or_default().to_string();
    let me = Person { identity: of("sub"), name: of("name") };
    let mut variables: Vec<String> = std::env::vars_os().map(|(name, _)| name.to_string_lossy().into_owned()).collect();
    variables.sort();
    let rights: Vec<&String> = claims["video"].as_object().into_iter().flatten().filter(|(_, v)| **v == Value::Bool(true)).map(|(k, _)| k).collect();
    log(json!({
        "event": "join", "pid": std::process::id(), "address": address, "room": claims["video"]["room"], "identity": me.identity, "name": me.name,
        "seconds": claims["exp"].as_u64().zip(claims["nbf"].as_u64()).map(|(end, start)| end - start), "rights": rights,
        "passphrase": passphrase.is_some(), "args": std::env::args().skip(1).collect::<Vec<_>>(), "variables": variables,
    }));
    let start: Value = std::fs::read_to_string(beside("fake-room.json")).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
    if let Ok(why) = serde_json::from_value::<End>(start["end"].clone()) {
        let _ = write_event(&mut out, &Event::Ended { why });
        return 0;
    }
    // What was written for an earlier call is not for this one.
    let mut done = steps().len();
    let others = serde_json::from_value(start["others"].clone()).unwrap_or_default();
    if write_event(&mut out, &Event::Joined { me, others, encrypted: passphrase.is_some() }).is_err() {
        return 1;
    }
    let mut hear = false;
    loop {
        match commands.recv_timeout(Duration::from_millis(20)) {
            Ok(Command::Leave) | Err(RecvTimeoutError::Disconnected) => {
                log(json!({ "event": "left" }));
                let _ = write_event(&mut out, &Event::Ended { why: End::Left });
                return 0;
            }
            Ok(command) => {
                if let Command::Hear { on } = command {
                    hear = on;
                }
                let text = if let Command::Say { text } = &command { Some(text) } else { None };
                log(json!({ "event": "command", "command": format!("{command:?}"), "text": text }));
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
        let all = steps();
        for line in all.iter().skip(done) {
            let step: Value = serde_json::from_str(line).unwrap_or_default();
            if step["crash"] == true {
                std::process::exit(101);
            }
            if let Some(who) = step["sound"].as_str() {
                log(json!({ "event": "sound", "who": who, "heard": hear }));
                if hear && speak(&mut out, who, step["seconds"].as_f64().unwrap_or(2.), began).is_err() {
                    return 1;
                }
            } else if let Ok(event) = serde_json::from_value::<Event>(step.clone()) {
                let last = matches!(event, Event::Ended { .. });
                if write_event(&mut out, &event).is_err() || last {
                    return 0;
                }
            } else if !line.is_empty() {
                log(json!({ "event": "unknown step", "line": line }));
            }
        }
        done = all.len().max(done);
    }
}

/// A voice and the quiet after it, at once: the app goes by the length of the sound.
fn speak(out: &mut impl std::io::Write, who: &str, seconds: f64, began: Instant) -> std::io::Result<()> {
    let mut samples = wav::voice(160., who.len() as u64, seconds, SOUND_RATE);
    samples.resize(samples.len() + (QUIET_MS * u64::from(SOUND_RATE) / 1000) as usize, 0);
    let start = began.elapsed().as_millis() as u64;
    for (n, piece) in samples.chunks((PIECE_MS * u64::from(SOUND_RATE) / 1000) as usize).enumerate() {
        write_sound(out, &Sound { identity: who.into(), at_ms: start + n as u64 * PIECE_MS, samples: piece.into() })?;
    }
    Ok(())
}
