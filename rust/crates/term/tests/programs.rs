//! Full-screen programs, keys, paste and selection, through the real console.

mod common;

use common::{Open, Probe, clean, shell};
use commit_bird_term::{CellPoint, Colour, Event, Key, Modifiers, Rgb, Shell, Size, Snapshot};
use serde_json::json;

/// The probe as the program of the session, reading keys.
fn keys(columns: u16, before: &str) -> Option<(Open, tempfile::TempDir)> {
    let cmd = shell("cmd")?;
    let folder = tempfile::tempdir().unwrap();
    let probe = Probe::put(folder.path(), "keys", json!([{"keys": before}]));
    let mut start = clean(&cmd, folder.path());
    start.size = Size { columns, rows: 30 };
    start.shell.program = probe.program;
    let open = Open::start(start);
    open.see_row("ready");
    Some((open, folder))
}

#[test]
fn keys_arrive_as_a_full_screen_program_expects_them() {
    let Some((open, _folder)) = keys(100, "") else { return };
    let none = Modifiers::NONE;
    let keys = [
        (Key::Up, none, "1b 5b 41"),
        (Key::Down, none, "1b 5b 42"),
        (Key::Right, Modifiers::CTRL, "1b 5b 31 3b 35 43"),
        (Key::Home, none, "1b 5b 48"),
        (Key::End, none, "1b 5b 46"),
        (Key::PageUp, none, "1b 5b 35 7e"),
        (Key::Delete, none, "1b 5b 33 7e"),
        (Key::F(5), none, "1b 5b 31 35 7e"),
        (Key::Enter, none, "0d"),
        (Key::Tab, none, "09"),
        (Key::Tab, Modifiers::SHIFT, "1b 5b 5a"),
        (Key::Backspace, none, "7f"),
        (Key::Escape, none, "1b"),
        (Key::Char('c'), Modifiers::CTRL, "03"),
        (Key::Char('r'), Modifiers::CTRL, "12"),
        (Key::Char('b'), Modifiers::ALT, "1b 62"),
    ];
    for (key, modifiers, bytes) in keys {
        assert!(open.session.key(key, modifiers));
        open.see(&format!("{key:?} {modifiers:?} as {bytes}"), |s| {
            s.rows.iter().rev().find(|r| !r.runs.is_empty()).is_some_and(|r| r.text() == format!("<{bytes}>"))
        });
    }
    // Typed text is UTF-8.
    assert!(!open.session.key(Key::Char('é'), none));
    assert!(open.session.write("é".as_bytes()));
    open.see_row("<c3 a9>");
    assert!(open.session.write(b"q"));
    assert_eq!(open.ended(), (0, false));
}

#[test]
fn a_pager_is_driven_with_keys_and_the_wheel() {
    let Some(bash) = shell("git-bash") else { return };
    pager(&bash, "less long.txt");
    // As `git log` starts it in another shell.
    let Some(cmd) = shell("cmd") else { return };
    pager(&cmd, &less_of(&bash));
}

/// The `less` of Git can hang when `cmd` or PowerShell started it, the size changed, and `q` is
/// the next key: it leaves its screen and never ends, so the shell has no prompt to show. The
/// console of Windows does this without this crate too, and an arrow key before `q` prevents it
/// (see CODE_PANEL.md). Whether it happens is printed. What has to hold either way: `q` arrives
/// (the pager leaves its screen), a `less` that ends gives the prompt back, and a terminal with
/// one that hangs can still be closed, with nothing left running.
#[cfg(windows)]
#[test]
fn a_pager_that_hangs_after_a_resize_is_not_the_terminal() {
    let Some(bash) = shell("git-bash") else { return };
    let Some(cmd) = shell("cmd") else { return };
    let (open, _folder, less) = open_pager(&cmd, &less_of(&bash));
    taller(&open);
    open.session.write(b"q");
    open.see("the pager leaves its screen", screen_is_back);
    let patience = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while runs(&open, &less) && std::time::Instant::now() < patience {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    if !runs(&open, &less) {
        println!("less ended after the resize");
        open.ready(&cmd, 70);
        return;
    }
    println!("less hangs after the resize: it left its screen and still runs");
    let all = open.session.processes();
    open.session.kill();
    assert!(open.ended().1);
    common::wait("the end of everything", || (!all.iter().any(|id| common::alive(*id))).then_some(()));
}

/// The line that starts the `less` of Git in `cmd`.
fn less_of(bash: &Shell) -> String {
    let less = bash.program.ancestors().nth(2).unwrap().join("usr").join("bin").join("less.exe");
    format!("\"{}\" long.txt", less.display())
}

fn first(text: &'static str) -> impl Fn(&Snapshot) -> bool {
    move |s| s.rows[0].text() == text
}

/// A shell with `less` open on a file of 200 rows, and the processes of `less`.
fn open_pager(shell: &Shell, line: &str) -> (Open, tempfile::TempDir, Vec<u32>) {
    let folder = tempfile::tempdir().unwrap();
    let lines: String = (1..=200).map(|n| format!("row {n}\n")).collect();
    std::fs::write(folder.path().join("long.txt"), lines).unwrap();
    let mut start = clean(shell, folder.path());
    // The UI gives the real size a moment after the start. When the console got it too early,
    // `less` drew for the old height and dropped the first keys in four of ten terminals.
    start.size = Size { columns: 70, rows: 10 };
    let open = Open::start(start);
    open.session.resize(60, 12);
    open.ready(shell, 41);
    let before = open.session.processes();
    open.type_line(line);
    open.see("less", first("row 1"));
    let less: Vec<u32> = open.session.processes().into_iter().filter(|id| !before.contains(id)).collect();
    assert!(!less.is_empty());
    (open, folder, less)
}

fn taller(open: &Open) {
    open.session.resize(60, 20);
    open.see("a taller pager", |s| s.rows.len() == 20 && s.rows[18].text().starts_with("row "));
}

/// A size that comes before the first text waits for it, but not for ever.
#[test]
fn a_shell_that_says_nothing_gets_its_size() {
    let Some(mut shell) = shells_here() else { return };
    let folder = tempfile::tempdir().unwrap();
    shell.program = Probe::put(folder.path(), "silent", json!([{"sleep": 60_000}])).program;
    let mut start = clean(&shell, folder.path());
    start.size = Size { columns: 70, rows: 10 };
    let open = Open::start(start);
    open.session.resize(60, 12);
    let snapshot = open.see("the size", |s| (s.columns, s.rows.len()) == (60, 12));
    assert_eq!(snapshot.text().trim(), "");
}

/// Any shell, as the frame for a program that takes its place.
fn shells_here() -> Option<Shell> {
    common::installed().into_iter().next()
}

fn runs(open: &Open, program: &[u32]) -> bool {
    open.session.processes().iter().any(|id| program.contains(id))
}

/// The screen from before the pager: the line that started it, and none of its rows.
fn screen_is_back(s: &Snapshot) -> bool {
    let text = s.text();
    text.contains("long.txt") && !text.contains("row ")
}

fn pager(shell: &Shell, line: &str) {
    let (open, _folder, less) = open_pager(shell, line);
    let snapshot = open.session.snapshot();
    println!("modes in less: {:?}", snapshot.modes);
    let history = snapshot.scroll.history;
    open.session.key(Key::Down, Modifiers::NONE);
    open.session.key(Key::Down, Modifiers::NONE);
    open.see("two rows down", first("row 3"));
    open.session.key(Key::Up, Modifiers::NONE);
    open.see("one row up", first("row 2"));
    open.session.key(Key::PageDown, Modifiers::NONE);
    let paged = open.see("a page down", first("row 13")).scroll.history;
    println!("{}: lines a pager leaves in the scrollback: {}", shell.id, paged - history);
    open.session.write(b"G");
    open.see("the end", |s| s.text().contains("row 200"));
    open.session.write(b"g");
    open.see("the start", first("row 1"));
    if open.session.snapshot().modes.alternate_screen {
        open.session.wheel(-3, CellPoint::default());
        open.see("the wheel", first("row 4"));
        open.session.write(b"g");
        open.see("the start", first("row 1"));
    }
    taller(&open);
    if shell.id == "cmd" {
        // See the next test.
        open.session.key(Key::Down, Modifiers::NONE);
        open.see("a row down after the resize", first("row 2"));
    }
    open.session.write(b"q");
    open.see("the end of less", |_| !runs(&open, &less));
    open.ready(shell, 70);
    // Back at the prompt, with what was there before.
    let after = open.session.snapshot();
    assert!(!after.modes.alternate_screen);
    assert!(after.text().contains("long.txt"), "{}", after.text());
}

#[test]
fn an_editor_writes_what_was_typed_and_pasted() {
    let Some(bash) = shell("git-bash") else { return };
    let folder = tempfile::tempdir().unwrap();
    let open = Open::start(clean(&bash, folder.path()));
    open.ready(&bash, 41);
    open.type_line("vim -u NONE -N text.txt");
    open.see("the editor", |s| s.rows[1].text() == "~");
    println!("modes in vim: {:?}", open.session.snapshot().modes);
    open.session.write(b"i");
    open.session.write("typed ação".as_bytes());
    open.session.key(Key::Enter, Modifiers::NONE);
    // An escape in the clipboard would leave the insert mode and run the rest as commands.
    open.session.paste("pasted 日本\nsecond\x1b:q!\n");
    open.see("the paste", |s| s.rows[2].text() == "second:q!");
    open.session.key(Key::Escape, Modifiers::NONE);
    open.type_line(":wq");
    open.ready(&bash, 70);
    let text = std::fs::read_to_string(folder.path().join("text.txt")).unwrap();
    assert_eq!(text, "typed ação\npasted 日本\nsecond:q!\n\n");
}

#[test]
fn a_paste_is_marked_when_the_program_asked() {
    let Some((open, _folder)) = keys(120, "\u{1b}[?2004h") else { return };
    let modes = open.session.snapshot().modes;
    println!("bracketed paste reaches the terminal: {}", modes.bracketed_paste);
    open.session.paste("a\nb");
    // It may arrive in several pieces.
    let arrived = |s: &Snapshot| s.rows[1..].iter().map(|r| r.text()).collect::<String>().replace("><", " ");
    let text = arrived(&open.see("the paste", |s| arrived(s).contains("61 0d 62")));
    assert!(open.session.write(b"z"));
    let text = if text == "<61 0d 62>" { arrived(&open.see("the end", |s| arrived(s).ends_with("7a>"))) } else { text };
    // Windows 10 takes the marks out. Never may a part of one arrive as text.
    let marked = text.contains("1b 5b 32 30 30 7e 61 0d 62 1b 5b 32 30 31 7e");
    println!("the marks of a paste reach the program: {marked}");
    assert!(marked || text == "<61 0d 62 7a>", "{text}");
}

/// The local grid changes size before ConPTY receives the resize. The probe can
/// finish writing its reference file before the reader consumes ConPTY's repaint.
/// Wait for all rows at the requested dimensions to agree before resizing again.
#[cfg(windows)]
fn verify_resize(open: &Open, file: &std::path::Path, columns: u16, rows: u16, what: &str) {
    let sized = |s: &Snapshot| s.columns == columns && s.rows.len() == usize::from(rows);
    open.session.resize(columns, rows);
    open.see("the size", sized);
    if file.exists() {
        std::fs::remove_file(file).expect("remove the previous console snapshot");
    }
    assert!(open.session.write(b"s"));
    let reference = common::wait("the screen of the console", || std::fs::read_to_string(file).ok());
    let expected = reference.trim_end();
    assert!(!expected.is_empty(), "the console probe returned a blank screen");
    open.see(&format!("{what}, {columns} by {rows}, expected:\n{expected}"), |s| {
        sized(s) && s.text().trim_end() == expected
    });
}

/// The console keeps a screen of its own and sends only what changes there. So the two
/// have to agree after every resize, or the next text lands in the wrong row.
#[cfg(windows)]
#[test]
fn the_screen_is_the_one_of_the_console_after_every_size() {
    let long = "0123456789".repeat(13);
    let few = format!("short\r\n{long}\r\nanother\r\n{long}end\r\n");
    let many: String = (0..60).map(|n| format!("line {n}\r\n{}{long}\r\n", "x".repeat(n))).collect();
    for (what, text) in [("few rows", few), ("more rows than fit", many)] {
        let Some((open, folder)) = keys(80, &text) else { return };
        let file = folder.path().join("screen.txt");
        let sizes =
            [(80, 30), (60, 30), (100, 30), (131, 30), (45, 30), (80, 20), (80, 12), (80, 30), (33, 25), (120, 40)];
        for (columns, rows) in sizes {
            verify_resize(&open, &file, columns, rows, what);
        }
    }
}

/// The guess about wrapped rows takes a line that is exactly as wide as the screen for a
/// wrapped one. The console does the same with its copy, so a resize stays right. (A selection
/// joins the two lines.)
#[cfg(windows)]
#[test]
fn a_line_exactly_as_wide_as_the_screen_counts_as_wrapped() {
    let Some((open, folder)) = keys(80, &format!("{}\r\nnext\r\n", "=".repeat(80))) else { return };
    let file = folder.path().join("screen.txt");
    for columns in [60, 80, 100] {
        verify_resize(&open, &file, columns, 30, "full line");
    }
}

#[test]
fn a_line_that_is_wrapped_is_copied_as_one() {
    let Some(bash) = shell("git-bash") else { return };
    let folder = tempfile::tempdir().unwrap();
    let mut start = clean(&bash, folder.path());
    start.size = Size { columns: 40, rows: 20 };
    let open = Open::start(start);
    open.ready(&bash, 41);
    let long: String = (0..10).map(|n| format!("part{n}-ação-")).collect();
    std::fs::write(folder.path().join("long.txt"), format!("{long}\nnext line\n")).unwrap();
    open.type_line("clear; cat long.txt");
    let snapshot = open.see("the lines", |s| {
        s.rows[0].text().starts_with("part0-") && s.rows.iter().any(|r| r.text() == "next line")
    });
    assert!(snapshot.rows[0].wrapped && snapshot.rows[1].wrapped);
    open.session.select_line(CellPoint { row: 1, column: 5, right_half: false });
    assert_eq!(open.session.selected_text().as_deref(), Some(long.as_str()));
    open.session.select_start(CellPoint { row: 0, column: 0, right_half: false });
    open.session.select_extend(CellPoint { row: 3, column: 3, right_half: true });
    assert_eq!(open.session.selected_text(), Some(format!("{long}\nnext")));
    // Typing takes the selection away.
    open.session.write(b" ");
    assert_eq!(open.session.selected_text(), None);
}

/// What a program sends and what is left of it behind the console of this Windows. The
/// printed line is the table in `docs/CODE_PANEL.md`; only what the UI can rely on is checked.
#[test]
fn what_the_console_passes_on() {
    let text = "\u{1b}]0;a title\u{7}\u{7}\u{1b}[?1049h\u{1b}[?1h\u{1b}[?1000h\u{1b}[?1006h\u{1b}[?1004h\u{1b}[?2004h\u{1b}[5 q\
                \u{1b}]52;c;aGVsbG8=\u{7}\u{1b}]8;;https://example.com/a\u{7}link\u{1b}]8;;\u{7}\r\n\
                \u{1b}[38;2;1;2;3mtrue\u{1b}[0m \u{1b}[38;5;200mindexed\u{1b}[0m \u{1b}[1mbold\u{1b}[0m \u{1b}[2mdim\u{1b}[0m \
                \u{1b}[3mitalic\u{1b}[0m \u{1b}[4munder\u{1b}[0m \u{1b}[9mstrike\u{1b}[0m \u{1b}[7minverse\u{1b}[0m\r\n";
    let Some((open, _folder)) = keys(100, text) else { return };
    let snapshot = open.session.snapshot();
    let run = |word: &str| {
        let found = snapshot.rows.iter().flat_map(|r| &r.runs).find(|r| r.text.trim() == word);
        found.unwrap_or_else(|| panic!("{word} is not a run of its own: {}", snapshot.text())).style.clone()
    };
    println!("{:?}, cursor {:?}, title {:?}", snapshot.modes, snapshot.cursor, open.session.title());
    println!("link {:?}", run("link").link);
    for word in ["bold", "under", "inverse", "dim", "italic", "strike"] {
        let found = snapshot.rows.iter().flat_map(|r| &r.runs).find(|r| r.text.contains(word)).unwrap();
        println!("{word}: {:?}", found.style);
    }
    assert_eq!(run("true").foreground, Colour::Rgb(Rgb::new(1, 2, 3)));
    // Windows 10 sends a colour of the fixed part of the palette as what it looks like.
    let fixed = [Colour::Indexed(200), Colour::Rgb(commit_bird_term::indexed_rgb(200).unwrap())];
    assert!(fixed.contains(&run("indexed").foreground), "{:?}", run("indexed"));
    assert!(run("bold").bold && run("under").underline);
    // And inverse text as black on white.
    let inverse = run("inverse");
    let swapped = (Colour::Indexed(0), Colour::Indexed(7));
    assert!(inverse.inverse || (inverse.foreground, inverse.background) == swapped, "{inverse:?}");
    assert!(open.session.title().contains("a title"));
    assert!(run("link").link.is_none_or(|address| &*address == "https://example.com/a"));
    // The focus: it arrives whole or not at all, and the next key arrives as it is.
    let rows = snapshot.rows.iter().filter(|r| !r.runs.is_empty()).count();
    open.session.focus(true);
    open.session.write(b"z");
    let arrived = |s: &Snapshot| s.rows[rows..].iter().map(|r| r.text()).collect::<String>().replace("><", " ");
    let text = arrived(&open.see("the key", |s| arrived(s).ends_with("7a>")));
    println!("the focus reaches the program: {}", text != "<7a>");
    assert!(text == "<7a>" || text == "<1b 5b 49 7a>", "{text}");
    let bells = open.events.try_iter().filter(|e| *e == Event::Bell).count();
    println!("bells: {bells}");
}
