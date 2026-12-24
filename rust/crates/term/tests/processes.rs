//! Nothing that was started stays behind, and nothing that was not started is touched.
#![cfg(any(windows, target_os = "macos"))]

mod common;

#[cfg(windows)]
use std::path::Path;
#[cfg(windows)]
use std::time::{Duration, Instant};

#[cfg(windows)]
use common::{Open, Probe, alive, clean, installed, shell, wait};
#[cfg(windows)]
use commit_bird_term::{Event, Shell};
#[cfg(windows)]
use serde_json::json;

/// A shell in which a program started a child and ended. Returns the number of the child.
#[cfg(windows)]
fn with_grandchild(shell: &Shell, folder: &Path) -> (Open, u32) {
    Probe::put(folder, "parent", json!([{"child": ""}]));
    let open = Open::start(clean(shell, folder));
    open.ready(shell, 41);
    open.run(shell, "parent");
    let child = wait("the child", || std::fs::read_to_string(folder.join("child.txt")).ok()?.parse().ok());
    open.ready(shell, 70);
    assert!(alive(child));
    (open, child)
}

#[cfg(windows)]
#[test]
fn ending_a_session_ends_what_was_started_in_it() {
    for shell in installed() {
        let folder = tempfile::tempdir().unwrap();
        let (open, child) = with_grandchild(&shell, folder.path());
        let all = open.session.processes();
        assert!(all.len() >= 2 && all.contains(&child), "{}: {all:?}", shell.id);
        let asked = Instant::now();
        open.session.kill();
        assert!(asked.elapsed() < Duration::from_millis(500), "kill waits");
        let (_, killed) = open.ended();
        assert!(killed);
        wait("all of them to end", || (!all.iter().any(|id| alive(*id))).then_some(()));
        assert!(open.session.processes().is_empty());
    }
}

#[cfg(windows)]
#[test]
fn dropping_a_session_ends_it_without_an_event() {
    let Some(cmd) = shell("cmd") else { return };
    let folder = tempfile::tempdir().unwrap();
    let (Open { session, events }, child) = with_grandchild(&cmd, folder.path());
    let all = session.processes();
    let asked = Instant::now();
    drop(session);
    assert!(asked.elapsed() < Duration::from_millis(500), "drop waits");
    wait("all of them to end", || (!all.iter().chain([&child]).any(|id| alive(*id))).then_some(()));
    // The threads end and let the callback go. An end nobody waits for is not told.
    while let Ok(event) = events.recv_timeout(common::PATIENCE) {
        assert!(!matches!(event, Event::Exited { .. }), "told after the drop");
    }
}

#[cfg(windows)]
#[test]
fn a_shell_that_exits_takes_its_children_along() {
    let Some(cmd) = shell("cmd") else { return };
    let folder = tempfile::tempdir().unwrap();
    let (open, child) = with_grandchild(&cmd, folder.path());
    open.type_line("exit");
    assert_eq!(open.ended(), (0, false));
    wait("the child to end", || (!alive(child)).then_some(()));
}

#[cfg(windows)]
#[test]
fn ending_one_session_leaves_the_other_alone() {
    let Some(cmd) = shell("cmd") else { return };
    let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (first, first_child) = with_grandchild(&cmd, one.path());
    let (second, second_child) = with_grandchild(&cmd, two.path());
    let others = first.session.processes();
    assert!(second.session.processes().iter().all(|id| !others.contains(id)));
    first.session.kill();
    assert!(first.ended().1);
    wait("the first child to end", || (!alive(first_child)).then_some(()));
    assert!(alive(second_child) && second.session.is_running());
    second.ready(&cmd, 99);
}

#[cfg(windows)]
/// The rule that processes start in two places only: a terminal and the review runner.
#[test]
fn only_two_modules_start_processes() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for file in std::fs::read_dir(src).unwrap() {
        let path = file.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        // The probe is a test program and is never shipped.
        if ["session.rs", "headless.rs", "probe.rs"].contains(&name.as_str()) {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        for word in ["Command::new", "CommandBuilder", "spawn_command", "ShellExecute", "CreateProcess"] {
            assert!(!text.contains(word), "{name} has {word}");
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn ending_a_terminal_ends_its_job_control_groups() {
    use commit_bird_term::Shell;
    use common::{Open, clean, wait};

    let folder = tempfile::tempdir().unwrap();
    let shell = Shell { id: "zsh", name: "zsh".into(), program: "/bin/zsh".into() };
    let open = Open::start(clean(&shell, folder.path()));
    open.type_line("sleep 30 & echo $! > child.txt");
    let child: u32 = wait("terminal child pid", || std::fs::read_to_string(folder.path().join("child.txt")).ok()?.trim().parse().ok());
    assert!(open.session.processes().contains(&child), "child in a separate job control group must be counted");
    open.session.kill();
    assert!(open.ended().1);
    wait("the terminal child to end", || {
        (unsafe { libc::kill(child as i32, 0) } != 0).then_some(())
    });
    assert!(open.session.processes().is_empty());
}
