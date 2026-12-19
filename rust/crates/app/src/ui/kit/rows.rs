//! Rows: navigation, lists, tables and settings.
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{Click, Look, Tip, focus_of, icon, probed, ring, rings, states, with_tip};
use crate::theme::{self as t, TypeStyles as _};

/// A row of a list or of the sidebar: 32 high, icon, words, something at the right.
/// Rows lie in a column with `gap(t::ROW_GAP)`.
///
/// `kit::row("nav-board", "Board").icon(icons::BOARD).selected(here).badge(3).on_press(go)`
pub fn row(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Row {
    Row {
        id: id.into(),
        label: label.into(),
        leading: None,
        icon: None,
        line: None,
        trailing: vec![],
        tools: None,
        selected: false,
        unread: false,
        danger: false,
        disabled: false,
        compact: false,
        clear: false,
        look: Look::Rest,
        tip: None,
        probe: None,
        press: None,
        click: None,
    }
}

#[derive(IntoElement)]
pub struct Row {
    id: ElementId,
    label: SharedString,
    leading: Option<AnyElement>,
    icon: Option<IconName>,
    line: Option<SharedString>,
    trailing: Vec<AnyElement>,
    tools: Option<AnyElement>,
    selected: bool,
    unread: bool,
    danger: bool,
    disabled: bool,
    compact: bool,
    clear: bool,
    look: Look,
    tip: Option<Tip>,
    probe: Option<String>,
    press: Option<std::rc::Rc<dyn Fn(&mut Window, &mut App)>>,
    click: Option<Click>,
}

impl Row {
    /// The name is brighter than in the sidebar: the list is what the person reads.
    pub fn clear(mut self) -> Self {
        self.clear = true;
        self
    }
    pub fn icon(mut self, name: IconName) -> Self {
        self.icon = Some(name);
        self
    }
    /// A picture or dot in place of the icon.
    pub fn leading(mut self, el: impl IntoElement) -> Self {
        self.leading = Some(el.into_any_element());
        self
    }
    /// A second, muted line. The row is then 42 high, like people.
    pub fn line(mut self, text: impl Into<SharedString>) -> Self {
        self.line = Some(text.into());
        self
    }
    /// Something at the right end: a time, a tag, a count.
    pub fn trailing(mut self, el: impl IntoElement) -> Self {
        self.trailing.push(el.into_any_element());
        self
    }
    /// A red count at the right end, when there is something to count.
    pub fn badge(self, count: usize) -> Self {
        if count == 0 { self } else { self.trailing(super::badge(count)) }
    }
    /// A quiet count at the right end, when there is something to count.
    pub fn count(self, count: usize) -> Self {
        if count == 0 { self } else { self.trailing(super::count(count)) }
    }
    /// Buttons that show at the right end while the pointer is on the row.
    pub fn tools(mut self, el: impl IntoElement) -> Self {
        self.tools = Some(el.into_any_element());
        self
    }
    /// The place that is shown.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
    /// Something new in there.
    pub fn unread(mut self, unread: bool) -> Self {
        self.unread = unread;
        self
    }
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    pub fn tip(mut self, tip: impl Into<Tip>) -> Self {
        self.tip = Some(tip.into());
        self
    }
    pub fn look(mut self, look: Look) -> Self {
        self.look = look;
        self
    }
    pub fn probe(mut self, name: impl Into<String>) -> Self {
        self.probe = Some(name.into());
        self
    }
    /// For a long list, like files: 30 high, with an icon of 16.
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }
    /// Acts as the button goes down, and with Enter or Space: for moving between places.
    pub fn on_press(mut self, press: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.press = Some(std::rc::Rc::new(press));
        self
    }
    /// Acts when the button comes up, like a button.
    pub fn on_click(mut self, click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.click = Some(Box::new(click));
        self
    }
}

impl RenderOnce for Row {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let acts = !self.disabled && (self.press.is_some() || self.click.is_some() || self.look != Look::Rest);
        let focus = focus_of(&self.id, window, cx);
        let ringed = acts && rings(&focus, self.look, window);
        let bright = self.selected || self.unread;
        let tall = self.line.is_some();
        let group: SharedString = format!("row-{}", self.id).into();
        let el = div()
            .id(self.id.clone())
            .group(group.clone())
            .relative()
            .flex_none()
            .w_full()
            .h(if tall { t::PEOPLE_ROW } else if self.compact { px(30.) } else { t::ROW })
            .px(px(8.))
            .flex()
            .items_center()
            .gap(if tall { px(12.) } else { px(8.) })
            .rounded(t::RADIUS_8)
            .type_label()
            .font_weight(if self.unread { t::WEIGHT_ATTENTION } else { t::WEIGHT_ROW })
            .text_color(if self.danger { t::red_text() } else if bright { t::strong() } else if self.clear { t::listed_name() } else { t::muted() })
            .when(self.selected, |d| d.bg(t::mention()).child(
                div().absolute().left_0().top(px(7.)).bottom(px(7.)).w(px(3.)).rounded_full().bg(t::brand()),
            ))
            .when(self.disabled, |d| d.opacity(0.5));
        let (hover, pressed): (fn(StyleRefinement) -> StyleRefinement, fn(StyleRefinement) -> StyleRefinement) = match (self.danger, self.selected) {
            (true, _) => (|s| s.bg(t::wash(t::red_text())), |s| s.bg(t::wash_border(t::red()))),
            (_, true) => (|s| s.bg(t::mention()), |s| s.bg(t::selected())),
            _ => (|s| s.bg(t::hover()).text_color(t::text()), |s| s.bg(t::hover_strong()).text_color(t::strong())),
        };
        let mut el = states(el, acts, self.look, hover, pressed)
            .when_some(self.icon, |d, name| d.child(icon(name, if self.compact { 16. } else { 20. }).flex_none()
                .when(self.selected && !self.danger, |i| i.text_color(t::brand()))))
            .children(self.leading)
            .child(match self.line {
                // The letters of a channel name: capitals of 11.
                None => div().flex_1().min_w_0().cut().in_middle().text_size(px(16.)).line_height(px(20.)).child(self.label),
                Some(line) => div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(div().cut().font_weight(if self.unread { t::WEIGHT_ATTENTION } else { t::WEIGHT_ROW }).text_color(if bright { t::strong() } else { t::text() }).child(self.label))
                    .child(div().cut().type_small().text_color(t::muted()).child(line)),
            })
            .children(self.trailing)
            .when_some(self.tools, |d, tools| d.child(div().flex_none().invisible().group_hover(group, |s| s.visible()).child(tools)))
            .when(ringed, |d| d.child(ring(t::RADIUS_8, true)));
        if acts {
            el = el.track_focus(&focus);
            if let Some(press) = self.press {
                let by_key = press.clone();
                el = el.on_mouse_down(MouseButton::Left, move |_, window, cx| press(window, cx)).on_click(move |event, window, cx| {
                    if matches!(event, ClickEvent::Keyboard(_)) {
                        by_key(window, cx);
                    }
                });
            } else if let Some(click) = self.click {
                el = el.on_click(click);
            }
        }
        if let Some(tip) = self.tip {
            el = with_tip(el, self.id, tip);
        }
        probed(el, self.probe)
    }
}

/// A group of settings: `kit::settings_card().child(kit::settings_heading("Desktop", None)).child(..)`
pub fn settings_card() -> Div {
    super::card().mb(px(16.))
}

/// The title of a group, with one sentence below it.
pub fn settings_heading(title: impl Into<SharedString>, sentence: Option<&str>) -> Div {
    div().mb(px(16.)).flex().flex_col().gap(px(4.)).child(super::section_title(title)).children(sentence.map(|text| super::help(text.to_string())))
}

/// A row of settings: what it is at the left, its control at the right, a line under it.
///
/// `kit::settings_row("Open at login", "Starts in the tray.").control(kit::switch("login", on))`
pub fn settings_row(title: impl Into<SharedString>, help: impl Into<SharedString>) -> SettingsRow {
    SettingsRow { title: title.into(), help: Some(help.into()).filter(|s: &SharedString| !s.is_empty()), note: None, control: None, width: None, last: false, compact: false }
}

#[derive(IntoElement)]
pub struct SettingsRow {
    title: SharedString,
    help: Option<SharedString>,
    note: Option<AnyElement>,
    control: Option<AnyElement>,
    width: Option<f32>,
    last: bool,
    compact: bool,
}

impl SettingsRow {
    pub fn control(mut self, control: impl IntoElement) -> Self {
        self.control = Some(control.into_any_element());
        self
    }
    /// How wide the control is, for fields and selects. Switches and buttons need none.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }
    /// Something under the help text: an error, a link, a tag.
    pub fn note(mut self, el: impl IntoElement) -> Self {
        self.note = Some(el.into_any_element());
        self
    }
    /// 56 high, for a few choices beside other things on a page.
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }
    /// The last one of its section has no line under it.
    pub fn last(mut self) -> Self {
        self.last = true;
        self
    }
}

impl RenderOnce for SettingsRow {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let width = self.width;
        div()
            .w_full()
            .py(px(if self.compact { 8. } else { 16. }))
            .flex()
            .items_center()
            .gap(px(24.))
            .when(!self.last, |d| d.border_b_1().border_color(t::divider()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(if self.compact { 2. } else { 4. }))
                    .child(div().text_size(px(16.)).line_height(px(20.)).font_weight(t::WEIGHT_NAME).text_color(t::text()).child(self.title))
                    .when_some(self.help, |d, text| d.child(super::help(text)))
                    .children(self.note),
            )
            .when_some(self.control, |d, control| d.child(div().flex_none().flex().justify_end().when_some(width, |d, w| d.w(px(w))).child(control)))
    }
}

/// The names above a table. Use the same widths as in its rows (`None` takes what is left).
///
/// `kit::table_head(&[("Name", None), ("Role", Some(120.)), ("", Some(80.))])`
pub fn table_head(columns: &[(&'static str, Option<f32>)]) -> Div {
    div()
        .w_full()
        .h(px(40.))
        .px(px(8.))
        .flex()
        .items_center()
        .gap(px(16.))
        .border_b_1()
        .border_color(t::divider())
        .type_small()
        .text_color(t::muted())
        .children(columns.iter().map(|(name, width)| cell(*width).child(*name)))
}

/// A row of a table, 61 high with its line. Fill it with [`cell`]s.
///
/// `kit::table_row("bob").child(kit::cell(None).child(..)).child(kit::cell(Some(120.)).child(..))`
pub fn table_row(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .relative()
        .w_full()
        .h(t::TABLE_ROW)
        .px(px(8.))
        .flex()
        .items_center()
        .gap(px(16.))
        .border_b_1()
        .border_color(t::divider())
        .type_label()
        .text_color(t::text())
        .hover(|s| s.bg(t::hover()))
}

/// A cell of a table: a fixed width, or what is left.
pub fn cell(width: Option<f32>) -> Div {
    match width {
        Some(width) => div().flex_none().w(px(width)).overflow_hidden(),
        None => div().flex_1().min_w_0().overflow_hidden(),
    }
}
