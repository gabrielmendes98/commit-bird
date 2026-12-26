//! Desktop appearance, overlay display and startup preferences.
use gpui_kit::*;

use crate::theme::{self as t, Appearance};
use crate::ui::kit;
use crate::ui::workspace::WorkspaceView;

/// A small workspace with a rail, active page, messages and composer. Use
/// the preview palette throughout, independently of the running theme.
fn miniature(mode: Appearance) -> Div {
    let accent = t::brand_for(mode);
    let rail = t::chrome_for(mode);
    let bar = |width: f32, opacity: f32| div().w(px(width)).max_w_full().h(px(4.)).rounded_full().bg(t::with_alpha(accent, opacity));
    let message = |width| div().flex().items_start().gap(px(6.))
        .child(div().flex_none().size(px(10.)).rounded_full().bg(t::wash_border(accent)))
        .child(div().min_w_0().flex().flex_col().gap(px(4.)).child(bar(width, 0.56)).child(bar(width * 0.65, 0.22)));
    div().h(px(100.)).w_full().flex().bg(t::page_for(mode))
        .child(div().flex_none().w(px(44.)).bg(rail).flex().flex_col().items_center().pt(px(10.)).gap(px(9.))
            .child(img(crate::assets::preview(mode)).size(px(26.)))
            .child(bar(26., 0.86)).child(bar(26., 0.25)).child(bar(26., 0.25)))
        .child(div().min_w_0().flex_1().p(px(12.)).flex().flex_col().justify_between()
            .child(message(48.)).child(message(64.))
            .child(div().h(px(17.)).rounded(t::RADIUS_4).bg(rail).flex().justify_end().items_center().pr(px(4.))
                .child(div().size(px(10.)).rounded(px(3.)).bg(accent))))
}

/// Miniatures show the three choices without applying unsaved settings.
fn themes(view: &WorkspaceView, system: Appearance) -> Div {
    let choices = [
        (Appearance::White, "Light", "themeLight"),
        (Appearance::Dark, "Dark", "themeDark"),
        (Appearance::Auto, "Auto", "themeAuto"),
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
        let preview = div()
            .id(SharedString::from(format!("{id}-preview")))
            .rounded(t::RADIUS_8).overflow_hidden()
            .cursor_pointer().on_click(pick.clone())
            .child(miniature(if mode == Appearance::Auto { system } else { mode }));
        div().flex_1().min_w_0().flex().flex_col().gap(px(4.)).p(px(4.))
            .border_1().border_color(if chosen { t::brand() } else { t::border() }).rounded(t::RADIUS_12)
            .bg(if chosen { t::wash(t::brand()) } else { t::panel() })
            .child(preview)
            .child(kit::radio_row(id, chosen, label).probe(id).on_pick(pick))
    });
    div().w_full().flex().gap(px(12.)).children(options)
}

pub(super) fn appearance(view: &WorkspaceView, cx: &App) -> Div {
    let system = crate::system_palette(cx);
    super::rows()
        .child(kit::section_title("Theme").mb(px(12.)))
        .child(themes(view, system))
        .child(kit::help(if system == Appearance::White { "Auto follows your system (currently Light). Save to apply across all windows." } else { "Auto follows your system (currently Dark). Save to apply across all windows." }).mt(px(8.)).mb(px(18.)))
}

pub(super) fn section(view: &WorkspaceView) -> Div {
    let f = &view.settings;
    super::rows()
        .child(kit::settings_row("Overlay display", "The screen the floating overlay opens on.").control(kit::select(&f.display)).width(super::CONTROL))
        .child(
            kit::settings_row("Open at login", "Starts Commit Bird when you sign in.")
                .control(kit::switch("auto-launch", f.auto_launch).probe("autoLaunch").on_change(view.edit(|f, on| f.auto_launch = on)))
                .last(),
        )
}
