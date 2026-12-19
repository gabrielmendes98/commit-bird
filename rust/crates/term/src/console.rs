//! What the console of older Windows versions keeps to itself, and what is done about it.
//! Seen on Windows 10, build 19045.

/// The build of Windows, or `None` on other systems.
#[cfg(windows)]
fn build() -> Option<u32> {
    use windows::Wdk::System::SystemServices::RtlGetVersion;
    use windows::Win32::System::SystemInformation::OSVERSIONINFOW;
    let mut version =
        OSVERSIONINFOW { dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32, ..Default::default() };
    // SAFETY: the struct has its size set.
    unsafe { RtlGetVersion(&mut version) }.is_ok().then_some(version.dwBuildNumber)
}

#[cfg(not(windows))]
fn build() -> Option<u32> {
    None
}

/// Before build 21376 a row that is wrapped ends like a line does. The limit is the one
/// xterm.js uses (`windowsPty.buildNumber` in
/// <https://xtermjs.org/docs/api/terminal/interfaces/iwindowspty/>).
pub(crate) fn loses_wraps() -> bool {
    build().is_some_and(|build| build < 21_376)
}

/// Keys for the pager `less` (`git log`, `git diff`, `man`). A program can ask for another
/// form of the arrow keys. Windows 10 always delivers the usual form and drops the other, and
/// `less` knows only the one it asked for. These variables tell it the usual one
/// (`LESS_TERMCAP_` and the name of the capability). Home and End stay without effect there,
/// the keys `g` and `G` do the same.
pub(crate) fn pager_keys() -> &'static [(&'static str, &'static str)] {
    const KEYS: [(&str, &str); 4] = [
        ("LESS_TERMCAP_ku", "\x1b[A"),
        ("LESS_TERMCAP_kd", "\x1b[B"),
        ("LESS_TERMCAP_kr", "\x1b[C"),
        ("LESS_TERMCAP_kl", "\x1b[D"),
    ];
    // Windows 11 was not tried. Its console is newer, so nothing is changed there.
    if build().is_some_and(|build| build < 22_000) { &KEYS } else { &[] }
}
