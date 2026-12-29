//! A saved meeting in the list: its title, two lines of what it is about, when it was and what it
//! has. A text that is too long ends after a whole word.
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::theme::{self as t, TypeStyles as _};
use crate::ui::kit::{self, Click, Look, icons};

/// Title and words together: a title of one line leaves two for the words, one of two leaves one.
const LINES: usize = 3;

/// `width` is the whole card, from edge to edge.
pub fn card(id: impl Into<ElementId>, width: Pixels, title: impl Into<SharedString>) -> Card {
    Card { id: id.into(), width, title: title.into(), about: SharedString::default(), date: SharedString::default(), beside: false, chips: vec![], probe: None, click: None, actions: None, project: None }
}

#[derive(IntoElement)]
pub struct Card {
    id: ElementId,
    width: Pixels,
    title: SharedString,
    about: SharedString,
    date: SharedString,
    beside: bool,
    chips: Vec<Div>,
    project: Option<String>,
    probe: Option<String>,
    click: Option<Click>,
    actions: Option<(super::meeting_menu::Target, usize)>,
}

impl Card {
    pub fn about(mut self, text: impl Into<SharedString>) -> Self {
        self.about = text.into();
        self
    }
    pub fn date(mut self, text: impl Into<SharedString>) -> Self {
        self.date = text.into();
        self
    }
    /// With other cards beside it: the words are as high in each, so that the dates of a row stand on
    /// one line.
    pub fn beside(mut self, beside: bool) -> Self {
        self.beside = beside;
        self
    }
    pub fn project(mut self, project: Option<String>) -> Self {
        self.project = project;
        self
    }
    pub fn chips(mut self, chips: Vec<Div>) -> Self {
        self.chips = chips;
        self
    }
    pub fn probe(mut self, name: String) -> Self {
        self.probe = Some(name);
        self
    }
    pub(super) fn actions(mut self, target: super::meeting_menu::Target, index: usize) -> Self {
        self.actions = Some((target, index));
        self
    }
    pub fn on_click(mut self, click: Click) -> Self {
        self.click = Some(click);
        self
    }
}

impl RenderOnce for Card {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = kit::focus_of(&self.id, window, cx);
        let ringed = kit::rings(&focus, Look::Rest, window);
        // Without the padding and the edge of `kit::card`, and one pixel for what is rounded.
        let width = self.width - px(35.);
        let (title, lines) = fitted(&self.title, (px(16.), t::WEIGHT_NAME), width, 2, window);
        let (about, _) = fitted(&self.about, (px(14.), t::WEIGHT_TEXT), width, LINES - lines, window);
        let project_id = ("archive-project", self.actions.as_ref().map_or(0, |(_, i)| *i));
        let el = kit::card().id(self.id).min_w_0().rounded(t::RADIUS_12).bg(t::panel()).flex().flex_col().gap(px(12.));
        let el = kit::states(el, self.click.is_some(), Look::Rest, |s| s.border_color(t::wash_border(t::brand())).bg(t::toast()), |s| s.border_color(t::border()).bg(t::panel()))
            .track_focus(&focus)
            .child(div().flex().items_center().gap(px(8.))
                .child(kit::icon(icons::SAVED, 16.).flex_none().text_color(t::brand()))
                .child(div().flex_1().min_w_0().cut().type_small().text_color(t::help()).child(self.date))
                .children(self.actions.as_ref().map(|(target, index)| target.more(*index))))
            .child(
                div()
                    .when(self.beside, |d| d.h(px(62.)))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    // With 2 more for the tails of g and y, which reach below their line.
                    .child(div().flex_none().pb(px(2.)).mb(px(-2.)).line_clamp(2).text_ellipsis().type_heading().text_color(t::strong()).child(title))
                    .when(!about.is_empty(), |d| d.child(div().flex_none().pb(px(2.)).mb(px(-2.)).line_clamp(LINES - lines).text_ellipsis().type_label().text_color(t::help()).child(about))),
            )
            .when_some(self.project, |d, text| d.child(div().flex().min_w_0().child(kit::name_tag(project_id, text).max_w_full())))
            .child(div().pt(px(12.)).border_t_1().border_color(t::divider()).flex().flex_wrap().gap(px(8.)).children(self.chips))
            .when(ringed, |d| d.child(kit::ring(t::RADIUS_8, true)))
            .when_some(self.click, |d, click| d.on_click(click));
        let el = el.when_some(self.actions, |d, (target, _)| target.context(d));
        kit::probed(el, self.probe)
    }
}

/// The text as far as it fits into so many lines of this width, and how many it takes.
fn fitted(text: &SharedString, style: (Pixels, FontWeight), width: Pixels, most: usize, window: &Window) -> (SharedString, usize) {
    let (size, weight) = style;
    // Where each line but the first begins.
    let breaks = |text: &str| -> Vec<usize> {
        let run = TextRun { len: text.len(), font: Font { weight, ..font(t::FONT) }, color: Hsla::default(), background_color: None, underline: None, strikethrough: None };
        let Ok(lines) = window.text_system().shape_text(text.to_string().into(), size, &[run], Some(width), None) else { return vec![] };
        lines.iter().flat_map(|line| line.wrap_boundaries().iter().map(|at| line.runs()[at.run_ix].glyphs[at.glyph_ix].index).collect::<Vec<_>>()).collect()
    };
    let one_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let (cut, lines) = cut_at_word(&one_line, most, breaks);
    (cut.into(), lines)
}

/// Takes whole words from the end until the rest, with its dots, fits into `most` lines. A single
/// word that is longer than that stays, and is cut where it is drawn.
fn cut_at_word(text: &str, most: usize, breaks: impl Fn(&str) -> Vec<usize>) -> (String, usize) {
    let all = breaks(text);
    if all.len() < most {
        return (text.to_string(), all.len() + 1);
    }
    let mut rest = text[..all[most - 1]].trim_end();
    loop {
        let short = format!("{}…", rest.trim_end_matches(|c: char| c.is_whitespace() || matches!(c, ',' | '.' | ';' | ':' | '-')));
        if breaks(&short).len() < most {
            return (short, most);
        }
        match rest.rsplit_once(' ') {
            Some((before, _)) => rest = before,
            None => return (text.to_string(), most),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::cut_at_word;
    use core::prelude::v1::test;

    /// Lines of ten letters, broken between words as the text system does it.
    fn breaks(text: &str) -> Vec<usize> {
        let (mut out, mut start) = (vec![], 0);
        let mut at = 0;
        for word in text.split_inclusive(' ') {
            if at > start && text[start..at + word.trim_end().len()].chars().count() > 10 {
                out.push(at);
                start = at;
            }
            at += word.len();
        }
        out
    }

    #[test]
    fn a_long_text_ends_after_a_whole_word() {
        assert_eq!(cut_at_word("one two", 2, breaks), ("one two".into(), 1));
        assert_eq!(cut_at_word("one two three four", 2, breaks), ("one two three four".into(), 2));
        // "three four" is ten letters: with the dots the second line has room for one word less.
        assert_eq!(cut_at_word("one two three four five", 2, breaks), ("one two three…".into(), 2));
        assert_eq!(cut_at_word("one two, three", 1, breaks), ("one two…".into(), 1));
        assert_eq!(cut_at_word("", 2, breaks), (String::new(), 1));
        // Nothing to cut between: it is cut where it is drawn.
        assert_eq!(cut_at_word("https://example.com/a", 1, |text| if text.len() > 10 { vec![10] } else { vec![] }).0, "https://example.com/a");
    }
}
