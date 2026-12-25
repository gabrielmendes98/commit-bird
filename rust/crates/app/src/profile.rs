//! This guard runs before any store opens (including background migrations).
use crate::ui::kit;
use gpui_kit::*;
use std::path::Path;

const FORMAT: &str = "1";
const UNREADABLE: &str = "The profile version could not be verified. Check folder access or restore a complete compatible backup. Your data was left untouched.";
const NEWER: &str = "This profile needs a different version of Commit Bird. Install the matching app or restore a compatible backup. Your data was left untouched.";

/// Account folders and marker files must belong to this profile. A dangling
/// link is different from an absent file, even when reading both gives NotFound.
fn entry(path: &Path) -> Result<Option<std::fs::Metadata>, &'static str> {
    match path.symlink_metadata() {
        Ok(info) => {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if info.file_attributes() & 0x400 != 0 {
                    return Err(UNREADABLE); // Reparse points include directory junctions.
                }
            }
            if info.is_symlink() {
                return Err(UNREADABLE);
            }
            Ok(Some(info))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(UNREADABLE),
    }
}

pub(crate) fn directory_present(path: &Path) -> Result<bool, &'static str> {
    match entry(path)? {
        None => Ok(false),
        Some(info) if info.is_dir() => Ok(true),
        _ => Err(UNREADABLE),
    }
}

pub(crate) fn read_marker(path: &Path) -> Result<Option<Vec<u8>>, &'static str> {
    let Some(info) = entry(path)? else {
        return Ok(None);
    };
    if !info.is_file() || info.len() > 4096 {
        return Err(UNREADABLE);
    }
    std::fs::read(path).map(Some).map_err(|_| UNREADABLE)
}

/// Publish a complete marker without replacing a concurrently created version or owner.
pub(crate) fn create_marker(path: &Path, value: &[u8]) -> Result<bool, &'static str> {
    use std::io::Write;
    let parent = path.parent().ok_or(UNREADABLE)?;
    commit_bird_core::paths::create_private_dir(parent).map_err(|_| UNREADABLE)?;
    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|_| UNREADABLE)?;
    file.write_all(value)
        .and_then(|_| file.as_file().sync_all())
        .map_err(|_| UNREADABLE)?;
    match file.persist_noclobber(path) {
        Ok(_) => Ok(true),
        Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        Err(_) => Err(UNREADABLE),
    }
}

/// A missing marker means a compatible legacy profile. Sign-in uses this
/// read-only check before it changes the saved login.
pub(crate) fn version_present(data: &Path) -> Result<bool, &'static str> {
    match read_marker(&data.join("profile-format"))? {
        Some(value) if value == FORMAT.as_bytes() => Ok(true),
        Some(_) => Err(NEWER),
        None => Ok(false),
    }
}

pub fn check(data: &Path) -> Result<(), &'static str> {
    if version_present(data)? || create_marker(&data.join("profile-format"), FORMAT.as_bytes())? {
        return Ok(());
    }
    // Another launch got there first. Confirm the actual version before opening any store.
    version_present(data)?.then_some(()).ok_or(UNREADABLE)
}

struct ErrorWindow(&'static str);
impl Render for ErrorWindow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .p(px(28.))
            .bg(crate::theme::page())
            .flex()
            .flex_col()
            .gap(px(18.))
            .child(
                div()
                    .text_color(crate::theme::strong())
                    .child("Can’t open this profile"),
            )
            .child(kit::help(self.0))
            .child(
                kit::button("quit", "Quit")
                    .primary()
                    .on_click(|_, _, cx| cx.quit()),
            )
    }
}

pub fn show_error(reason: &'static str, cx: &mut App) {
    eprintln!("{reason}");
    cx.on_window_closed(|cx, _| cx.quit()).detach();
    if cx
        .open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(500.), px(270.)),
                    cx,
                ))),
                ..Default::default()
            },
            |_, cx| cx.new(|_| ErrorWindow(reason)),
        )
        .is_err()
    {
        cx.quit();
    }
}

#[core::prelude::v1::test]
fn legacy_profile_and_newer_data_are_preserved() {
    let dir = tempfile::tempdir().unwrap();
    let history = dir.path().join("history");
    std::fs::write(&history, "existing meeting").unwrap();
    check(dir.path()).unwrap();
    check(dir.path()).unwrap();
    for invalid in ["2", "", "broken"] {
        let marker = dir.path().join("profile-format");
        std::fs::write(&marker, invalid).unwrap();
        assert_eq!(check(dir.path()), Err(NEWER));
        assert_eq!(std::fs::read_to_string(marker).unwrap(), invalid);
        assert_eq!(
            std::fs::read_to_string(&history).unwrap(),
            "existing meeting"
        );
    }
}

#[core::prelude::v1::test]
fn the_first_marker_wins_even_when_two_launches_saw_a_legacy_profile() {
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("profile-format");
    assert_eq!(version_present(dir.path()), Ok(false));
    assert!(!marker.exists());
    assert_eq!(create_marker(&marker, b"2"), Ok(true));
    assert_eq!(create_marker(&marker, b"1"), Ok(false));
    assert_eq!(check(dir.path()), Err(NEWER));
    assert_eq!(std::fs::read(&marker).unwrap(), b"2");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[cfg(unix)]
#[core::prelude::v1::test]
fn redirected_and_dangling_markers_are_never_treated_as_legacy_data() {
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("profile-format");
    let other = dir.path().join("external");
    std::os::unix::fs::symlink(&other, &marker).unwrap();
    assert_eq!(check(dir.path()), Err(UNREADABLE));
    assert!(!other.exists());
    std::fs::write(&other, b"1").unwrap();
    assert_eq!(check(dir.path()), Err(UNREADABLE));
    assert!(marker.is_symlink());
}
