//! Launch at login: the replacement for `app.setLoginItemSettings({ openAtLogin })`
//! (`src/main.ts:478`). Windows uses the per-user Run key,
//! `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, value [`crate::APP_NAME`], data the
//! quoted executable path. A "disabled" mark left by Task Manager under
//! `Explorer\StartupApproved\Run` is cleared when enabling (the user asked for it in Settings)
//! and respected by [`is_auto_launch`].
//! The macOS app bundle uses Service Management's main app login item. A standalone development
//! executable (or a caller using a custom name) uses a per-user LaunchAgent, loaded at login.

use std::path::Path;

#[cfg(not(target_os = "macos"))]
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(not(target_os = "macos"))]
const APPROVED_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

/// The Run value data for `exe_path`: the path in double quotes.
pub fn run_command(exe_path: &Path) -> String {
    format!("\"{}\"", exe_path.display())
}

/// Whether a `StartupApproved\Run` value marks the entry disabled (Task Manager writes `03`
/// in the first byte when disabled and `02` when enabled, i.e. odd means disabled; absent
/// means enabled).
pub fn approved_value_disables(data: &[u8]) -> bool {
    data.first().is_some_and(|flag| flag & 1 == 1)
}

/// Turn launching at login on (pointing at `exe_path`) or off.
pub fn set_auto_launch(enabled: bool, exe_path: &Path) -> Result<(), String> {
    set_auto_launch_named(crate::APP_NAME, enabled, exe_path)
}

/// Whether the app is set to launch at login (a Run value exists and Task Manager has not
/// disabled it).
pub fn is_auto_launch() -> Result<bool, String> {
    is_auto_launch_named(crate::APP_NAME)
}

/// The command stored in the Run value, if any (e.g. to notice that the exe moved).
pub fn auto_launch_command() -> Result<Option<String>, String> {
    #[cfg(target_os = "macos")]
    return imp::command(crate::APP_NAME);
    #[cfg(not(target_os = "macos"))]
    imp::read_string(RUN_KEY, crate::APP_NAME)
}

/// [`set_auto_launch`] under another value name.
pub fn set_auto_launch_named(name: &str, enabled: bool, exe_path: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    return imp::set(name, enabled, exe_path);
    #[cfg(not(target_os = "macos"))]
    if enabled {
        imp::write_string(RUN_KEY, name, &run_command(exe_path))?;
        imp::delete_value(APPROVED_KEY, name)
    } else {
        imp::delete_value(RUN_KEY, name)?;
        imp::delete_value(APPROVED_KEY, name)
    }
}

/// [`is_auto_launch`] under another value name.
pub fn is_auto_launch_named(name: &str) -> Result<bool, String> {
    #[cfg(target_os = "macos")]
    return imp::enabled(name);
    #[cfg(not(target_os = "macos"))]
    {
        if imp::read_string(RUN_KEY, name)?.is_none() {
            return Ok(false);
        }
        Ok(!imp::read_binary(APPROVED_KEY, name)?.is_some_and(|data| approved_value_disables(&data)))
    }
}

/// Restore a Run value exactly (`None` removes it). For callers that must leave a machine as
/// they found it, such as the probe.
pub fn restore_run_value(name: &str, command: Option<&str>) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    return match command {
        Some(command) => {
            let path = command.strip_prefix('"').and_then(|s| s.strip_suffix('"'))
                .ok_or_else(|| "A login item command must be a quoted executable path.".to_string())?;
            imp::set(name, true, Path::new(path))
        }
        None => imp::set(name, false, Path::new("")),
    };
    #[cfg(not(target_os = "macos"))]
    match command {
        Some(command) => imp::write_string(RUN_KEY, name, command),
        None => imp::delete_value(RUN_KEY, name),
    }
}

#[cfg(windows)]
mod imp {
    use crate::win::{pcwstr, wide};
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
    use windows::Win32::System::Registry::*;

    fn fail(what: &str, code: WIN32_ERROR) -> String {
        format!("Could not update the login item ({what}: {}).", windows::core::Error::from(code.to_hresult()).message())
    }

    struct Key(HKEY);
    impl Drop for Key {
        fn drop(&mut self) {
            let _ = unsafe { RegCloseKey(self.0) };
        }
    }

    fn open(path: &str, write: bool) -> Result<Option<Key>, String> {
        let path = wide(path);
        let mut key = HKEY::default();
        let status = unsafe {
            if write {
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    pcwstr(&path),
                    None,
                    None,
                    REG_OPTION_NON_VOLATILE,
                    KEY_READ | KEY_WRITE,
                    None,
                    &mut key,
                    None,
                )
            } else {
                RegOpenKeyExW(HKEY_CURRENT_USER, pcwstr(&path), None, KEY_READ, &mut key)
            }
        };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if status.is_err() {
            return Err(fail("open key", status));
        }
        Ok(Some(Key(key)))
    }

    fn read_raw(path: &str, name: &str) -> Result<Option<(REG_VALUE_TYPE, Vec<u8>)>, String> {
        let Some(key) = open(path, false)? else { return Ok(None) };
        let name = wide(name);
        let mut kind = REG_VALUE_TYPE::default();
        let mut size = 0u32;
        let status = unsafe { RegQueryValueExW(key.0, pcwstr(&name), None, Some(&mut kind), None, Some(&mut size)) };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if status.is_err() {
            return Err(fail("read value", status));
        }
        let mut data = vec![0u8; size as usize];
        let status = unsafe {
            RegQueryValueExW(key.0, pcwstr(&name), None, Some(&mut kind), Some(data.as_mut_ptr()), Some(&mut size))
        };
        if status.is_err() {
            return Err(fail("read value", status));
        }
        data.truncate(size as usize);
        Ok(Some((kind, data)))
    }

    pub fn read_string(path: &str, name: &str) -> Result<Option<String>, String> {
        let Some((kind, data)) = read_raw(path, name)? else { return Ok(None) };
        if kind != REG_SZ && kind != REG_EXPAND_SZ {
            return Ok(Some(String::new()));
        }
        let units: Vec<u16> = data.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
        let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
        Ok(Some(String::from_utf16_lossy(&units[..end])))
    }

    pub fn read_binary(path: &str, name: &str) -> Result<Option<Vec<u8>>, String> {
        Ok(read_raw(path, name)?.map(|(_, data)| data))
    }

    pub fn write_string(path: &str, name: &str, value: &str) -> Result<(), String> {
        let key = open(path, true)?.ok_or_else(|| "Could not update the login item.".to_string())?;
        let name = wide(name);
        let data: Vec<u8> = wide(value).iter().flat_map(|u| u.to_le_bytes()).collect();
        let status = unsafe { RegSetValueExW(key.0, pcwstr(&name), None, REG_SZ, Some(&data)) };
        if status.is_err() {
            return Err(fail("write value", status));
        }
        Ok(())
    }

    pub fn delete_value(path: &str, name: &str) -> Result<(), String> {
        let Some(key) = open_for_delete(path)? else { return Ok(()) };
        let name = wide(name);
        let status = unsafe { RegDeleteValueW(key.0, pcwstr(&name)) };
        if status.is_err() && status != ERROR_FILE_NOT_FOUND {
            return Err(fail("delete value", status));
        }
        Ok(())
    }

    fn open_for_delete(path: &str) -> Result<Option<Key>, String> {
        let path = wide(path);
        let mut key = HKEY::default();
        let status = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, pcwstr(&path), None, KEY_SET_VALUE, &mut key) };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if status.is_err() {
            return Err(fail("open key", status));
        }
        Ok(Some(Key(key)))
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::run_command;
    use std::ffi::{CStr, CString, c_char};
    use std::path::Path;
    use std::ptr;

    unsafe extern "C" {
        fn commit_bird_macos_login_service_status() -> i32;
        fn commit_bird_macos_login_service_set(enabled: bool, error: *mut *mut c_char) -> bool;
        fn commit_bird_macos_launch_agent_read(label: *const c_char, executable: *mut *mut c_char, error: *mut *mut c_char) -> bool;
        fn commit_bird_macos_launch_agent_write(label: *const c_char, executable: *const c_char, error: *mut *mut c_char) -> bool;
        fn commit_bird_macos_launch_agent_enabled(label: *const c_char) -> bool;
    }

    const NOT_REGISTERED: i32 = 0;
    const ENABLED: i32 = 1;
    const APPROVAL_REQUIRED: i32 = 2;

    // Every byte is encoded to prevent a name from escaping ~/Library/LaunchAgents, and to
    // distinguish different callers' names even on a case-insensitive volume.
    fn label(name: &str) -> CString {
        let encoded: String = name.bytes().map(|byte| format!("{byte:02x}")).collect();
        CString::new(format!("dev.gabrielocc.commit-bird.autostart.{encoded}")).expect("ASCII label")
    }

    fn take_string(value: *mut c_char) -> Option<String> {
        if value.is_null() { return None; }
        let result = unsafe { CStr::from_ptr(value).to_string_lossy().into_owned() };
        unsafe { libc::free(value.cast()) };
        Some(result)
    }

    fn result(success: bool, error: *mut c_char) -> Result<(), String> {
        let message = take_string(error);
        if success { Ok(()) } else { Err(message.unwrap_or_else(|| "Could not update the macOS login item.".to_string())) }
    }

    fn service_status(name: &str) -> i32 {
        if name == crate::APP_NAME { unsafe { commit_bird_macos_login_service_status() } } else { -1 }
    }

    fn service_set(enabled: bool) -> Result<(), String> {
        let mut error = ptr::null_mut();
        result(unsafe { commit_bird_macos_login_service_set(enabled, &mut error) }, error)
    }

    fn agent_set(name: &str, exe_path: Option<&Path>) -> Result<(), String> {
        let label = label(name);
        let executable = exe_path.map(|path| {
            let path = path.to_str().ok_or_else(|| "The login item path is not valid UTF-8.".to_string())?;
            CString::new(path).map_err(|_| "The login item path is invalid.".to_string())
        }).transpose()?;
        let mut error = ptr::null_mut();
        let success = unsafe { commit_bird_macos_launch_agent_write(label.as_ptr(), executable.as_ref().map_or(ptr::null(), |s| s.as_ptr()), &mut error) };
        result(success, error)
    }

    fn agent_command(name: &str) -> Result<Option<String>, String> {
        let mut executable = ptr::null_mut();
        let mut error = ptr::null_mut();
        let success = unsafe { commit_bird_macos_launch_agent_read(label(name).as_ptr(), &mut executable, &mut error) };
        let executable = take_string(executable);
        result(success, error)?;
        Ok(executable.map(|path| run_command(Path::new(&path))))
    }

    pub fn command(name: &str) -> Result<Option<String>, String> {
        if matches!(service_status(name), ENABLED | APPROVAL_REQUIRED) {
            let executable = std::env::current_exe().map_err(|e| e.to_string())?;
            Ok(Some(run_command(&executable)))
        } else {
            agent_command(name)
        }
    }

    pub fn enabled(name: &str) -> Result<bool, String> {
        if service_status(name) == ENABLED { return Ok(true); }
        Ok(agent_command(name)?.is_some() && unsafe { commit_bird_macos_launch_agent_enabled(label(name).as_ptr()) })
    }

    pub fn set(name: &str, enabled: bool, exe_path: &Path) -> Result<(), String> {
        let status = service_status(name);
        if !enabled {
            if status > NOT_REGISTERED { service_set(false)?; }
            return agent_set(name, None);
        }
        if !exe_path.is_absolute() { return Err("The login item requires an absolute executable path.".into()); }
        if status >= NOT_REGISTERED && std::env::current_exe().ok().as_deref() == Some(exe_path) {
            service_set(true)?;
            return agent_set(name, None);
        }
        if matches!(status, ENABLED | APPROVAL_REQUIRED) { service_set(false)?; }
        agent_set(name, Some(exe_path))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn login_agent_label_is_safe_and_distinct() {
            let name = label("../Commit Bird & 😃");
            assert!(name.to_str().unwrap().chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '.' || ch == '-'));
            assert_ne!(label("a"), label("A"));
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod imp {
    fn unsupported<T>() -> Result<T, String> {
        Err(crate::not_supported("Launch at login"))
    }
    pub fn read_string(_path: &str, _name: &str) -> Result<Option<String>, String> {
        unsupported()
    }
    pub fn read_binary(_path: &str, _name: &str) -> Result<Option<Vec<u8>>, String> {
        unsupported()
    }
    pub fn write_string(_path: &str, _name: &str, _value: &str) -> Result<(), String> {
        unsupported()
    }
    pub fn delete_value(_path: &str, _name: &str) -> Result<(), String> {
        unsupported()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_command_quotes_the_path() {
        assert_eq!(
            run_command(Path::new(r"C:\Program Files\Commit Bird Desktop\commit-bird.exe")),
            r#""C:\Program Files\Commit Bird Desktop\commit-bird.exe""#
        );
    }

    #[test]
    fn startup_approved_flags() {
        assert!(!approved_value_disables(&[]));
        assert!(!approved_value_disables(&[2, 0, 0, 0]));
        assert!(approved_value_disables(&[3, 0, 0, 0, 0xc8, 0xe8]));
    }
}
