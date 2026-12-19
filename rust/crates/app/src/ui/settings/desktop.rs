//! Desktop appearance, overlay display and startup preferences.
use gpui_kit::*;

use crate::theme::{self as t, Appearance};
use crate::ui::kit;
use crate::ui::workspace::WorkspaceView;

/// Miniatures show the three palettes without applying unsaved settings.
fn themes(view: &WorkspaceView) -> Div {
    let choices = [
        (Appearance::White, "White", "themeWhite"),
        (Appearance::Original, "Original", "themeOriginal"),
        (Appearance::Dark, "Dark", "themeDark"),
    ];
    let options = choices.into_iter().map(|(mode, label, id)| {
        let chosen = view.settings.appearance == mode;
        let weak = view.view.clone();
        let pick = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            let _ = weak.update(cx, |view, cx| {
                view.settings.appearance = mode;
                cx.notify();
            });
        };
        let bar = |width: f32| div().w(px(width)).h(px(5.)).rounded_full().bg(t::brand_for(mode)).opacity(0.38);
        let preview = div()
            .id(SharedString::from(format!("{id}-preview")))
            .h(px(82.)).flex().items_center().bg(t::page_for(mode)).rounded(t::RADIUS_8).overflow_hidden()
            .cursor_pointer().on_click(pick.clone())
            .child(div().w(px(52.)).h_full().flex().items_center().justify_center().bg(t::chrome_for(mode))
                .child(img(crate::assets::preview(mode)).size(px(32.))))
            .child(div().pl(px(14.)).flex().flex_col().gap(px(7.))
                .child(bar(73.)).child(bar(54.))
                .child(div().mt(px(4.)).w(px(42.)).h(px(12.)).rounded(t::RADIUS_4).bg(t::brand_for(mode))));
        div().flex_1().min_w_0().flex().flex_col().gap(px(4.)).p(px(4.))
            .border_1().border_color(if chosen { t::brand() } else { t::border() }).rounded(t::RADIUS_12)
            .child(preview)
            .child(kit::radio_row(id, chosen, label).probe(id).on_pick(pick))
    });
    div().w_full().flex().gap(px(12.)).children(options)
}

pub(super) fn section(view: &WorkspaceView) -> Div {
    let f = &view.settings;
    super::rows()
        .child(kit::section_title("Theme").mb(px(12.)))
        .child(themes(view))
        .child(kit::help("Applies to the workspace, overlay, terminal and Kite icon when you save.").mt(px(8.)).mb(px(18.)))
        .child(kit::settings_row("Overlay display", "The screen the floating overlay opens on.").control(kit::select(&f.display)).width(super::CONTROL))
        .child(
            kit::settings_row("Open at login", "Starts Meeting Copilot when you sign in to Windows.")
                .control(kit::switch("auto-launch", f.auto_launch).probe("autoLaunch").on_change(view.edit(|f, on| f.auto_launch = on)))
                .last(),
        )
}
