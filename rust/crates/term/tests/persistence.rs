use commit_bird_term::{
    Start,
    service::{Client, Location},
};
use std::path::Path;
use std::time::{Duration, Instant};

fn until(mut ok: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while !ok() {
        assert!(Instant::now() < deadline, "terminal did not reach expected state");
        std::thread::sleep(Duration::from_millis(30));
    }
}

fn shell(folder: &Path) -> Start {
    let shell = commit_bird_term::shells()
        .into_iter()
        .find(|s| {
            if cfg!(windows) {
                s.id == "cmd"
            } else {
                s.id == "bash" || s.id == "shell"
            }
        })
        .unwrap();
    let mut start = Start::new(shell, folder);
    start.clean = true;
    start
}

const PROBE: &str = env!("CARGO_BIN_EXE_commit-bird-term-probe");

#[test]
fn two_attachments_share_process_directory_screen_scrollback_and_jobs_without_replaying_input() {
    let profile = tempfile::tempdir().unwrap();
    let folder = profile.path();
    std::fs::create_dir(folder.join("nested")).unwrap();
    let id = commit_bird_core::workbench::new_id();
    let location = Location::new(folder, &id, "project/main".into()).unwrap();
    let first = Client::spawn(Path::new(PROBE), Some(location.clone()), shell(folder), |_| {}).unwrap();
    until(|| !first.snapshot().text().trim().is_empty());
    first.resize(94, 12);
    until(|| first.snapshot().columns == 94);
    assert!(first.write(b"cd nested\recho once>>count.txt\r"));
    for _ in 0..18 {
        assert!(first.write(b"echo scroll\r"));
    }
    until(|| first.snapshot().scroll.history > 5);
    let before = first.processes();
    let command = if cfg!(windows) {
        "ping -n 3 127.0.0.1 >nul && echo still-here>alive.txt\r"
    } else {
        "sleep 1 && echo still-here>alive.txt\r"
    };
    assert!(first.write(command.as_bytes()));
    until(|| first.snapshot().text().contains("alive.txt"));
    first.detach();
    drop(first);
    until(|| folder.join("nested/alive.txt").is_file());
    let other = Location::new(folder, &id, "different".into()).unwrap();
    assert!(Client::attach(other, |_| {}).is_err());
    let second = Client::attach(location.clone(), |_| {}).unwrap();
    assert!(second.snapshot().scroll.history > 5);
    assert_eq!(second.snapshot().columns, 94);
    assert!(second.snapshot().text().contains("alive.txt"));
    #[cfg(any(windows, target_os = "macos"))]
    assert!(!before.is_empty());
    assert_eq!(before, second.processes());
    second.scroll(5);
    until(|| second.snapshot().scroll.offset == 5);
    assert!(second.write(b"echo back>after.txt\r"));
    until(|| folder.join("nested/after.txt").is_file());
    assert_eq!(
        std::fs::read_to_string(folder.join("nested/count.txt")).unwrap().trim(),
        "once"
    );
    let lease = std::fs::read_to_string(folder.join("terminal-services").join(&id)).unwrap();
    assert!(!lease.contains("alive.txt") && !lease.contains("scroll") && !lease.contains("nested"));
    second.kill();
    until(|| !second.is_running());
    assert!(!location.exists());
    assert!(Client::attach(location, |_| {}).is_err());
}

#[test]
fn unsafe_layout_ids_cannot_select_a_lease() {
    for id in ["../escape", "", "a/b", "C:\\folder"] {
        assert!(Location::new(Path::new("."), id, "project".into()).is_err());
    }
}
