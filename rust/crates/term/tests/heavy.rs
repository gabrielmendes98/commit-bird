//! Programs that write a lot, and what that does to the app around them.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::TryRecvError;
use std::time::{Duration, Instant};

use common::{Open, Probe, alone, clean, installed, shell, wait};
use commit_bird_term::{Event, Key, Modifiers, SCROLLBACK};
use serde_json::json;

/// How late a thread wakes that sleeps 10 ms at a time, as the overlay and the audio do.
struct Ticker {
    stop: Arc<AtomicBool>,
    thread: std::thread::JoinHandle<Vec<Duration>>,
}

impl Ticker {
    fn start() -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let thread = std::thread::spawn(move || {
            let mut late = Vec::new();
            while !stopped.load(Ordering::Relaxed) {
                let before = Instant::now();
                std::thread::sleep(Duration::from_millis(10));
                late.push(before.elapsed().saturating_sub(Duration::from_millis(10)));
            }
            late.sort();
            late
        });
        Self { stop, thread }
    }

    /// The median, the 99th percentile, the worst, and how many there were.
    fn stop(self) -> (Duration, Duration, Duration, usize) {
        self.stop.store(true, Ordering::Relaxed);
        let late = self.thread.join().unwrap();
        (late[late.len() / 2], late[late.len() * 99 / 100], late[late.len() - 1], late.len())
    }
}

#[test]
fn two_hundred_thousand_lines() {
    let _alone = alone();
    for shell in installed() {
        let folder = tempfile::tempdir().unwrap();
        Probe::put(folder.path(), "flood", json!([{"flood": 200_000}, {"print": "\r\nflood done\r\n"}]));
        let open = Open::start(clean(&shell, folder.path()));
        open.ready(&shell, 41);
        while open.events.try_recv().is_ok() {}
        let begin = Instant::now();
        open.run(&shell, "flood");
        // A UI that draws at every event.
        let (mut events, mut slowest) = (0u32, Duration::ZERO);
        loop {
            match open.events.recv_timeout(common::PATIENCE).expect("events go on") {
                Event::Changed => events += 1,
                _ => continue,
            }
            let before = Instant::now();
            let snapshot = open.session.snapshot();
            slowest = slowest.max(before.elapsed());
            if snapshot.rows.iter().any(|r| r.text() == "flood done") {
                break;
            }
        }
        let took = begin.elapsed();
        let snapshot = open.session.snapshot();
        assert!(snapshot.scroll.history <= SCROLLBACK);
        // "At most 60 a second", with room for the first one.
        assert!(f64::from(events) <= took.as_secs_f64() * 61.0 + 2.0, "{events} events in {took:?}");
        // The numbers of the lines that are left, to see what the console dropped.
        open.session.select_all();
        let before = Instant::now();
        let text = open.session.selected_text().unwrap();
        println!("{}: {} bytes of selected text after {:?}", shell.id, text.len(), before.elapsed());
        let numbers: Vec<u32> =
            text.lines().filter_map(|l| l.strip_prefix("flood ")?.split(' ').next()?.parse().ok()).collect();
        assert!(numbers.is_sorted());
        let gaps = numbers.windows(2).filter(|w| w[1] != w[0] + 1).count();
        println!(
            "{}: 200,000 lines in {took:.1?}, {events} events, slowest snapshot {slowest:?}, {} lines kept from {:?}, {gaps} gaps",
            shell.id,
            numbers.len(),
            numbers.first(),
        );
        assert_eq!(numbers.last(), Some(&199_999), "{}", shell.id);
        // A resize with a full scrollback wraps all of it again.
        let before = Instant::now();
        open.session.resize(61, 24);
        open.see("the new size", |s| s.columns == 61);
        println!("{}: resize with {} lines of history after {:?}", shell.id, snapshot.scroll.history, before.elapsed());
        open.ready(&shell, 70);
    }
}

#[test]
fn a_session_closes_while_it_floods() {
    let _alone = alone();
    for shell in installed() {
        let folder = tempfile::tempdir().unwrap();
        Probe::put(folder.path(), "flood", json!([{"flood": 100_000_000}]));
        let flood = || {
            let open = Open::start(clean(&shell, folder.path()));
            open.ready(&shell, 41);
            open.run(&shell, "flood");
            open.see("the flood", |s| s.text().contains("flood 1"));
            open
        };
        // Ctrl+C gets through.
        let open = flood();
        let asked = Instant::now();
        open.session.key(Key::Char('c'), Modifiers::CTRL);
        open.ready(&shell, 70);
        let stopped = asked.elapsed();
        // And so does the end, without a call that waits.
        open.run(&shell, "flood");
        let begin = open.session.generation();
        wait("the second flood", || (open.session.generation() > begin + 50).then_some(()));
        let asked = Instant::now();
        open.session.kill();
        let returned = asked.elapsed();
        assert!(open.ended().1);
        let ended = asked.elapsed();
        println!("{}: Ctrl+C to the prompt {stopped:?}; kill returned after {returned:?}, ended after {ended:?}", shell.id);
        assert!(returned < Duration::from_millis(500) && ended < Duration::from_secs(5), "{}", shell.id);
        // Dropping it in the middle is as good.
        let Open { session, events } = flood();
        let asked = Instant::now();
        drop(session);
        assert!(asked.elapsed() < Duration::from_millis(500));
        wait("the threads to end", || {
            loop {
                match events.try_recv() {
                    Ok(_) => {}
                    Err(TryRecvError::Empty) => return None,
                    Err(TryRecvError::Disconnected) => return Some(()),
                }
            }
        });
    }
}

#[test]
fn two_floods_do_not_hold_the_app_up() {
    let _alone = alone();
    let Some(cmd) = shell("cmd") else { return };
    let folder = tempfile::tempdir().unwrap();
    Probe::put(folder.path(), "flood", json!([{"flood": 100_000_000}]));
    let idle = Ticker::start();
    std::thread::sleep(Duration::from_secs(4));
    let idle = idle.stop();
    let sessions: Vec<Open> = (0..2)
        .map(|_| {
            let open = Open::start(clean(&cmd, folder.path()));
            open.ready(&cmd, 41);
            open
        })
        .collect();
    for open in &sessions {
        open.run(&cmd, "flood");
    }
    for open in &sessions {
        open.see("the flood", |s| s.text().contains("flood 1"));
    }
    let busy = Ticker::start();
    // A UI that draws both at every change, for some seconds.
    let until = Instant::now() + Duration::from_secs(8);
    let (mut drawn, mut slowest, mut snapshots) = ([0u64; 2], Duration::ZERO, 0);
    while Instant::now() < until {
        for (open, drawn) in sessions.iter().zip(&mut drawn) {
            if open.session.generation() != *drawn {
                let before = Instant::now();
                *drawn = open.session.snapshot().generation;
                slowest = slowest.max(before.elapsed());
                snapshots += 1;
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let busy = busy.stop();
    println!("10 ms ticker late by (median, p99, worst, ticks): idle {idle:?}, two floods {busy:?}");
    println!("{snapshots} snapshots, slowest {slowest:?}");
    // The numbers above are the measurement. The limit only catches a real stall, because
    // other work may run on the PC.
    assert!(busy.1 < Duration::from_millis(50), "the 99th percentile is {:?}", busy.1);
    for open in &sessions {
        assert!(open.session.is_running());
    }
}
