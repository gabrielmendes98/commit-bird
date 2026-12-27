//! A view over the whole window, under the title bar: Settings. Rail, sidebar and header are not
//! drawn behind it, so the keyboard does not wander into them.
use gpui_kit::*;

use super::{foot, places, titlebar};
use crate::model::AppState;
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::probe::{Part, rendered};
use crate::ui::workspace::WorkspaceView;

/// `foot`: the room at the bottom that the messages of the app leave free.
pub fn full_window(view: &WorkspaceView, state: &AppState, body: impl IntoElement, foot: Pixels, window: &Window) -> Div {
    rendered(Part::Shell);
    div()
        .size_full()
        .relative()
        .flex()
        .flex_col()
        .bg(t::chrome())
        .text_color(t::text())
        .font_family(t::FONT)
        .type_label()
        .child(if window.is_fullscreen() {
            if state.access.locked() { div() } else { crate::ui::desktop::controls(view, state, window) }
        } else {
            titlebar::titlebar(view, state, places::place_of(view, state), window)
        })
        .children(super::call_prompt(view, state))
        .child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .border_t_1()
                .border_color(t::divider())
                .child(body)
                .children(super::toast(view, state, false).map(|toast| deferred(toast.bottom(px(16.) + foot)))),
        )
}

/// The session panel on its own, while a session is open: what runs, Pause and End.
pub fn session_box(view: &WorkspaceView, state: &AppState) -> Option<Div> {
    let parts: Vec<Div> = super::room::panel(view, state).into_iter().chain(state.session_open().then(|| foot::session(view, state))).collect();
    (!parts.is_empty()).then(|| div().w_full().rounded(t::RADIUS_8).bg(t::panel()).border_1().border_color(t::border_panel()).children(parts))
}
