//! "Meeting and overlay": how the reply panel looks, Meeting focus, and the folders of the Board.
use gpui_kit::*;

use crate::ui::kit;
use crate::ui::projects;
use crate::ui::workspace::WorkspaceView;

pub(super) fn section(view: &WorkspaceView, cx: &Context<WorkspaceView>) -> Div {
    let f = &view.settings;
    div()
        .child(
            super::fields().mb(px(40.)).child(kit::text_field(&f.opacity).label("Default opacity of the reply panel (%)").help(
                "30% is more transparent; 100% is fully opaque. Applies when saved, on startup, and when resetting the overlay. Keyboard shortcuts can still adjust it temporarily.",
            )),
        )
        .child(projects::settings_section(&f.workbench, cx))
}
