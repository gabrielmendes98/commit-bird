//! This guard runs before any store opens (including background migrations).
use crate::ui::kit;
use gpui_kit::*;
use std::path::Path;

const FORMAT: &str = "1";
const UNREADABLE: &str = "The profile version could not be verified. Check folder access or restore a complete compatible backup. Your data was left untouched.";
const NEWER: &str = "This profile needs a different version of Commit Bird. Install the matching app or restore a compatible backup. Your data was left untouched.";

pub fn check(data: &Path) -> Result<(), &'static str> {
    let marker = data.join("profile-format");
    match std::fs::read_to_string(&marker) {
        Ok(value) if value == FORMAT => Ok(()),
        Ok(_) => Err(NEWER),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            // Legacy profiles have the same v1 layout. Never replace an existing marker.
            commit_bird_core::paths::create_private_dir(data).map_err(|_| UNREADABLE)?;
            if marker.is_symlink() {
                return Err(UNREADABLE);
            }
            commit_bird_core::paths::write_file_atomic(&marker, FORMAT.as_bytes())
                .map_err(|_| UNREADABLE)
        }
        Err(_) => Err(UNREADABLE),
    }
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
