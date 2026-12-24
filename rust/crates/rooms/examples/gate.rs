//! Gates 2 to 6 of `rust/docs/ROOMS.md`: real calls between copies of `commit-bird-room`, through a
//! LiveKit server that this program starts on this PC. The voices are made up and come from files.
//! No device, no account and no other computer is used.
//!
//! ```text
//! cargo run --release -p commit-bird-rooms --example gate -- <livekit-server.exe> <commit-bird-room.exe> <new folder> [address]
//! ```
//!
//! `address` is where the sound goes: one of this PC, but not 127.0.0.1, which the library skips.
//! The one of a virtual adapter (Hyper-V, WSL) is best, because no other computer can reach it.
use std::collections::HashMap;
use std::io::{Read as _, Write as _};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command as Program, ExitCode, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use commit_bird_rooms::token::{MEMBER_SECONDS, RoomKey, token};
use commit_bird_rooms::wav::{Wav, loudness, voice};
use commit_bird_rooms::{Command, End, Event, HelperRoom, Join, News, Room, SOUND_RATE};

type Tried<T> = Result<T, String>;

const VOICES: [(&str, f64, u64); 3] = [("ana", 110.0, 11), ("ben", 165.0, 22), ("caro", 220.0, 33)];
const SECONDS: f64 = 12.0;

/// A server of the project itself, only for this PC.
struct Server {
    program: PathBuf,
    log: PathBuf,
    at: Ipv4Addr,
    process: Child,
    port: u16,
}

impl Server {
    /// What the server says goes into `log`.
    fn start(program: &Path, log: &Path, at: Ipv4Addr) -> Tried<Self> {
        let free = || TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).and_then(|l| l.local_addr()).map(|a| a.port()).map_err(|e| e.to_string());
        let (port, sound, nobody) = (free()?, free()?, free()?);
        // Who wants to join comes to 127.0.0.1. Without a list of its own the server would send the
        // callers to public servers to learn their address, so it gets a port where nobody listens.
        let settings = format!(
            "port: {port}\nbind_addresses: [\"127.0.0.1\"]\nrtc:\n  tcp_port: 0\n  udp_port: {sound}\n  node_ip: {at}\n  use_external_ip: false\n  stun_servers: [\"127.0.0.1:{nobody}\"]\n  ips:\n    includes: [\"{at}/32\"]\n"
        );
        let process = Program::new(program)
            .args(["--dev", "--config-body", &settings])
            .stdout(Stdio::null())
            .stderr(std::fs::File::create(log).map_err(|e| e.to_string())?)
            .spawn()
            .map_err(|e| format!("The server could not be started: {e}"))?;
        let server = Self { program: program.into(), log: log.into(), at, process, port };
        let end = Instant::now() + Duration::from_secs(15);
        while TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_err() {
            if Instant::now() > end {
                return Err("The server does not answer.".into());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Ok(server)
    }

    fn again(&self) -> Tried<Self> {
        Self::start(&self.program, &self.log.with_extension("2.log"), self.at)
    }

    fn address(&self) -> String {
        format!("ws://127.0.0.1:{}", self.port)
    }

    /// Whether the server takes this token to join, without joining.
    fn takes(&self, token: &str) -> Tried<u16> {
        self.ask(&format!("GET /rtc/validate?access_token={token}&auto_subscribe=1&protocol=15&sdk=rust&version=0.14.0"), token, "")
    }

    fn ask(&self, request: &str, token: &str, body: &str) -> Tried<u16> {
        let mut to = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port)).map_err(|e| e.to_string())?;
        let _ = to.set_read_timeout(Some(Duration::from_secs(5)));
        let head = format!(
            "{request} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        to.write_all(head.as_bytes()).map_err(|e| e.to_string())?;
        let mut answer = String::new();
        let _ = to.read_to_string(&mut answer);
        answer.split(' ').nth(1).and_then(|s| s.parse().ok()).ok_or_else(|| "no answer".into())
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

/// What one person in a room saw and heard.
#[derive(Default)]
struct Seen {
    events: Vec<(Instant, Event)>,
    /// Of every person: when each sample was given to this program, as the moment of the first one.
    sounds: HashMap<String, (Instant, Vec<i16>)>,
}

struct Someone {
    room: HelperRoom,
    seen: Arc<Mutex<Seen>>,
}

impl Someone {
    fn wait<T>(&self, seconds: u64, what: &str, find: impl Fn(&Seen) -> Option<T>) -> Tried<T> {
        let end = Instant::now() + Duration::from_secs(seconds);
        loop {
            if let Some(found) = find(&self.seen.lock().unwrap()) {
                return Ok(found);
            }
            if Instant::now() > end {
                let events: Vec<_> = self.seen.lock().unwrap().events.iter().map(|(_, e)| format!("{e:?}")).collect();
                return Err(format!("not seen in {seconds} s: {what}. Events: {}", events.join(", ")));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn event(&self, seconds: u64, what: &str, is: impl Fn(&Event) -> bool) -> Tried<Instant> {
        self.wait(seconds, what, |seen| seen.events.iter().find(|(_, e)| is(e)).map(|(at, _)| *at))
    }

    fn joined(&self) -> Tried<Instant> {
        self.event(25, "joined", |e| matches!(e, Event::Joined { .. }))
    }

    fn ended(&self, seconds: u64) -> Tried<(Instant, End)> {
        self.wait(seconds, "ended", |seen| seen.events.iter().find_map(|(at, e)| if let Event::Ended { why } = e { Some((*at, *why)) } else { None }))
    }

    fn sound(&self, of: &str) -> Vec<i16> {
        self.seen.lock().unwrap().sounds.get(of).map(|(_, s)| s.clone()).unwrap_or_default()
    }

    fn said(&self, from: &str, text: &str) -> Tried<Instant> {
        self.event(10, &format!("{text:?} from {from}"), |e| matches!(e, Event::Said { from: f, text: t } if f == from && t == text))
    }
}

struct Gate {
    helper: PathBuf,
    folder: PathBuf,
    key: RoomKey,
    count: AtomicU32,
    report: Vec<(bool, String)>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Gate {
    fn token(&self, room: &str, who: &str) -> String {
        token(&self.key, room, who, who, now(), MEMBER_SECONDS)
    }

    fn join(&self, server: &Server, room: &str, who: &str, passphrase: Option<&str>) -> Tried<Someone> {
        self.join_with(server, self.token(room, who), who, passphrase)
    }

    fn join_with(&self, server: &Server, token: String, who: &str, passphrase: Option<&str>) -> Tried<Someone> {
        let number = self.count.fetch_add(1, Ordering::Relaxed);
        let own = self.folder.join(format!("{who}.wav"));
        let played = self.folder.join(format!("{number:02}-played-to-{who}.wav"));
        let arguments = ["--mic".into(), own.display().to_string(), "--speaker".into(), played.display().to_string()];
        let seen = Arc::new(Mutex::new(Seen::default()));
        let news = {
            let seen = seen.clone();
            move |news| {
                let mut seen = seen.lock().unwrap();
                match news {
                    News::Event(event) => seen.events.push((Instant::now(), event)),
                    News::Sound(sound) => {
                        let long = Duration::from_secs_f64(sound.samples.len() as f64 / f64::from(SOUND_RATE));
                        seen.sounds.entry(sound.identity).or_insert_with(|| (Instant::now() - long, vec![])).1.extend(sound.samples);
                    }
                }
            }
        };
        let join = Join { address: server.address(), token, passphrase: passphrase.map(str::to_string) };
        Ok(Someone { room: HelperRoom::join(&self.helper, &arguments, join, news)?, seen })
    }

    fn say(&mut self, good: bool, text: String) {
        println!("{} {text}", if good { "PASS" } else { "FAIL" });
        self.report.push((good, text));
    }

    fn part(&mut self, name: &str, result: Tried<()>) {
        if let Err(problem) = result {
            self.say(false, format!("{name}: {problem}"));
        }
    }
}

/// The loudness of every 20 ms.
fn shape(samples: &[i16]) -> Vec<f64> {
    samples.chunks_exact(SOUND_RATE as usize / 50).map(loudness).collect()
}

fn alike(a: &[f64], b: &[f64]) -> f64 {
    let n = a.len().min(b.len());
    let (a, b) = (&a[..n], &b[..n]);
    let mean = |x: &[f64]| x.iter().sum::<f64>() / n.max(1) as f64;
    let (ma, mb) = (mean(a), mean(b));
    let sum = |f: &dyn Fn(f64, f64) -> f64| a.iter().zip(b).map(|(x, y)| f(x - ma, y - mb)).sum::<f64>();
    sum(&|x, y| x * y) / (sum(&|x, _| x * x) * sum(&|_, y| y * y)).sqrt().max(1e-9)
}

/// So many values of `shape` are compared, 5 seconds. Always the same: a short piece fits anywhere.
const COMPARED: usize = 250;

/// How alike the loudness over time is, 1 for the same: the end of `part` at its best place in
/// `whole`. Less than 5 seconds of one of them is no comparison and counts as nothing alike.
fn similarity(part: &[i16], whole: &[i16]) -> f64 {
    let (part, whole) = (shape(part), shape(whole));
    if part.len() < COMPARED {
        return -1.0;
    }
    whole.windows(COMPARED).map(|whole| alike(&part[part.len() - COMPARED..], whole)).fold(-1.0, f64::max)
}

/// The same for the wave itself: the middle value of pieces of 40 ms, each where it fits best within
/// 3 ms. A codec keeps what is heard and not the wave, so this is lower.
fn same_wave(a: &[i16], b: &[i16], lag: usize) -> f64 {
    let real = |s: &[i16]| s.iter().map(|s| f64::from(*s)).collect::<Vec<_>>();
    const PIECE: usize = 640;
    let mut all: Vec<f64> = a
        .chunks_exact(PIECE)
        .enumerate()
        .filter(|(_, piece)| loudness(piece) > 300.0)
        .filter_map(|(i, piece)| {
            let piece = real(piece);
            let at = i * PIECE + lag;
            (at >= 48 && at + PIECE + 48 <= b.len()).then(|| (at - 48..=at + 48).map(|at| alike(&piece, &real(&b[at..at + PIECE]))).fold(-1.0, f64::max))
        })
        .collect();
    all.sort_by(f64::total_cmp);
    all.get(all.len() / 2).copied().unwrap_or(0.0)
}

/// How many samples later `b` has what `a` has, from the wave at steps of 1 ms, up to a second.
fn lag(a: &[i16], b: &[i16]) -> usize {
    const FINE: usize = SOUND_RATE as usize / 1000;
    let (a, b): (Vec<_>, Vec<_>) = (a.chunks_exact(FINE).map(loudness).collect(), b.chunks_exact(FINE).map(loudness).collect());
    let best = (0..1000).filter(|lag| b.len() > lag + 500).map(|lag| (lag, alike(&a[..a.len().min(b.len() - lag)], &b[lag..]))).max_by(|x, y| x.1.total_cmp(&y.1));
    best.map_or(0, |(lag, _)| lag * FINE)
}

impl Gate {
    /// Two in a room hear each other, each as a voice of their own, and a third makes a third.
    fn voices(&mut self, server: &Server) -> Tried<()> {
        let [ana, ben] = [self.join(server, "voices", "ana", None)?, self.join(server, "voices", "ben", None)?];
        [&ana, &ben].iter().for_each(|p| p.room.send(Command::Hear { on: true }));
        ana.joined()?;
        ben.joined()?;
        let caro = self.join(server, "voices", "caro", None)?;
        caro.room.send(Command::Hear { on: true });
        caro.joined()?;
        let came = |e: &Event| matches!(e, Event::Came { who } if who.identity == "caro");
        ben.event(10, "caro came", came)?;
        let wanted = (SECONDS * 0.6 * f64::from(SOUND_RATE)) as usize;
        for of in ["ana", "ben", "caro"] {
            let by = if of == "ben" { &ana } else { &ben };
            by.wait(30, &format!("7 seconds of {of}"), |seen| (seen.sounds.get(of)?.1.len() >= wanted).then_some(()))?;
        }
        // A late subscriber starts hearing the talker after the microphone has already
        // started. Own audio and remote audio also arrive in independent batches.
        // Keep the same received window, but collect enough reference audio to align
        // its last frames even when the sender's final batch is still in flight.
        let reference = wanted + SOUND_RATE as usize;
        for (who, of) in [(&ana, "ana"), (&ben, "ben"), (&caro, "caro")] {
            who.wait(30, &format!("reference audio from {of}"), |seen| (seen.sounds.get(of)?.1.len() >= reference).then_some(()))?;
        }
        ben.event(5, "who speaks", |e| matches!(e, Event::Speaking { identities } if identities.iter().any(|i| i == "ana")))?;

        // What left a helper and what came out of another one. Everybody talks at once here.
        let sent = [ana.sound("ana"), ben.sound("ben"), caro.sound("caro")];
        for (n, of) in ["ana", "ben", "caro"].into_iter().enumerate() {
            let got = if of == "ben" { ana.sound(of) } else { ben.sound(of) };
            for (what, samples) in [("heard-of", &got), ("sent-by", &sent[n])] {
                let _ = std::fs::write(self.folder.join(format!("{what}-{of}.wav")), Wav { rate: SOUND_RATE, samples: samples.clone() }.bytes());
            }
            let part = &got[..got.len().min(wanted)];
            let own = similarity(part, &sent[n]);
            let other = (0..3).filter(|o| *o != n).map(|o| similarity(part, &sent[o])).fold(-1.0, f64::max);
            self.say(own >= 0.9 && own - other >= 0.3, format!("2. The stream of {of} at another person: {own:.3} like what {of}'s helper sent, {other:.3} at most like another voice"));
        }
        // Both ends are measured in this program: the moment Ana's own sound came out of her helper,
        // and the moment the same sound came out of Ben's.
        let (from, to) = (ana.seen.lock().unwrap().sounds["ana"].clone(), ben.seen.lock().unwrap().sounds["ana"].clone());
        // Where Ben's begins in Ana's, if nothing took any time.
        let begins = (to.0.duration_since(from.0).as_secs_f64() * f64::from(SOUND_RATE)) as usize;
        if begins < from.1.len() {
            let part = &from.1[begins..];
            let late = lag(part, &to.1);
            let delay = late * 1000 / SOUND_RATE as usize;
            let wave = same_wave(part, &to.1, late);
            self.say(delay > 0 && delay <= 400, format!("2. From Ana's microphone to Ben's speakers: {delay} ms. The wave is {wave:.3} alike (after the codec)."));
        } else {
            self.say(false, "2. The delay could not be measured: Ben heard Ana later than she spoke.".into());
        }

        ana.room.send(Command::Say { text: "Olá Ben \u{1F44B} <b>\"1\"</b>".into() });
        ben.said("ana", "Olá Ben \u{1F44B} <b>\"1\"</b>")?;
        (0..50).for_each(|i| ben.room.send(Command::Say { text: format!("line {i}") }));
        ana.said("ben", "line 49")?;
        let order = ana.seen.lock().unwrap().events.iter().filter_map(|(_, e)| if let Event::Said { text, .. } = e { Some(text.clone()) } else { None }).collect::<Vec<_>>();
        self.say(order == (0..50).map(|i| format!("line {i}")).collect::<Vec<_>>(), "4. Data goes both ways, with the sender from the connection, 50 of 50 in order".into());

        ana.room.send(Command::Mute { on: true });
        ben.event(5, "ana is muted", |e| matches!(e, Event::Muted { identity, on: true } if identity == "ana"))?;
        std::thread::sleep(Duration::from_millis(600));
        let before = ana.sound("ana").len();
        std::thread::sleep(Duration::from_millis(500));
        self.say(ana.sound("ana").len() == before, "2. After Mute nothing of the own microphone goes to the notes, and the others see it".into());

        let same = self.join(server, "voices", "ben", None)?;
        same.joined()?;
        let (_, why) = ben.ended(10)?;
        self.say(why == End::JoinedElsewhere, format!("2. The same identity joins again: the first one ends with {why:?}"));

        caro.room.send(Command::Leave);
        let left = Instant::now();
        let (at, why) = caro.ended(5)?;
        ana.event(10, "caro went", |e| matches!(e, Event::Went { identity } if identity == "caro"))?;
        self.say(why == End::Left, format!("2. Leaving takes {} ms and the others see it", at.duration_since(left).as_millis()));
        Ok(())
    }

    /// One person speaks and the other one is quiet: what arrives is what was said.
    fn one_speaks(&mut self, server: &Server) -> Tried<()> {
        let [ana, quiet] = [self.join(server, "one speaks", "ana", None)?, self.join(server, "one speaks", "quiet", None)?];
        quiet.room.send(Command::Hear { on: true });
        ana.joined()?;
        quiet.joined()?;
        let wanted = (SECONDS * 0.6 * f64::from(SOUND_RATE)) as usize;
        quiet.wait(30, "7 seconds of ana", |seen| (seen.sounds.get("ana")?.1.len() >= wanted).then_some(()))?;
        let got = quiet.sound("ana");
        let spoken = [voice(VOICES[0].1, VOICES[0].2, SECONDS, SOUND_RATE), vec![0; got.len()]].concat();
        let own = similarity(&got, &spoken);
        self.say(own >= 0.9, format!("2. One person speaks: what arrives is {own:.3} like the recording in front of the microphone"));
        Ok(())
    }

    /// A token opens one room, for ten minutes, and nothing else.
    fn tokens(&mut self, server: &Server) -> Tried<()> {
        let good = self.token("one", "ana");
        let status = server.takes(&good)?;
        self.say(status == 200, format!("4. The server takes a token signed by the app: {status}"));
        let parts: Vec<_> = good.split('.').collect();
        let elsewhere = format!("{}.{}.{}", parts[0], self.token("two", "ana").split('.').nth(1).unwrap_or_default(), parts[2]);
        let old = token(&self.key, "one", "ana", "ana", now() - 2 * MEMBER_SECONDS, MEMBER_SECONDS);
        let key = RoomKey { id: self.key.id.clone(), secret: "another secret of nobody at all, long enough".into() };
        let forged = token(&key, "one", "ana", "ana", now(), MEMBER_SECONDS);
        for (what, token) in [("changed to another room", elsewhere), ("ten minutes after its end", old), ("signed with another secret", forged.clone())] {
            let status = server.takes(&token)?;
            self.say(status == 401, format!("4. A token {what}: {status}"));
        }
        for (what, call, body) in [
            ("list the rooms", "ListRooms", "{}"),
            ("make a room", "CreateRoom", r#"{"name":"mine"}"#),
            ("see who is in a room", "ListParticipants", r#"{"room":"one"}"#),
            ("put somebody out", "RemoveParticipant", r#"{"room":"one","identity":"ben"}"#),
            ("close a room", "DeleteRoom", r#"{"room":"one"}"#),
        ] {
            let status = server.ask(&format!("POST /twirp/livekit.RoomService/{call}"), &good, body)?;
            self.say(matches!(status, 401 | 403), format!("4. With that token one cannot {what}: {status}"));
        }
        // Two rooms at once: who has the token of one is in that one only.
        let [one, two] = [self.join(server, "one", "ana", None)?, self.join(server, "two", "ben", None)?];
        one.joined()?;
        two.joined()?;
        one.room.send(Command::Say { text: "only for one".into() });
        std::thread::sleep(Duration::from_secs(2));
        let alone = |p: &Someone| !p.seen.lock().unwrap().events.iter().any(|(_, e)| matches!(e, Event::Came { .. } | Event::Said { .. }) || matches!(e, Event::Joined { others, .. } if !others.is_empty()));
        self.say(alone(&one) && alone(&two), "4. Two people with tokens of two rooms never meet".into());
        let wrong = self.join_with(server, forged, "ana", None)?;
        let (_, why) = wrong.ended(25)?;
        self.say(why == End::NotAllowed, format!("4. The helper with a refused token ends with {why:?}"));
        Ok(())
    }

    /// With a passphrase only those who have it are heard and read.
    fn encryption(&mut self, server: &Server) -> Tried<()> {
        let pass = Some("correct horse battery staple");
        let [ana, ben] = [self.join(server, "secret", "ana", pass)?, self.join(server, "secret", "ben", pass)?];
        ana.joined()?;
        ben.joined()?;
        let none = self.join(server, "secret", "caro", None)?;
        let wrong = self.join(server, "secret", "dora", Some("another passphrase"))?;
        let all = [&ana, &ben, &none, &wrong];
        all.iter().for_each(|p| p.room.send(Command::Hear { on: true }));
        none.joined()?;
        wrong.joined()?;
        ben.wait(20, "5 seconds of ana", |seen| (seen.sounds.get("ana")?.1.len() >= 5 * SOUND_RATE as usize).then_some(()))?;
        ana.room.send(Command::Say { text: "between us".into() });
        ben.said("ana", "between us")?;
        none.room.send(Command::Say { text: "from outside".into() });
        wrong.room.send(Command::Say { text: "from outside".into() });
        std::thread::sleep(Duration::from_secs(3));

        let got = ben.sound("ana");
        let own = similarity(&got, &ana.sound("ana"));
        self.say(own >= 0.9, format!("5. With the same passphrase Ben hears Ana: {own:.3} like what her helper sent"));
        for (who, what) in [(&none, "without a passphrase"), (&wrong, "with another passphrase")] {
            let loud = ["ana", "ben"].map(|of| loudness(&who.sound(of)));
            let read = who.seen.lock().unwrap().events.iter().any(|(_, e)| matches!(e, Event::Said { .. }));
            let told = who.seen.lock().unwrap().events.iter().any(|(_, e)| matches!(e, Event::Unreadable { .. }));
            self.say(loud.iter().all(|l| *l < 1.0) && !read && told, format!("5. Somebody {what} hears {:.1} and {:.1} (loudness; Ben hears {:.0}), reads no message, and is told so", loud[0], loud[1], loudness(&got)));
        }
        for who in [&ana, &ben] {
            let outside = ["caro", "dora"].map(|of| loudness(&who.sound(of)));
            let read = who.seen.lock().unwrap().events.iter().any(|(_, e)| matches!(e, Event::Said { text, .. } if text == "from outside"));
            self.say(outside.iter().all(|l| *l < 1.0) && !read, format!("5. Those in the encrypted call hear {:.1} and {:.1} of the two outside and read nothing of them", outside[0], outside[1]));
        }
        Ok(())
    }

    /// Whatever dies, this program gets its last event and goes on.
    fn endings(&mut self, server: Server) -> Tried<()> {
        let [ana, ben] = [self.join(&server, "end", "ana", None)?, self.join(&server, "end", "ben", None)?];
        ana.joined()?;
        ben.joined()?;
        ana.event(10, "ben came", |e| matches!(e, Event::Came { .. }) || matches!(e, Event::Joined { others, .. } if !others.is_empty()))?;
        // The helper of one person is ended from outside.
        let at = Instant::now();
        system::end(ben.room.process_id())?;
        let (ended, why) = ben.ended(10)?;
        self.say(why == End::Lost, format!("6. A helper is killed: its app is told {why:?} after {} ms", ended.duration_since(at).as_millis()));
        let went = ana.event(60, "ben went", |e| matches!(e, Event::Went { .. }))?;
        self.say(true, format!("6. The other person sees them go after {:.1} s", went.duration_since(at).as_secs_f64()));

        // The network is gone, and the person leaves: the server does not answer any more, without an end.
        let quiet = self.join(&server, "end", "caro", None)?;
        quiet.joined()?;
        system::freeze(server.process.id())?;
        std::thread::sleep(Duration::from_millis(500));
        let at = Instant::now();
        quiet.room.send(Command::Leave);
        let (ended, why) = quiet.ended(10)?;
        self.say(why == End::Left, format!("6. Leaving when the network is gone takes {} ms", ended.duration_since(at).as_millis()));

        // The server ends during the call, and does not come back.
        let at = Instant::now();
        drop(server);
        let trying = ana.event(60, "reconnecting", |e| matches!(e, Event::Reconnecting { on: true }));
        let (ended, why) = ana.ended(120)?;
        let trying = trying.map_or("never".into(), |t| format!("after {:.1} s", t.duration_since(at).as_secs_f64()));
        self.say(matches!(why, End::Lost | End::Closed), format!("6. The server is killed: Ana's app sees reconnecting {trying}, and the end ({why:?}) after {:.1} s", ended.duration_since(at).as_secs_f64()));
        Ok(())
    }

    /// The same server starts again while the helper still tries.
    fn back(&mut self, server: Server) -> Tried<()> {
        let nobody = format!("ws://127.0.0.1:{}", server.port);
        let key = self.token("gone", "ana");
        drop(server);
        let at = Instant::now();
        let seen = Arc::new(Mutex::new(Seen::default()));
        let told = seen.clone();
        let arguments = ["--mic".into(), self.folder.join("ana.wav").display().to_string(), "--speaker".into(), self.folder.join("nobody.wav").display().to_string()];
        let room = HelperRoom::join(&self.helper, &arguments, Join { address: nobody, token: key, passphrase: None }, move |news| {
            if let News::Event(event) = news {
                told.lock().unwrap().events.push((Instant::now(), event));
            }
        })?;
        let (ended, why) = Someone { room, seen }.ended(30)?;
        self.say(why == End::Lost, format!("6. No server there: {why:?} after {:.1} s", ended.duration_since(at).as_secs_f64()));
        Ok(())
    }
}

/// What a test needs from Windows and no app does.
#[cfg(windows)]
mod system {
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_SUSPEND_RESUME, PROCESS_TERMINATE, TerminateProcess};

    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtSuspendProcess(process: HANDLE) -> i32;
    }

    pub fn end(id: u32) -> Result<(), String> {
        // SAFETY: the handle is only used here and closed once.
        unsafe {
            let process = OpenProcess(PROCESS_TERMINATE, false, id).map_err(|e| e.to_string())?;
            let done = TerminateProcess(process, 1).map_err(|e| e.to_string());
            let _ = CloseHandle(process);
            done
        }
    }

    pub fn freeze(id: u32) -> Result<(), String> {
        // SAFETY: as above; the process is one that this program started.
        unsafe {
            let process = OpenProcess(PROCESS_SUSPEND_RESUME, false, id).map_err(|e| e.to_string())?;
            let status = NtSuspendProcess(process);
            let _ = CloseHandle(process);
            if status == 0 { Ok(()) } else { Err(format!("the server could not be frozen: {status:x}")) }
        }
    }
}

#[cfg(not(windows))]
mod system {
    fn signal(name: &str, id: u32) -> Result<(), String> {
        let done = std::process::Command::new("kill").args([name, &id.to_string()]).status().map_err(|e| e.to_string())?;
        if done.success() { Ok(()) } else { Err("kill".into()) }
    }

    pub fn end(id: u32) -> Result<(), String> {
        signal("-KILL", id)
    }

    pub fn freeze(id: u32) -> Result<(), String> {
        signal("-STOP", id)
    }
}

/// The address that was asked for, or the one this PC uses in its network. Nothing is sent for it.
fn address(asked: Option<&String>) -> Option<Ipv4Addr> {
    if let Some(asked) = asked {
        return asked.parse().ok().filter(|at: &Ipv4Addr| !at.is_loopback());
    }
    let socket = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    match socket.local_addr().ok()?.ip() {
        std::net::IpAddr::V4(at) => Some(at),
        std::net::IpAddr::V6(_) => None,
    }
}

fn main() -> ExitCode {
    let arguments: Vec<_> = std::env::args().skip(1).collect();
    let (Some([server, helper, folder]), Some(at)) = (arguments.first_chunk::<3>(), address(arguments.get(3))) else {
        eprintln!("gate <livekit-server.exe> <commit-bird-room.exe> <new folder> [an address of this PC, not 127.0.0.1]");
        return ExitCode::from(2);
    };
    // The helpers run in a folder of their own.
    let folder = std::path::absolute(folder).unwrap_or_else(|_| PathBuf::from(folder));
    if let Err(problem) = std::fs::create_dir(&folder) {
        eprintln!("The folder must be a new one: {problem}");
        return ExitCode::from(2);
    }
    for (who, pitch, seed) in VOICES.into_iter().chain([("dora", 140.0, 44)]) {
        if std::fs::write(folder.join(format!("{who}.wav")), Wav { rate: 48_000, samples: voice(pitch, seed, SECONDS, 48_000) }.bytes()).is_err() {
            return ExitCode::from(2);
        }
    }
    if std::fs::write(folder.join("quiet.wav"), Wav { rate: 48_000, samples: vec![0; 48_000] }.bytes()).is_err() {
        return ExitCode::from(2);
    }
    // The key of `--dev`, the same everywhere and worth nothing.
    let key = RoomKey { id: "devkey".into(), secret: "secret".into() };
    let mut gate = Gate { helper: PathBuf::from(helper), folder, key, count: AtomicU32::new(0), report: vec![] };
    let run = |gate: &mut Gate| -> Tried<()> {
        let server = Server::start(Path::new(server), &gate.folder.join("server.log"), at)?;
        let result = gate.voices(&server);
        gate.part("2. Voices", result);
        let result = gate.one_speaks(&server);
        gate.part("2. One speaks", result);
        let result = gate.tokens(&server);
        gate.part("4. Tokens", result);
        let result = gate.encryption(&server);
        gate.part("5. Encryption", result);
        let other = server.again()?;
        let result = gate.endings(server);
        gate.part("6. Endings", result);
        let result = gate.back(other);
        gate.part("6. No server", result);
        Ok(())
    };
    if let Err(problem) = run(&mut gate) {
        eprintln!("Could not be run: {problem}");
        return ExitCode::from(2);
    }
    let failed = gate.report.iter().filter(|(good, _)| !good).count();
    println!("{} passed, {failed} failed", gate.report.len() - failed);
    if failed == 0 { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
