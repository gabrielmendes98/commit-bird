//! Commit Bird platform services for Windows and macOS: audio devices, screen capture,
//! global hotkeys, secrets, window control, autostart, single instance, tray.
//!
//! Threading: create, use and drop `hotkeys::Hotkeys` and `tray::Tray` on the GPUI main thread
//! that pumps OS events. Native window operations on macOS are also main-thread affine.
//! `audio::start_capture` owns its capture worker; call it from anywhere.
pub mod audio;
pub mod autostart;
pub mod gh;
pub mod git;
pub mod hotkeys;
pub mod permissions;

/// Cache the native version, rather than spawning sw_vers for each frame.
pub fn macos_major_version() -> Option<u32> {
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" { fn commit_bird_macos_major_version() -> i32; }
        static VERSION: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
        // SAFETY: the platform bridge returns a scalar and has no arguments.
        Some(*VERSION.get_or_init(|| unsafe { commit_bird_macos_major_version() as u32 }))
    }
    #[cfg(not(target_os = "macos"))]
    { None }
}
pub mod screen;
pub mod secrets;
pub mod single_instance;
pub mod tray;
pub mod window;

#[cfg(windows)]
mod win;

/// User-facing name for desktop windows and the tray.
pub const DISPLAY_NAME: &str = "Commit Bird";

/// Stable legacy identifier for the credential service and login item.
/// Changing this would disconnect existing users from their saved keys and startup preference.
pub const APP_NAME: &str = "Meeting Copilot";

#[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
pub(crate) fn not_supported(what: &str) -> String {
    format!("{what} is not supported yet on this platform.")
}
