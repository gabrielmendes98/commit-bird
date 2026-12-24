//! Takes the single-instance lock, then launches itself as a second process that must find the
//! lock held and signal the first instance; finally checks the lock is free after release.
#[path = "common/mod.rs"]
mod common;

#[cfg(not(any(windows, target_os = "macos")))]
fn main() {
    println!("SKIP probe_single_instance: Windows and macOS only");
}

#[cfg(any(windows, target_os = "macos"))]
fn main() {
    use commit_bird_platform::single_instance::acquire;
    use std::process::Command;
    use std::time::{Duration, Instant};

    let args: Vec<String> = std::env::args().collect();
    // Child modes: `--second <name>` must see the lock held and signal; `--free <name>` must get it.
    if args.len() == 3 && args[1] == "--second" {
        match acquire(&args[2]) {
            Ok(_) => std::process::exit(2),
            Err(running) => std::process::exit(if running.signal().is_ok() { 0 } else { 3 }),
        }
    }
    if args.len() == 3 && args[1] == "--free" {
        std::process::exit(if acquire(&args[2]).is_ok() { 0 } else { 4 });
    }

    let name = format!("Commit Bird Probe {}", std::process::id());
    let exe = std::env::current_exe().expect("current exe");
    let first = acquire(&name).expect("first instance gets the lock");
    let enforced = first.error().is_none();
    let child = Command::new(&exe).args(["--second", &name]).status().expect("spawn second instance");
    let started = Instant::now();
    let signalled = first.wait_signal(Duration::from_secs(5));
    let latency = started.elapsed();
    let coalesced = !first.poll_signals();
    drop(first);
    let free = Command::new(&exe).args(["--free", &name]).status().expect("spawn third instance");
    println!("lock enforced: {enforced}; second instance exit {:?}; signal received: {signalled} ({latency:?}); after release third instance exit {:?}", child.code(), free.code());
    common::verdict(
        "probe_single_instance",
        enforced && child.success() && signalled && coalesced && free.success(),
        "second process saw AlreadyRunning and signalled the first; lock free after drop",
    );
}
