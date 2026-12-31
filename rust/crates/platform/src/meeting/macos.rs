use super::{Activity, CALL_BUTTONS, Client, Scan};
use std::ffi::{CStr, c_char};

unsafe extern "C" {
    fn commit_bird_call_detection_available() -> bool;
    fn commit_bird_browser_joined(
        client: u32,
        matches_client: unsafe extern "C" fn(u32, *const c_char) -> bool,
        matches_button: unsafe extern "C" fn(*const c_char) -> bool,
    ) -> bool;
    fn commit_bird_scan_calls(
        state: *mut Activity,
        observe: unsafe extern "C" fn(*mut Activity, *const c_char, bool, bool),
    ) -> bool;
}

fn joined(client: Client) -> bool {
    unsafe extern "C" fn matches_client(client: u32, bundle: *const c_char) -> bool {
        // SAFETY: the bridge supplies a non-null, borrowed UTF8String.
        unsafe { CStr::from_ptr(bundle) }
            .to_str()
            .ok()
            .and_then(Activity::client)
            .is_some_and(|c| c as u32 == client)
    }
    unsafe extern "C" fn matches_button(label: *const c_char) -> bool {
        // SAFETY: the bridge retains the button label during this callback.
        unsafe { CStr::from_ptr(label) }.to_str().is_ok_and(|name| CALL_BUTTONS.contains(&name))
    }
    // SAFETY: synchronous callbacks retain no platform data.
    unsafe { commit_bird_browser_joined(client as u32, matches_client, matches_button) }
}

pub(super) fn supported() -> bool {
    // SAFETY: only checks OS availability.
    unsafe { commit_bird_call_detection_available() }
}

pub(super) fn scan(excluded: u32) -> Scan {
    unsafe extern "C" fn observe(state: *mut Activity, name: *const c_char, input: bool, output: bool) {
        // SAFETY: the bridge passes non-null UTF8String storage for this callback
        // and invokes us synchronously with the caller's exclusive state pointer.
        unsafe {
            if let Ok(id) = CStr::from_ptr(name).to_str() {
                (*state).add(id, input, output);
            }
        }
    }

    let mut active = Activity::default();
    // SAFETY: the function retains neither pointer.
    if unsafe { commit_bird_scan_calls(&mut active, observe) } { active.exclude(excluded); active.result(joined) } else { Scan::Unavailable }
}
