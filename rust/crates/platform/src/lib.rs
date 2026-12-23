//! Meeting Copilot platform services for Windows and macOS: audio devices, screen capture,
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
pub mod screen;
pub mod secrets;
pub mod single_instance;
pub mod tray;
pub mod window;

#[cfg(windows)]
mod win;

/// The application name used for the credential store service, the login item and the
/// single-instance lock (`app.setName("Meeting Copilot")` in `src/main.ts`).
pub const APP_NAME: &str = "Meeting Copilot";

#[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
pub(crate) fn not_supported(what: &str) -> String {
    format!("{what} is not supported yet on this platform.")
}
