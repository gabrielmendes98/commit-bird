//! What a person does at a prompt, with every shell of this PC.

mod common;

use std::time::{Duration, Instant};

use common::{Open, Probe, clean, installed, shell, wait};
use commit_bird_term::{CellPoint, Event, Exit, Key, Modifiers, Session, Size, Start, StartError};
use serde_json::json;

#[test]
fn a_shell_starts_in_its_folder_and_ends_with_its_code() {
    for shell in installed() {
        let folder = tempfile::tempdir().unwrap();
        // The folder of the session: blanks, signs of every shell and other scripts.
        let work = folder.path().join("it's a & 50% $HOME (1) ação 日本");
        std::fs::create_dir(&work).unwrap();
        let open = Open::start(clean(&shell, &work));
        open.ready(&shell, 41);
        assert!(open.session.is_running() && open.session.exit().is_none());
        // A file made by its relative name is in the folder: so the shell stands there.
        open.type_line(if shell.id == "git-bash" { "touch here.txt" } else { "echo x > here.txt" });
        wait("the file", || work.join("here.txt").is_file().then_some(()));
        open.type_line("exit 7");
        assert_eq!(open.ended(), (7, false), "{}", shell.id);
        assert_eq!(open.session.exit(), Some(Exit { code: 7, killed: false }));
        assert!(!open.session.is_running());
        // An ended session takes nothing and says so, and its last screen stays.
        assert!(!open.session.write(b"x") && !open.session.key(Key::Up, Modifiers::NONE) && !open.session.paste("x"));
        open.session.resize(50, 10);
        open.session.kill();
        assert!(open.session.snapshot().text().contains("42"));
        assert_eq!(open.session.exit(), Some(Exit { code: 7, killed: false }), "killed after its end");
    }
}

#[test]
fn text_of_the_world_comes_back_in_its_cells() {
    let folder = tempfile::tempdir().unwrap();
    let file = "ação ñ €\n日本語 | 한국 |\n👍 ok |\n";
    std::fs::write(folder.path().join("world.txt"), file).unwrap();
    for shell in installed() {
        let open = Open::start(clean(&shell, folder.path()));
        open.ready(&shell, 41);
        open.type_line(match shell.id {
            "cmd" => "type world.txt",
            "powershell" | "pwsh" => "Get-Content -Encoding UTF8 world.txt",
            _ => "cat world.txt",
        });
        open.see_row("ação ñ €");
        let snapshot = open.see_row("日本語 | 한국 |");
        let row = snapshot.rows.iter().find(|r| r.text().starts_with('日')).unwrap();
        let places: Vec<_> = row.runs.iter().map(|r| (r.column, r.columns, r.text.as_str())).collect();
        assert_eq!(
            places,
            [(0, 2, "日"), (2, 2, "本"), (4, 2, "語"), (6, 3, " | "), (9, 2, "한"), (11, 2, "국"), (13, 2, " |")],
            "{}",
            shell.id
        );
        // An emoji is there, but the console of Windows 10 may count its columns otherwise.
        let snapshot = open.see("the emoji line", |s| s.rows.iter().any(|r| r.text().trim_end().ends_with("ok |")));
        let row = snapshot.rows.iter().find(|r| r.text().ends_with("ok |")).unwrap();
        println!("{}: emoji line {:?}", shell.id, row.runs.iter().map(|r| (r.column, r.columns, r.text.as_str())).collect::<Vec<_>>());
    }
}

#[test]
fn ctrl_c_ends_the_program_and_not_the_shell() {
    for shell in installed() {
        let folder = tempfile::tempdir().unwrap();
        let open = Open::start(clean(&shell, folder.path()));
        open.ready(&shell, 41);
        let probe = Probe::put(folder.path(), "waiter", json!([{"print": "waiting\r\n"}, {"sleep": 600_000}]));
        open.run(&shell, "waiter");
        probe.started();
        open.see_row("waiting");
        let pressed = Instant::now();
        assert!(open.session.key(Key::Char('c'), Modifiers::CTRL));
        open.ready(&shell, 70);
        assert!(pressed.elapsed() < Duration::from_secs(20), "{}", shell.id);
        assert!(open.session.is_running());
    }
}

#[test]
fn the_shell_learns_every_size_also_while_output_runs() {
    for shell in installed() {
        let folder = tempfile::tempdir().unwrap();
        let mut start = clean(&shell, folder.path());
        start.size = Size { columns: 90, rows: 20 };
        let open = Open::start(start);
        open.ready(&shell, 41);
        // Lines without an end, and a window that is dragged over them.
        Probe::put(folder.path(), "flood", json!([{"flood": 20_000}, {"print": "flood done\r\n"}]));
        open.run(&shell, "flood");
        open.see("the flood", |s| s.text().contains("flood 1"));
        for step in 0..60u16 {
            open.session.resize(60 + step, 10 + step / 3);
            let snapshot = open.session.snapshot();
            assert!((10..30).contains(&snapshot.rows.len()) && (60..120).contains(&snapshot.columns));
            std::thread::sleep(Duration::from_millis(5));
        }
        open.session.resize(101, 33);
        open.see("the new size", |s| s.columns == 101 && s.rows.len() == 33);
        open.see("the end of the flood", |s| s.text().contains("flood done"));
        // The child can print its last line before the shell owns input again.
        // Require a fresh answer after the resize before asking for the size.
        open.ready(&shell, 73);
        open.type_line(match shell.id {
            "cmd" => "powershell -NoProfile -Command \"[Console]::WindowWidth*1000+[Console]::WindowHeight\"",
            "powershell" | "pwsh" => "[Console]::WindowWidth*1000+[Console]::WindowHeight",
            _ => "stty size",
        });
        open.see_row(if matches!(shell.id, "cmd" | "powershell" | "pwsh") { "101033" } else { "33 101" });
    }
}

#[test]
fn a_shell_that_ends_at_once_still_gives_its_last_words() {
    let Some(cmd) = shell("cmd") else { return };
    let folder = tempfile::tempdir().unwrap();
    let last = Probe::put(folder.path(), "last", json!([{"print": "the last words\r\n"}, {"exit": 3}]));
    for round in 0..10 {
        // The probe is the shell here: it writes one line and ends.
        let mut start = clean(&cmd, folder.path());
        start.shell.program = last.program.clone();
        let open = Open::start(start);
        assert_eq!(open.ended(), (3, false), "round {round}");
        assert_eq!(open.session.snapshot().rows[0].text(), "the last words", "round {round}");
        assert_eq!(open.events.try_iter().count(), 0, "nothing comes after the end");
    }
}

#[test]
fn what_cannot_start_says_why() {
    let Some(cmd) = shell("cmd") else { return };
    let folder = tempfile::tempdir().unwrap();
    let start = |change: &dyn Fn(&mut Start)| {
        let mut start = clean(&cmd, folder.path());
        change(&mut start);
        Session::start(start, |_| {}).map(drop)
    };
    assert_eq!(start(&|s| s.cwd = folder.path().join("missing")), Err(StartError::NoFolder));
    assert_eq!(start(&|s| s.shell.program = folder.path().join("missing.exe")), Err(StartError::NoShell));
    assert_eq!(start(&|s| s.shell.id = "other"), Err(StartError::NoShell));
    // A file that is no program: Windows says it, in one bounded sentence.
    let text = folder.path().join("text.exe");
    std::fs::write(&text, "no program").unwrap();
    let error = start(&|s| s.shell.program = text.clone()).unwrap_err();
    assert!(matches!(&error, StartError::System(reason) if !reason.is_empty() && reason.chars().count() <= 300), "{error}");
    let odd = [("", "x"), ("A=B", "x"), ("A", "x\0y")];
    for (name, value) in odd {
        assert!(start(&|s| s.env.push((name.into(), value.into()))).is_err(), "{name:?}");
    }
    assert_eq!(start(&|_| {}), Ok(()));
}

#[test]
fn the_events_are_few_and_the_last_change_is_told() {
    let Some(cmd) = shell("cmd") else { return };
    let folder = tempfile::tempdir().unwrap();
    let open = Open::start(clean(&cmd, folder.path()));
    open.ready(&cmd, 41);
    open.type_line("title a new title& echo titled");
    open.see_row("titled");
    let mut titles = Vec::new();
    wait("the title", || {
        titles.extend(open.events.try_iter().filter(|e| matches!(e, Event::Title(_))));
        titles.iter().any(|e| matches!(e, Event::Title(t) if t.contains("a new title"))).then_some(())
    });
    assert!(open.session.title().contains("a new title"));
    // Idle: nothing changes and nothing is told.
    let quiet = wait("a quiet moment", || {
        let generation = open.session.generation();
        std::thread::sleep(Duration::from_millis(300));
        (open.session.generation() == generation).then_some(generation)
    });
    while open.events.recv_timeout(Duration::from_millis(50)).is_ok() {}
    assert_eq!(open.session.snapshot().generation, quiet);
    assert_eq!(open.session.snapshot(), open.session.snapshot());
    // A selection is a change that is told as well.
    open.session.select_line(CellPoint::default());
    assert_eq!(open.events.recv_timeout(common::PATIENCE), Ok(Event::Changed));
    assert!(open.session.generation() > quiet);
}
