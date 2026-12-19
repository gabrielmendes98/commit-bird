//! The header of the page: 48 with its line.
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::Header;
use crate::model::Page;
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::kit::{self, icons};

pub(super) fn header(header: Header) -> Div {
    let line = header.line;
    let tools = !header.tools.is_empty();
    div()
        .flex_none()
        .w_full()
        .h(t::HEADER)
        .pl(if header.back.is_some() { px(8.) } else { t::PAGE_PAD })
        .pr(px(8.))
        .flex()
        .items_center()
        .gap(px(8.))
        .border_b_1()
        .border_color(t::divider())
        .children(header.back)
        .child(kit::icon(header.icon, 20.).flex_none().text_color(t::help()))
        // The line gives way first, then the title; the tools always have their room.
        .child(div().flex_initial().min_w_0().max_w(px(420.)).cut().type_heading().text_color(t::strong()).child(header.title))
        .when(!line.is_empty(), |d| d.child(div().flex_none().mx(px(4.)).w(px(1.)).h(px(20.)).bg(t::border())))
        .child(div().flex_1().min_w_0().overflow_hidden().py(px(2.)).child(div().cut().type_label().text_color(t::help()).child(line)))
        .when(tools, |d| d.child(div().flex_none().ml(px(8.)).flex().items_center().gap(px(8.)).children(header.tools)))
}

/// The icon, the title and the line of each page. A page adds its tools.
pub fn page_header(page: Page) -> Header {
    let (icon, line) = match page {
        Page::Meeting => (icons::MEETING, "Ask anything. Your screen and conversation add the context."),
        Page::Transcript => (icons::TRANSCRIPT, "What the copilot has heard in this meeting."),
        Page::History => (icons::SAVED, "Search your past meetings, read them again, or ask about them."),
        Page::Context => (icons::CONTEXT, "Give your copilot the bigger picture."),
        Page::Board => (icons::BOARD, "Draft tickets from your meetings. Approve a ticket before its work starts."),
        Page::Pulls => (icons::PULL_REQUEST, "Open pull requests of your projects, with their checks and reviews."),
        Page::Code => (icons::CODE, "Work on a ticket in its own copy of the repository."),
        Page::Projects => (icons::PROJECTS, "Group the repositories your tickets change or read."),
        Page::Modes => (icons::MODES, "Tailor your copilot with instructions and reference files."),
        Page::Settings => (icons::SETTINGS, "Choose how your copilot listens and thinks."),
    };
    Header::new(icon, page.title(), line)
}
