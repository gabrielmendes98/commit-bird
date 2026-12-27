use super::{Activity, Scan};
use std::ffi::{CStr, c_char};

unsafe extern "C" {
    fn commit_bird_call_detection_available() -> bool;
    fn commit_bird_scan_calls(
        state: *mut Activity,
        observe: unsafe extern "C" fn(*mut Activity, *const c_char, bool, bool),
    ) -> bool;
}

pub(super) fn supported() -> bool {
    // SAFETY: only checks OS availability.
    unsafe { commit_bird_call_detection_available() }
}

pub(super) fn scan() -> Scan {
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
    if unsafe { commit_bird_scan_calls(&mut active, observe) } { active.result() } else { Scan::Unavailable }
}
