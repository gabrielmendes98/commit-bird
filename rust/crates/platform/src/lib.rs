//! Meeting Copilot platform services (Windows first): audio devices, screen
//! capture, global hotkeys, secrets, window control, autostart, single instance, tray.
//!
//! Every module compiles on every target; on targets other than Windows the OS-facing calls
//! return "... is not supported yet on this platform." errors. See `docs/ARCHITECTURE.md`.
//!
//! Threading: `hotkeys::Hotkeys` and `tray::Tray` own hidden Win32 windows and must be created,
//! used and dropped on the thread that pumps the Win32 message loop (GPUI's main thread); both are
//! `!Send`. `window::*` functions may be called from any thread, but changing a window's styles
//! from its own thread avoids cross-thread `SendMessage` stalls, so prefer the main thread.
//! `audio::start_capture` spawns and owns its own capture thread; call it from anywhere.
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

/// The application name used for the Credential Manager service, the Run value and the
/// single-instance lock (`app.setName("Meeting Copilot")` in `src/main.ts`).
pub const APP_NAME: &str = "Meeting Copilot";

#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn not_supported(what: &str) -> String {
    format!("{what} is not supported yet on this platform.")
}
