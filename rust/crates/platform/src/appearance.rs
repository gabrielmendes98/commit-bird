//! Read the app colour preference on the UI thread. A missing value is not a
//! colour change. Callers can keep the previous palette and retry later.

#[cfg(windows)]
pub fn apps_use_light() -> Option<bool> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    use windows::core::w;

    let mut value = 0u32;
    let mut size = std::mem::size_of_val(&value) as u32;
    // SAFETY: the string literals are NUL-terminated. RegGetValueW can write
    // at most the size of this DWORD and does not retain the pointers.
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(std::ptr::addr_of_mut!(value).cast()),
            Some(&mut size),
        )
    };
    if result.is_err() || size != 4 { return None; }
    match value {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

#[cfg(target_os = "macos")]
pub fn apps_use_light() -> Option<bool> {
    unsafe extern "C" { fn commit_bird_macos_apps_use_light() -> i32; }
    // SAFETY: the bridge accepts no pointers and returns a scalar. It rejects
    // calls from other threads before touching AppKit.
    match unsafe { commit_bird_macos_apps_use_light() } {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn apps_use_light() -> Option<bool> { None }
