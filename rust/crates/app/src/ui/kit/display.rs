//! Things that only show something: words, tags, counts, pictures, cards, banners.
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{Tone, icon, icons};
use crate::theme::{self as t, TypeStyles as _};

// ---------- words ----------

/// The title of a part of a page: 16/20 semibold. `kit::section_title("Open pull requests")`
pub fn section_title(text: impl Into<SharedString>) -> Div {
    div().type_heading().text_color(t::strong()).child(text.into())
}

/// The title of a section of settings or of a dialog: 20/24 semibold.
pub fn title(text: impl Into<SharedString>) -> Div {
    div().type_title().text_color(t::strong()).child(text.into())
}

/// Shared by section headings and empty states. The glyph identifies the page
/// even when the accent changes with the selected theme.
pub fn section_icon(name: IconName, size: f32) -> Div {
    div()
        .flex_none()
        .size(px(size))
        .rounded(px(size / 4.))
        .border_1()
        .border_color(t::wash_border(t::brand()))
        .bg(t::wash(t::brand()))
        .flex()
        .items_center()
        .justify_center()
        .child(icon(name, size / 2.).text_color(t::brand()))
}

pub fn section_intro(name: IconName, heading: impl Into<SharedString>, detail: impl Into<SharedString>) -> Div {
    div().flex().items_center().gap(px(14.))
        .child(section_icon(name, 48.))
        .child(div().flex_1().min_w_0().flex().flex_col().gap(px(4.)).child(title(heading)).child(help(detail)))
}

/// A sentence that explains: 14/18, in the help colour. `kit::help("You can change this later.")`
pub fn help(text: impl Into<SharedString>) -> Div {
    div().min_w_0().type_label().text_color(t::help()).child(text.into())
}

/// A time, a count, a place: 12/16, muted. `kit::small("2 hours ago")`
pub fn small(text: impl Into<SharedString>) -> Div {
    div().type_small().text_color(t::muted()).child(text.into())
}

/// A line across: between rows, sections and parts of a card.
pub fn divider() -> Div {
    div().flex_none().w_full().h(px(1.)).bg(t::divider())
}

/// The name of a group in the sidebar: 12/16 medium, muted, with a button at the right if any.
///
/// `kit::category("Code").child(kit::icon_button("new", icons::ADD, "New session").size(20., 16.))`
pub fn category(text: impl Into<SharedString>) -> Div {
    div().h(px(24.)).pl(px(8.)).pr(px(2.)).flex().items_center().justify_between().type_small().text_color(t::muted()).child(div().min_w_0().cut().child(text.into()))
}

// ---------- tags, counts, dots ----------

/// A word about something, 20 high: `kit::tag("Admin", Tone::Info)`
pub fn tag(text: impl Into<SharedString>, tone: Tone) -> Div {
    tag_box(tone).child(text.into())
}

/// The same with an icon before the word: `kit::icon_tag(icons::DONE, "Merged", Tone::Good)`
pub fn icon_tag(name: IconName, text: impl Into<SharedString>, tone: Tone) -> Div {
    tag_box(tone).child(icon(name, 12.)).child(text.into())
}

pub(super) fn tag_box(tone: Tone) -> Div {
    div()
        .flex_none()
        .h(px(20.))
        .px(px(6.))
        .flex()
        .items_center()
        .gap(px(4.))
        .rounded(t::RADIUS_4)
        .whitespace_nowrap()
        .type_small()
        .font_weight(t::WEIGHT_TAG)
        .bg(if tone == Tone::Plain { t::selected() } else { t::tag(tone.accent()) })
        .text_color(if tone == Tone::Plain { t::text() } else { tone.ink() })
}

/// A label, file or person in a row of several, 24 high and round: `kit::chip("meeting")`
pub fn chip(text: impl Into<SharedString>) -> Div {
    div().flex_none().h(px(24.)).px(px(10.)).flex().items_center().gap(px(6.)).rounded(px(12.)).whitespace_nowrap().type_small().bg(t::hover()).text_color(t::help()).child(text.into())
}

/// A count that asks for something: white on red, 16 high. `kit::badge(3)`
pub fn badge(count: usize) -> Div {
    count_of(count).bg(t::red()).text_color(t::on_fill())
}

/// A count that only informs: `kit::count(12)`
pub fn count(count: usize) -> Div {
    count_of(count).bg(t::selected()).text_color(t::help())
}

fn count_of(count: usize) -> Div {
    div()
        .flex_none()
        .h(px(16.))
        .min_w(px(16.))
        .px(px(4.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .type_small()
        .line_height(px(16.))
        .font_weight(t::WEIGHT_TAG)
        .child(if count > 99 { "99+".to_string() } else { count.to_string() })
}

/// What a person or this app is doing. Each has its own shape, not only its own colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Status {
    /// A full dot.
    Ready,
    /// A dot with a hole: listening or recording.
    Live,
    /// A part is missing: working.
    Working,
    /// A bar across: not to be disturbed (Meeting focus).
    Quiet,
    /// A ring: offline, not started.
    Offline,
}

/// `kit::status_dot(Status::Ready, 10., t::panel())`: the colour is the one it lies on.
pub fn status_dot(status: Status, size: f32, surface: Rgba) -> Div {
    let dot = div().flex_none().relative().size(px(size)).rounded_full();
    let part = |share: f32| px((size * share).round());
    match status {
        Status::Ready => dot.bg(t::green()),
        Status::Live => dot.bg(t::green()).flex().items_center().justify_center().child(div().size(part(0.4)).rounded_full().bg(surface)),
        Status::Working => dot.bg(t::yellow()).child(div().absolute().top_0().left_0().size(part(0.6)).rounded_full().bg(surface)),
        Status::Quiet => dot.bg(t::red()).flex().items_center().justify_center().child(div().w(part(0.6)).h(px(2.)).bg(surface)),
        Status::Offline => dot.border(px((size * 0.22).max(2.))).border_color(t::offline()),
    }
}

// ---------- pictures ----------

/// One or two letters for a name: "acme-tools" is AT, "alice" is A.
pub fn initials(name: &str) -> String {
    let mut letters = name.split(|c: char| !c.is_alphanumeric()).filter_map(|part| part.chars().next()).flat_map(char::to_uppercase);
    letters.next().into_iter().chain(letters.next()).collect()
}

/// A round picture with the initials on a colour made from the name.
///
/// `kit::avatar("alice", 40.).status(Status::Ready, t::panel())`
pub fn avatar(name: impl Into<SharedString>, size: f32) -> Avatar {
    Avatar { name: name.into(), size, status: None, waits: None, icon: None, github: false }
}

#[derive(IntoElement)]
pub struct Avatar {
    name: SharedString,
    size: f32,
    status: Option<(Status, Rgba)>,
    waits: Option<Rgba>,
    icon: Option<icons::Mark>,
    github: bool,
}

impl Avatar {
    /// Only for a GitHub login, never a local display name or an email.
    pub fn github(mut self) -> Self {
        self.github = true;
        self
    }
    /// The status at the lower right, cut out of the picture with the colour it lies on.
    pub fn status(mut self, status: Status, surface: Rgba) -> Self {
        self.status = Some((status, surface));
        self
    }
    /// The red mark of a count, at the lower right: this one is in it. Cut out as the status is.
    pub fn waits(mut self, waits: bool, surface: Rgba) -> Self {
        self.waits = waits.then_some(surface);
        self
    }
    /// A drawn sign on the neutral circle in place of initials, for what is not a person.
    pub fn icon(mut self, name: impl Into<icons::Mark>) -> Self {
        self.icon = Some(name.into());
        self
    }
}

impl RenderOnce for Avatar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let size = self.size;
        let picture = if self.github && self.icon.is_none() { crate::avatars::picture(&self.name, cx) } else { None };
        div()
            .relative()
            .flex_none()
            .size(px(size))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .map(|d| match (self.icon, picture) {
                (Some(mark), _) => d.bg(t::secondary_raised()).text_color(t::text()).child(mark.element((size * 0.5625).round())),
                (_, Some(photo)) => d.child(img(photo).size(px(size)).rounded_full()),
                _ => d
                    .bg(t::picture(&self.name))
                    .text_color(t::on_fill())
                    .text_size(px((size * 0.4).round()))
                    .line_height(px(size))
                    .font_weight(t::WEIGHT_NAME)
                    .child(initials(&self.name)),
            })
            .map(|d| {
                let dot = if size >= 64. { 16. } else if size >= 40. { 12. } else { 10. };
                // Its middle lies on the edge of the circle, at the lower right.
                let out = px((size * 0.146 - dot / 2. - 3.).round());
                let cut = |surface: Rgba, sign: Div| div().absolute().right(out).bottom(out).p(px(3.)).rounded_full().bg(surface).child(sign);
                d.when_some(self.status, |d, (status, surface)| d.child(cut(surface, status_dot(status, dot, surface))))
                    .when_some(self.waits, |d, surface| d.child(cut(surface, div().size(px(dot)).rounded_full().bg(t::red()))))
            })
    }
}

// ---------- surfaces ----------

/// A surface for one thing: #242429, an edge, radius 8, 16 inside. `kit::card().child(..)`
pub fn card() -> Div {
    div().relative().bg(t::card()).border_1().border_color(t::border_panel()).rounded(t::RADIUS_8).p(px(16.))
}

/// Says what a place is for while it is empty, and what to do next.
///
/// `kit::empty_state(icons::BOARD, "No tickets yet", "Create them from a saved meeting.").child(button)`
pub fn empty_state(name: IconName, title: impl Into<SharedString>, sentence: impl Into<SharedString>) -> Div {
    div()
        .w_full()
        .py(px(40.))
        .px(px(24.))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(8.))
        .child(section_icon(name, 56.).mb(px(8.)))
        .child(div().type_title().text_color(t::strong()).text_center().child(title.into()))
        .child(help(sentence).max_w(px(440.)).text_center().mb(px(8.)))
}

/// A message that stays on the page: icon, words, and buttons at the right.
///
/// `kit::banner(Tone::Warn, "Microphone access is off.").action(kit::button("allow", "Allow"))`
pub fn banner(tone: Tone, text: impl Into<SharedString>) -> Banner {
    Banner { tone, title: None, text: text.into(), actions: vec![] }
}

#[derive(IntoElement)]
pub struct Banner {
    tone: Tone,
    title: Option<SharedString>,
    text: SharedString,
    actions: Vec<AnyElement>,
}

impl Banner {
    /// A line in semibold above the words.
    pub fn title(mut self, text: impl Into<SharedString>) -> Self {
        self.title = Some(text.into());
        self
    }
    pub fn action(mut self, button: impl IntoElement) -> Self {
        self.actions.push(button.into_any_element());
        self
    }
}

impl RenderOnce for Banner {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .w_full()
            .min_h(px(48.))
            .px(px(12.))
            .py(px(7.))
            .flex()
            .items_center()
            .gap(px(12.))
            .rounded(t::RADIUS_8)
            .border_1()
            .border_color(t::wash_border(self.tone.accent()))
            .bg(t::wash(self.tone.accent()))
            .child(icon(self.tone.icon(), 20.).flex_none().text_color(self.tone.ink()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .type_label()
                    .text_color(t::text())
                    .when_some(self.title, |d, title| d.child(div().font_weight(t::WEIGHT_NAME).text_color(t::strong()).child(title)))
                    .child(self.text),
            )
            .when(!self.actions.is_empty(), |d| d.child(div().flex_none().flex().items_center().gap(px(8.)).children(self.actions)))
    }
}

/// Words in Consolas on the dark surface of a terminal, and a button that copies them.
///
/// `kit::code_line("copy-login", "gh auth login")`
pub fn code_line(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Div {
    let text: SharedString = text.into();
    let copied = text.to_string();
    div()
        .w_full()
        .min_h(px(40.))
        .pl(px(12.))
        .pr(px(3.))
        .flex()
        .items_center()
        .gap(px(8.))
        .rounded(t::RADIUS_8)
        .bg(t::chrome())
        .border_1()
        .border_color(t::border())
        .child(div().flex_1().min_w_0().type_code().text_color(t::text()).child(text))
        .child(super::icon_button(id, icons::COPY, "Copy").size(32., 16.).on_click(move |_, _, cx| crate::clipboard::copy(copied.clone(), cx)))
}

#[cfg(test)]
mod tests {
    use super::initials;

    #[test]
    fn initials_come_from_the_first_two_words() {
        for (name, letters) in [("alice", "A"), ("acme-tools", "AT"), ("Meeting Copilot", "MC"), ("a b c", "AB"), ("42crunch", "4"), ("", "")] {
            assert_eq!(initials(name), letters, "{name}");
        }
    }
}
