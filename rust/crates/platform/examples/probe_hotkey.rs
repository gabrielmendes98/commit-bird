//! Registers `Ctrl+Shift+F11`, synthesizes the key press with `SendInput`, pumps this thread's
//! messages like the app's main loop, and checks the down and up events arrive.
#[path = "common/mod.rs"]
mod common;

#[cfg(not(windows))]
fn main() {
    println!("SKIP probe_hotkey: Windows only");
}

#[cfg(windows)]
fn main() {
    use commit_bird_platform::hotkeys::{Hotkeys, Pressed};
    use std::time::{Duration, Instant};
    use windows::Win32::UI::Input::KeyboardAndMouse::*;

    fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT { wVk: vk, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() },
            },
        }
    }

    /// Releases the keys on every exit path so Ctrl/Shift never stay stuck.
    struct KeysUp;
    impl Drop for KeysUp {
        fn drop(&mut self) {
            let ups = [key(VK_F11, true), key(VK_SHIFT, true), key(VK_CONTROL, true)];
            unsafe { SendInput(&ups, size_of::<INPUT>() as i32) };
        }
    }

    let mut hotkeys = Hotkeys::new().expect("Hotkeys::new");
    if let Err(e) = hotkeys.register("probe", "Ctrl+Shift+F11") {
        common::verdict("probe_hotkey", false, &format!("register failed: {e}"));
    }
    let duplicate = hotkeys.register("other", "Control+Shift+F11");
    println!("same shortcut under a second name: {duplicate:?}");

    let sent = {
        let _guard = KeysUp;
        let downs = [key(VK_CONTROL, false), key(VK_SHIFT, false), key(VK_F11, false)];
        let sent = unsafe { SendInput(&downs, size_of::<INPUT>() as i32) };
        std::thread::sleep(Duration::from_millis(30));
        sent
    };
    println!("SendInput injected {sent}/3 key-downs (and the key-ups)");

    let started = Instant::now();
    let mut events = Vec::new();
    let mut first_down = None;
    common::pump_until(Duration::from_secs(3), || {
        for event in hotkeys.poll() {
            if event.1 == Pressed::Down && first_down.is_none() {
                first_down = Some(started.elapsed());
            }
            events.push(event);
        }
        events.iter().any(|e| e.1 == Pressed::Up)
    });
    hotkeys.unregister_all();
    println!("events: {events:?}");
    let got_down = events.contains(&("probe".to_string(), Pressed::Down));
    let got_up = events.contains(&("probe".to_string(), Pressed::Up));
    common::verdict(
        "probe_hotkey",
        sent == 3 && got_down && got_up && duplicate.is_err(),
        &format!("Ctrl+Shift+F11 down after {:?}, up {}", first_down.unwrap_or_default(), if got_up { "received" } else { "missing" }),
    );
}
