//! Parts of a conversation beside the message itself: more words of the same person, fields
//! without a frame, and the plate under a button that floats over a list.
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{Click, Look, field_box, floating, focus_of, probed, ring, rings, states};
use crate::theme::{self as t, TypeStyles as _};

/// The widest a spoken paragraph gets: longer lines are hard to read back.
const SPOKEN: Pixels = px(760.);

/// A paragraph of speech. `kit::message("heard", "Meeting audio").body(kit::spoken(words))`
pub fn spoken(words: impl Into<SharedString>) -> Div {
    div().max_w(SPOKEN).child(words.into())
}

/// More of what the same person said: under the words of the message before, without picture and
/// name. The time, when there is one, is in the left margin.
///
/// `kit::message_more("heard-3", Some(time)).child(kit::spoken(words))`
pub fn message_more(id: impl Into<ElementId>, time: Option<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .relative()
        .w_full()
        .pl(px(72.))
        .pr(px(48.))
        .py(px(2.))
        .type_body()
        .text_color(t::text())
        .hover(|s| s.bg(t::message_hover()))
        .when_some(time, |d, time| d.child(div().absolute().left_0().top(px(5.)).w(px(64.)).flex().justify_end().child(super::small(time).text_color(t::muted()))))
}

/// The picture of a message when it is neither a person nor an icon: a circle of 40 around it.
pub fn picture_of(content: impl IntoElement) -> Div {
    div().size(px(40.)).rounded_full().flex().items_center().justify_center().bg(t::secondary_raised()).child(content)
}

/// The icon of a card, on a square of 40: what kind of thing it is. `kit::icon_tile(icons::FILE)`
pub fn icon_tile(name: IconName) -> Div {
    div().flex_none().size(px(40.)).flex().items_center().justify_center().rounded(t::RADIUS_8).bg(t::hover()).child(super::icon(name, 20.).text_color(t::help()))
}

/// A field for a few lines without a frame, for [`super::composer`]. It grows with its words, as
/// far as its state was made to with `auto_grow`.
pub fn bare_area(input: &Entity<TextareaState>) -> Textarea {
    Textarea::new(input).appearance(false).bordered(false).p(px(0.)).text_size(px(16.)).text_color(t::text())
}

/// One line without a frame, in the size of a title: the name of what is open, to change in place.
pub fn bare_title(input: &Entity<InputState>) -> Input {
    Input::new(input).appearance(false).bordered(false).p(px(0.)).text_size(px(24.)).font_weight(t::WEIGHT_NAME).text_color(t::strong())
}

/// What lies under a control that floats over a list, so that the words behind it do not shine
/// through.
pub fn floating_panel() -> Div {
    div().rounded(t::RADIUS_8).bg(t::toast()).shadow(floating())
}

/// One line without a frame, for [`super::composer`].
pub fn bare_field(input: &Entity<InputState>) -> Input {
    Input::new(input).appearance(false).bordered(false).p(px(0.)).text_size(px(16.)).text_color(t::text())
}

/// The same with a name for what is written there, as long as nothing is: the name can change with
/// what the field is for. `kit::named_field(&self.question, "Ask these 9 meetings", cx)`
pub fn named_field(input: &Entity<InputState>, name: impl Into<SharedString>, cx: &App) -> Div {
    let empty = input.read(cx).value().is_empty();
    let name = div().absolute().top_0().left_0().size_full().flex().items_center().child(div().cut().type_body().text_color(t::placeholder()).child(name.into()));
    div().relative().w_full().when(empty, |d| d.child(name)).child(bare_field(input))
}

/// Several lines that grow with what is written, from the rows its state was made with:
/// `TextareaState::auto_grow(4, 20)` is 96 high at first.
///
/// `kit::labelled("Your notes", kit::grow_area(&self.notes, "notes", window, cx))`
pub fn grow_area(input: &Entity<TextareaState>, name: impl Into<String>, window: &Window, cx: &App) -> Div {
    let focused = input.read(cx).focus_handle(cx).is_focused(window);
    // The component pads its own text by 10 and 8.
    field_box(focused, false, false)
        .px(px(2.))
        .line_height(px(20.))
        .child(Textarea::new(input).appearance(false).bordered(false).p(px(0.)).text_size(px(14.)).text_color(t::text()))
        .child(crate::ui::probe::probe(name))
}

/// A line of the app between the header and the page. Its words start where the title of the page
/// starts and its buttons end where the tools of the header end.
///
/// `kit::header_line(icons::FOCUS, None, "Meeting focus is on.").child(button)`
pub fn header_line(sign: IconName, tone: Option<super::Tone>, title: impl Into<SharedString>, text: impl Into<SharedString>) -> Div {
    let (title, text) = (title.into(), text.into());
    let ink = tone.map_or(t::help(), |tone| tone.ink());
    div()
        .flex_none()
        .w_full()
        .min_h(px(48.))
        .pl(t::PAGE_PAD)
        .pr(t::FLOAT)
        .py(px(7.))
        .flex()
        .items_center()
        .gap(px(8.))
        .border_b_1()
        .border_color(t::divider())
        .bg(tone.map_or(t::panel(), |tone| t::wash(tone.accent())))
        .child(super::icon(sign, 20.).flex_none().text_color(ink))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .type_label()
                .text_color(t::text())
                .when(!title.is_empty(), |d| d.child(div().font_weight(t::WEIGHT_NAME).text_color(t::strong()).child(title)))
                .child(text),
        )
}

/// What scrolls above the bar at the foot of a page gets lighter before it ends, so that the bar
/// cuts no line in half. The first child of the foot, which must be `relative()`.
pub fn foot_fade() -> Div {
    const HEIGHT: Pixels = px(24.);
    let page = t::page();
    // Beside the scrollbar, and over the gap between the page and the bar.
    div().absolute().top(-HEIGHT).h(HEIGHT).left(-t::FLOAT).right(px(12.) - t::FLOAT).bg(linear_gradient(180., linear_color_stop(Rgba { a: 0., ..page }, 0.), linear_color_stop(page, 0.6)))
}

/// What a page says while something is dragged over it that it takes.
pub fn drop_note(sign: IconName, title: impl Into<SharedString>, line: impl Into<SharedString>) -> Div {
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .rounded(t::RADIUS_8)
        .bg(t::toast())
        .border_1()
        .border_dashed()
        .border_color(t::brand())
        .child(super::icon(sign, 32.).text_color(t::strong()))
        .child(div().type_title().text_color(t::strong()).child(title.into()))
        .child(super::help(line))
}

/// A file in a list, 52 high: what kind it is, its name, a line about it, and what can be done.
/// The tools are quiet until the pointer is on the row or the keyboard is on one of them.
///
/// `kit::file_row("file-3", icons::FILE, "plan.pdf").line("PDF, 243 KB").tool("remove-3", remove)`
pub fn file_row(id: impl Into<ElementId>, sign: IconName, name: impl Into<SharedString>) -> FileRow {
    FileRow { id: id.into(), sign, name: name.into(), line: None, error: None, working: false, tool: None, tip: None }
}

#[derive(IntoElement)]
pub struct FileRow {
    id: ElementId,
    sign: IconName,
    name: SharedString,
    line: Option<SharedString>,
    error: Option<SharedString>,
    working: bool,
    tool: Option<(ElementId, AnyElement)>,
    tip: Option<super::Tip>,
}

impl FileRow {
    pub fn line(mut self, text: impl Into<SharedString>) -> Self {
        self.line = Some(text.into());
        self
    }
    /// Why it is not used, in place of the line.
    pub fn error(mut self, text: Option<impl Into<SharedString>>) -> Self {
        self.error = text.map(Into::into);
        self
    }
    /// Something is done with it now.
    pub fn working(mut self, working: bool) -> Self {
        self.working = working;
        self
    }
    /// An icon button at the right end, with its id.
    pub fn tool(mut self, id: impl Into<ElementId>, button: impl IntoElement) -> Self {
        self.tool = Some((id.into(), button.into_any_element()));
        self
    }
    pub fn tip(mut self, tip: impl Into<super::Tip>) -> Self {
        self.tip = Some(tip.into());
        self
    }
}

impl RenderOnce for FileRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let group: SharedString = format!("file-{}", self.id).into();
        let wrong = self.error.is_some();
        let sign = if self.working { super::spinner(20.).into_any_element() } else { super::icon(self.sign, 20.).text_color(if wrong { t::red_text() } else { t::help() }).into_any_element() };
        let line = match (self.error, self.line) {
            (Some(error), _) => div().type_small().text_color(t::red_text()).child(error),
            (None, line) => div().cut().type_small().text_color(t::muted()).children(line),
        };
        let tool = self.tool.map(|(id, button)| {
            let focused = focus_of(&id, window, cx).is_focused(window);
            div().flex_none().when(!focused, |d| d.opacity(0.35).group_hover(group.clone(), |s| s.opacity(1.))).child(button)
        });
        let words = div().id("words").flex_1().min_w_0().flex().flex_col().child(div().cut().type_body().text_color(t::text()).child(self.name)).child(line);
        let words = match self.tip {
            Some(tip) => super::with_tip(words, self.id.clone(), tip),
            None => words,
        };
        div()
            .id(self.id)
            .group(group)
            .w_full()
            .min_h(px(52.))
            .pl(px(8.))
            .pr(px(10.))
            .py(px(6.))
            .flex()
            .items_center()
            .gap(px(12.))
            .rounded(t::RADIUS_8)
            .hover(|s| s.bg(t::hover()))
            .child(div().flex_none().size(px(24.)).flex().items_center().justify_center().child(sign))
            .child(words)
            .children(tool)
    }
}

/// A line across the page with a word in its middle, where a new part begins.
///
/// `kit::divider_with("Transcript")`
pub fn divider_with(text: impl Into<SharedString>) -> Div {
    let line = || div().flex_1().h(px(1.)).bg(t::divider());
    div().w_full().flex().items_center().gap(px(8.)).child(line()).child(super::small(text).font_weight(t::WEIGHT_NAME)).child(line())
}

/// One thing of many that opens with a press: a card with a title, a line and some chips.
///
/// `kit::post_card("meeting-3", "Weekly product sync").line("Nov 27, 10:00 AM").chips([kit::chip("Notes")]).on_click(open)`
pub fn post_card(id: impl Into<ElementId>, title: impl Into<SharedString>) -> PostCard {
    PostCard { id: id.into(), title: title.into(), about: None, line: None, chips: vec![], look: Look::Rest, probe: None, click: None }
}

#[derive(IntoElement)]
pub struct PostCard {
    id: ElementId,
    title: SharedString,
    about: Option<SharedString>,
    line: Option<SharedString>,
    chips: Vec<AnyElement>,
    look: Look,
    probe: Option<String>,
    click: Option<Click>,
}

impl PostCard {
    /// What it is about: one line under a title of one line. A longer title needs its place.
    pub fn about(mut self, text: impl Into<SharedString>) -> Self {
        self.about = Some(text.into()).filter(|text: &SharedString| !text.is_empty());
        self
    }
    pub fn line(mut self, text: impl Into<SharedString>) -> Self {
        self.line = Some(text.into());
        self
    }
    pub fn chips<E: IntoElement>(mut self, chips: impl IntoIterator<Item = E>) -> Self {
        self.chips.extend(chips.into_iter().map(IntoElement::into_any_element));
        self
    }
    pub fn probe(mut self, name: impl Into<String>) -> Self {
        self.probe = Some(name.into());
        self
    }
    pub fn on_click(mut self, click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.click = Some(Box::new(click));
        self
    }
}

impl RenderOnce for PostCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = focus_of(&self.id, window, cx);
        let ringed = rings(&focus, self.look, window);
        let el = super::card().id(self.id).min_w_0().flex().flex_col().gap(px(4.)).cursor_pointer();
        let el = states(el, self.click.is_some(), self.look, |s| s.border_color(t::border()).bg(t::toast()), |s| s.border_color(t::border()).bg(t::panel()))
            .track_focus(&focus)
            .child(
                // Two lines: a title of two, or one and what it is about, which is then not cut off.
                div()
                    .h(px(40.))
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .child(div().flex_none().max_h(px(40.)).line_clamp(2).text_ellipsis().type_heading().text_color(t::strong()).child(self.title))
                    .when_some(self.about, |d, about| d.child(div().flex_none().cut().type_label().line_height(px(20.)).text_color(t::help()).child(about))),
            )
            .when_some(self.line, |d, line| d.child(div().mt(px(4.)).cut().type_small().text_color(t::muted()).child(line)))
            .child(div().mt(px(4.)).flex().flex_wrap().gap(px(6.)).children(self.chips))
            .when(ringed, |d| d.child(ring(t::RADIUS_8, true)))
            .when_some(self.click, |d, click| d.on_click(click));
        probed(el, self.probe)
    }
}
