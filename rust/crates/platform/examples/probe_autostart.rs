//! Turns launch-at-login on, verifies the HKCU Run value, turns it off and verifies it is gone.
//! Any value that existed before is restored, so the machine is left as it was.
#[path = "common/mod.rs"]
mod common;

#[cfg(not(windows))]
fn main() {
    println!("SKIP probe_autostart: Windows only");
}

#[cfg(windows)]
fn main() {
    use commit_bird_platform::APP_NAME;
    use commit_bird_platform::autostart::*;

    let exe = std::env::current_exe().expect("current exe");
    let before = auto_launch_command().expect("read Run value");
    let was_on = is_auto_launch().expect("is_auto_launch");
    println!("before: value {before:?}, enabled {was_on}");

    let set = set_auto_launch(true, &exe);
    let on = is_auto_launch();
    let command = auto_launch_command();
    println!("after enable: {set:?}, enabled {on:?}, value {command:?}");
    let unset = set_auto_launch(false, &exe);
    let off = is_auto_launch();
    let gone = auto_launch_command();
    println!("after disable: {unset:?}, enabled {off:?}, value {gone:?}");

    let restored = restore_run_value(APP_NAME, before.as_deref());
    let after = auto_launch_command();
    println!("restored: {restored:?}, value now {after:?}");

    let ok = set.is_ok()
        && matches!(on, Ok(true))
        && command.as_ref().ok().and_then(|c| c.as_deref()) == Some(run_command(&exe).as_str())
        && unset.is_ok()
        && matches!(off, Ok(false))
        && matches!(gone, Ok(None))
        && restored.is_ok()
        && after.as_ref().ok() == Some(&before);
    common::verdict("probe_autostart", ok, "Run value set to the quoted exe path, verified, removed; prior state restored");
}
