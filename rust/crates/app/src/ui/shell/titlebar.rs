//! The title bar: our mark and the name of the place in the middle, the buttons of the window at
//! the right. The rest of it moves the window.
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::Place;
use crate::model::AppState;
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::kit::{self, icons};
use crate::ui::probe::probe;

const CAPTION_WIDTH: f32 = 46.;

pub(super) fn titlebar(view: &crate::ui::workspace::WorkspaceView, state: &AppState, place: Place, window: &Window) -> Div {
    let name: SharedString = match place {
        Place::Home => commit_bird_platform::APP_NAME.into(),
        Place::Workspace => {
            let w = &state.workbench;
            let project = if state.page == crate::model::Page::Projects {
                crate::ui::projects::selected(view, w)
            } else if state.page == crate::model::Page::Code {
                w.code.current_folder().map(|folder| folder.project.clone())
            } else { None };
            match project.as_deref().and_then(|id| w.project(id)) {
                Some(p) => format!("{} · {}", state.page.title(), p.name).into(),
                None => format!("{} · {}", commit_bird_platform::APP_NAME, state.page.title()).into(),
            }
        },
    };
    div()
        .relative()
        .flex_none()
        .w_full()
        .h(t::TITLE_BAR)
        .flex()
        .items_center()
        .justify_center()
        .gap(px(8.))
        // Room for the buttons of the window, the same on both sides: the name stays centred.
        .px(px(if cfg!(target_os = "macos") { 274. } else { 194. }))
        // Windows uses the first matching GPUI control area. A draggable
        // parent would intercept all three caption buttons as HTCAPTION.
        .child(
            div()
                .absolute()
                .left(px(if cfg!(target_os = "macos") { 274. } else { 194. }))
                .top_0()
                .bottom_0()
                .right(px(3. * CAPTION_WIDTH))
            .window_control_area(WindowControlArea::Drag))
        .child(probe("titleBar"))
        .when(!state.access.locked(), |bar| bar.child(div().absolute().top(px(2.)).left(px(if cfg!(target_os = "macos") { 88. } else { 8. })).child(crate::ui::desktop::controls(view, state, window))))
        .child(img(crate::assets::app_mark(false, window.scale_factor())).flex_none().size(px(18.)))
        .child(div().min_w_0().cut().in_middle().type_label().font_weight(t::WEIGHT_NAME).text_color(t::text()).child(name))
        // Over the scrim of a dialog as well: the window can always be closed.
        .when(!cfg!(target_os = "macos"), |bar| bar.child(div().absolute().top_0().right_0().child(deferred(captions(window)).with_priority(2))))
}

fn captions(window: &Window) -> Div {
    let restore = window.is_maximized();
    div()
        .flex()
        .child(caption("window-min", icons::WINDOW_MIN, WindowControlArea::Min))
        .child(caption("window-max", if restore { icons::WINDOW_RESTORE } else { icons::WINDOW_MAX }, WindowControlArea::Max))
        .child(caption("window-close", icons::WINDOW_CLOSE, WindowControlArea::Close))
}

fn caption(id: &'static str, name: IconName, area: WindowControlArea) -> Stateful<Div> {
    let close = id == "window-close";
    div()
        .id(id)
        .relative()
        .child(probe(id))
        .w(px(CAPTION_WIDTH))
        .h(t::TITLE_BAR)
        .flex()
        .items_center()
        .justify_center()
        .text_color(t::help())
        .window_control_area(area)
        .map(|d| if close { d.hover(|s| s.bg(t::close_hover()).text_color(t::on_fill())) } else { d.hover(|s| s.bg(t::hover()).text_color(t::strong())) })
        .child(kit::icon(name, 16.))
}
