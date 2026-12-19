//! "Desktop": where the overlay opens, and whether the app starts with Windows.
use gpui_kit::*;

use crate::ui::kit;
use crate::ui::workspace::WorkspaceView;

pub(super) fn section(view: &WorkspaceView) -> Div {
    let f = &view.settings;
    super::rows()
        .child(kit::settings_row("Overlay display", "The screen the floating overlay opens on.").control(kit::select(&f.display)).width(super::CONTROL))
        .child(
            kit::settings_row("Open at login", "Starts Meeting Copilot when you sign in to Windows.")
                .control(kit::switch("auto-launch", f.auto_launch).probe("autoLaunch").on_change(view.edit(|f, on| f.auto_launch = on)))
                .last(),
        )
}
