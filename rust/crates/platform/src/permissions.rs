//! Privacy permissions: the Windows counterpart of `systemPreferences.getMediaAccessStatus`
//! and the System Settings links in `src/main.ts:1027-1041` / `src/permissions.ts`.
//!
//! Windows has no screen-recording permission, so `Screen` is always granted. The microphone is
//! governed by the capability consent store:
//! - policy `HKLM\SOFTWARE\Policies\Microsoft\Windows\AppPrivacy\LetAppsAccessMicrophone = 2`
//!   (force deny) or `HKLM\...\ConsentStore\microphone\Value = Deny` ("Microphone access for this
//!   device is off", admin only) give `Restricted`;
//! - `HKCU\...\ConsentStore\microphone\Value = Deny` ("Allow apps to access your microphone") or
//!   `HKCU\...\ConsentStore\microphone\NonPackaged\Value = Deny` ("Allow desktop apps to access
//!   your microphone") give `Denied`;
//! - otherwise `Granted` (absent values mean the Windows default, allowed).

/// What the original called `PermissionKind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermissionKind {
    Screen,
    Microphone,
    Speech,
}

impl PermissionKind {
    /// `"screen" | "microphone" | "speech"`; anything else is the original's "Unknown permission.".
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "screen" => Ok(Self::Screen),
            "microphone" => Ok(Self::Microphone),
            "speech" => Ok(Self::Speech),
            _ => Err("Unknown permission.".into()),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Screen => "screen",
            Self::Microphone => "microphone",
            Self::Speech => "speech",
        }
    }
}

/// What the original called `PermissionStatus`, with the same strings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermissionStatus {
    Granted,
    Denied,
    Restricted,
    NotDetermined,
    Unknown,
}

impl PermissionStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Granted => "granted",
            Self::Denied => "denied",
            Self::Restricted => "restricted",
            Self::NotDetermined => "not-determined",
            Self::Unknown => "unknown",
        }
    }
}

/// Message for when [`microphone_status`] is denied or restricted.
#[cfg(not(target_os = "macos"))]
pub const MICROPHONE_DENIED_MESSAGE: &str = "Allow microphone access in Windows Settings → Privacy → Microphone.";
#[cfg(target_os = "macos")]
pub const MICROPHONE_DENIED_MESSAGE: &str = "Allow microphone access in macOS System Settings → Privacy & Security.";

/// Status from the consent-store values (`None` = value absent). Pure; see the module docs.
pub fn microphone_status_from(
    policy_let_apps_access: Option<u32>,
    machine: Option<&str>,
    user: Option<&str>,
    user_desktop_apps: Option<&str>,
) -> PermissionStatus {
    let denies = |value: Option<&str>| value.is_some_and(|v| v.eq_ignore_ascii_case("deny"));
    if policy_let_apps_access == Some(2) || denies(machine) {
        PermissionStatus::Restricted
    } else if denies(user) || denies(user_desktop_apps) {
        PermissionStatus::Denied
    } else {
        PermissionStatus::Granted
    }
}

/// `systemPreferences.getMediaAccessStatus(kind)`. On macOS, speech is checked using the
/// same native helper used for local transcription, so the credential belongs to its TCC identity.
pub fn status(kind: PermissionKind) -> PermissionStatus {
    #[cfg(target_os = "macos")]
    return imp::status(kind);
    #[cfg(not(target_os = "macos"))]
    match kind {
        PermissionKind::Screen => {
            if cfg!(windows) {
                PermissionStatus::Granted
            } else {
                PermissionStatus::Unknown
            }
        }
        PermissionKind::Microphone => microphone_status(),
        PermissionKind::Speech => PermissionStatus::Unknown,
    }
}

/// The microphone privacy status for desktop apps such as Commit Bird.
pub fn microphone_status() -> PermissionStatus {
    imp::microphone_status()
}

/// The native System Settings privacy page for `kind`.
pub fn settings_uri(kind: PermissionKind) -> &'static str {
    #[cfg(target_os = "macos")]
    return match kind {
        PermissionKind::Microphone => "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone",
        PermissionKind::Speech => "x-apple.systempreferences:com.apple.preference.security?Privacy_SpeechRecognition",
        PermissionKind::Screen => "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture",
    };
    #[cfg(not(target_os = "macos"))]
    match kind {
        PermissionKind::Microphone => "ms-settings:privacy-microphone",
        PermissionKind::Speech => "ms-settings:privacy-speech",
        PermissionKind::Screen => "ms-settings:privacy",
    }
}

/// Open the native Settings privacy page for `kind`.
pub fn open_privacy_settings(kind: PermissionKind) -> Result<(), String> {
    imp::open(settings_uri(kind))
}

#[cfg(windows)]
mod imp {
    use super::{PermissionStatus, microphone_status_from};
    use crate::win::{pcwstr, wide};
    use windows::Win32::System::Registry::*;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    const CONSENT: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone";
    const POLICY: &str = r"SOFTWARE\Policies\Microsoft\Windows\AppPrivacy";

    fn read(root: HKEY, path: &str, name: &str, flags: REG_ROUTINE_FLAGS) -> Result<Option<Vec<u8>>, ()> {
        let path = wide(path);
        let name = wide(name);
        let mut size = 0u32;
        let status = unsafe { RegGetValueW(root, pcwstr(&path), pcwstr(&name), flags, None, None, Some(&mut size)) };
        // A missing consent entry uses the Windows default. Access errors do not.
        if matches!(status.0, 2 | 3) { return Ok(None); }
        if status.is_err() || size > 65536 { return Err(()); }
        let mut data = vec![0u8; size as usize];
        let status = unsafe {
            RegGetValueW(root, pcwstr(&path), pcwstr(&name), flags, None, Some(data.as_mut_ptr().cast()), Some(&mut size))
        };
        if status.is_err() { return Err(()); }
        data.truncate(size as usize);
        Ok(Some(data))
    }

    fn read_string(root: HKEY, path: &str) -> Result<Option<String>, ()> {
        let Some(data) = read(root, path, "Value", RRF_RT_REG_SZ)? else { return Ok(None) };
        if data.len() % 2 != 0 { return Err(()); }
        let units: Vec<u16> = data.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
        Ok(Some(String::from_utf16(&units[..units.iter().position(|&u| u == 0).unwrap_or(units.len())]).map_err(|_| ())?))
    }

    fn check() -> Result<PermissionStatus, ()> {
        let policy = read(HKEY_LOCAL_MACHINE, POLICY, "LetAppsAccessMicrophone", RRF_RT_REG_DWORD)?
            .map(|bytes| bytes.try_into().map(u32::from_le_bytes).map_err(|_| ())).transpose()?;
        Ok(microphone_status_from(
            policy,
            read_string(HKEY_LOCAL_MACHINE, CONSENT)?.as_deref(),
            read_string(HKEY_CURRENT_USER, CONSENT)?.as_deref(),
            read_string(HKEY_CURRENT_USER, &format!(r"{CONSENT}\NonPackaged"))?.as_deref(),
        ))
    }

    pub fn microphone_status() -> PermissionStatus {
        check().unwrap_or(PermissionStatus::Unknown)
    }

    pub fn open(uri: &str) -> Result<(), String> {
        let verb = wide("open");
        let target = wide(uri);
        let result = unsafe { ShellExecuteW(None, pcwstr(&verb), pcwstr(&target), None, None, SW_SHOWNORMAL) };
        // ShellExecuteW reports success with a value greater than 32.
        if result.0 as isize > 32 { Ok(()) } else { Err("Could not open Windows Settings.".into()) }
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::{PermissionKind, PermissionStatus};
    use std::ffi::{CString, c_char};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    unsafe extern "C" {
        fn commit_bird_macos_microphone_status() -> i32;
        fn commit_bird_macos_screen_granted() -> bool;
        fn commit_bird_macos_open_settings(uri: *const c_char) -> bool;
    }

    pub fn status(kind: PermissionKind) -> PermissionStatus {
        match kind {
            PermissionKind::Screen => {
                if unsafe { commit_bird_macos_screen_granted() } {
                    PermissionStatus::Granted
                } else {
                    // Core Graphics exposes only whether access is currently granted.
                    PermissionStatus::Denied
                }
            }
            PermissionKind::Microphone => microphone_status(),
            PermissionKind::Speech => speech_status(false).unwrap_or(PermissionStatus::Unknown),
        }
    }

    pub fn microphone_status() -> PermissionStatus {
        // AVAuthorizationStatus values are defined in AVFoundation.
        match unsafe { commit_bird_macos_microphone_status() } {
            0 => PermissionStatus::NotDetermined,
            1 => PermissionStatus::Restricted,
            2 => PermissionStatus::Denied,
            3 => PermissionStatus::Granted,
            _ => PermissionStatus::Unknown,
        }
    }

    pub(super) fn speech_status(request: bool) -> Option<PermissionStatus> {
        let helper = commit_bird_core::paths::native_helper("speech-transcribe").ok()?;
        let directory = tempfile::tempdir().ok()?;
        let output = directory.path().join("status.json");
        let mut child = Command::new(helper)
            .env_clear().envs(commit_bird_core::child_env::native_environment())
            .arg(if request { "--request-permission" } else { "--permission-status" }).arg(&output)
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok()?;
        let started = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(status)) if status.success() => break,
                Ok(Some(_)) => return None,
                Ok(None) if started.elapsed() < Duration::from_secs(if request { 120 } else { 5 }) => std::thread::sleep(Duration::from_millis(25)),
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
            }
        }
        let status: serde_json::Value = serde_json::from_slice(&std::fs::read(output).ok()?).ok()?;
        Some(match status["status"].as_str()? {
            "granted" => PermissionStatus::Granted,
            "denied" => PermissionStatus::Denied,
            "restricted" => PermissionStatus::Restricted,
            "not-determined" => PermissionStatus::NotDetermined,
            _ => PermissionStatus::Unknown,
        })
    }

    pub fn open(uri: &str) -> Result<(), String> {
        let uri = CString::new(uri).map_err(|_| "Invalid System Settings URI.".to_string())?;
        if unsafe { commit_bird_macos_open_settings(uri.as_ptr()) } {
            Ok(())
        } else {
            Err("Could not open macOS System Settings.".into())
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod imp {
    use super::PermissionStatus;

    pub fn microphone_status() -> PermissionStatus {
        PermissionStatus::Unknown
    }

    pub fn open(_uri: &str) -> Result<(), String> {
        Err(crate::not_supported("Opening privacy settings"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn consent_values_map_to_statuses() {
        use PermissionStatus::*;
        assert_eq!(microphone_status_from(None, None, None, None), Granted);
        assert_eq!(microphone_status_from(None, Some("Allow"), Some("Allow"), Some("Allow")), Granted);
        assert_eq!(microphone_status_from(None, Some("Allow"), Some("Deny"), Some("Allow")), Denied);
        assert_eq!(microphone_status_from(None, Some("Allow"), Some("Allow"), Some("Deny")), Denied);
        assert_eq!(microphone_status_from(None, Some("Deny"), Some("Allow"), None), Restricted);
        assert_eq!(microphone_status_from(Some(2), None, None, None), Restricted);
        assert_eq!(microphone_status_from(Some(1), None, None, None), Granted);
    }

    #[test]
    fn kinds_and_statuses_use_the_original_strings() {
        for kind in ["screen", "microphone", "speech"] {
            assert_eq!(PermissionKind::parse(kind).unwrap().as_str(), kind);
        }
        assert_eq!(PermissionKind::parse("camera").unwrap_err(), "Unknown permission.");
        assert_eq!(PermissionStatus::NotDetermined.as_str(), "not-determined");
        #[cfg(not(target_os = "macos"))]
        assert_eq!(settings_uri(PermissionKind::Microphone), "ms-settings:privacy-microphone");
        #[cfg(target_os = "macos")]
        assert_eq!(settings_uri(PermissionKind::Microphone), "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone");
    }

    #[cfg(windows)]
    #[test]
    fn this_machine_reports_a_status() {
        assert_ne!(status(PermissionKind::Microphone), PermissionStatus::NotDetermined);
        assert_eq!(status(PermissionKind::Screen), PermissionStatus::Granted);
    }
}


/// Only call on a background worker after an explicit click. This waits for
/// the system prompt or helper without opening a capture device.
#[cfg(target_os = "macos")]
pub fn request(kind: PermissionKind) {
    unsafe extern "C" {
        fn commit_bird_request_microphone();
        fn commit_bird_request_screen();
    }
    match kind {
        PermissionKind::Microphone => unsafe { commit_bird_request_microphone() },
        PermissionKind::Screen => unsafe { commit_bird_request_screen() },
        PermissionKind::Speech => { let _ = imp::speech_status(true); }
    }
}
