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
        .child(kit::icon(header.icon, 20.).flex_none().text_color(t::brand()))
        // The line gives way first, then the title; the tools always have their room.
        .child(div().flex_initial().min_w_0().max_w(px(420.)).cut().in_middle().type_heading().text_color(t::strong()).child(header.title))
        .when(!line.is_empty(), |d| d.child(div().flex_none().mx(px(4.)).w(px(1.)).h(px(20.)).bg(t::border())))
        .child(div().flex_1().min_w_0().overflow_hidden().py(px(2.)).child(div().cut().in_middle().type_label().text_color(t::help()).child(line)))
        .when(tools, |d| d.child(div().flex_none().ml(px(8.)).flex().items_center().gap(px(8.)).children(header.tools)))
}

/// The icon, the title and the line of each page. A page adds its tools.
pub fn page_header(page: Page) -> Header {
    let (icon, line) = match page {
        Page::Meeting => (icons::MEETING, "Your screen and conversation add the context."),
        Page::Transcript => (icons::TRANSCRIPT, "Speech from this meeting"),
        Page::History => (icons::SAVED, "Search or ask a question"),
        Page::Context => (icons::CONTEXT, "Notes and files for Commit Bird"),
        Page::Board => (icons::BOARD, "Approve drafts and track work"),
        Page::Pulls => (icons::PULL_REQUEST, "Reviews and checks for your tickets"),
        Page::Code => (icons::CODE, "Local folders and ticket workspaces"),
        Page::Projects => (icons::PROJECTS, "Open a folder or connect a GitHub repository"),
        Page::Modes => (icons::MODES, "Instructions and files for each type of meeting"),
        Page::Settings => (icons::SETTINGS, "Commit Bird and workspace preferences"),
    };
    Header::new(icon, page.title(), line)
}
