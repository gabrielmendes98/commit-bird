//! The frame of the main window: title bar, rail, sidebar, the box with the session and the user
//! panel, the page with its header, and everything that lies over it. A page gives a [`Frame`]
//! with what it wants in each place; the shell decides where that is.
//!
//! ```text
//! title bar                                             _ [] X
//! rail | sidebar    | header: icon, title, line, tools
//!      |            | focus line                     | people
//!      |            | body                           |
//!  [ session      ] |            toast               |
//!  [ user panel   ] | foot: composer or action bar   |
//! ```
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::controller::{Action, Store};
use crate::model::{AppState, Page};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::kit::{self, Tone, icons};
use crate::ui::probe::probe;
use crate::ui::workspace::WorkspaceView;
use crate::workbench::WorkbenchAction;

mod foot;
mod full;
mod header;
pub(super) mod places;
mod room;
mod sidebar;
pub(crate) mod history;
mod titlebar;

pub use full::{full_window, session_box};
pub use header::page_header;
use places::{Place, place_of};
pub use places::{ShellState, add_workspace_dialog};

/// What a page puts in the frame.
pub struct Frame {
    pub header: Header,
    /// The page itself. It scrolls as one, with `main_scroll`.
    pub body: AnyElement,
    /// The column at the right. Without one, or in a narrow window, the page has the room.
    pub people: Option<AnyElement>,
    /// What stays at the bottom: a composer or an action bar, usually in `kit::composer()`.
    pub foot: Option<AnyElement>,
    /// The page takes all the width there is, also in a very wide window, and ends on the lower
    /// edge of the panel of the person.
    pub full_width: bool,
}

impl Frame {
    pub fn new(header: Header, body: impl IntoElement) -> Self {
        Self { header, body: body.into_any_element(), people: None, foot: None, full_width: false }
    }
    #[allow(dead_code)] // No page has one yet.
    pub fn people(mut self, column: Option<impl IntoElement>) -> Self {
        self.people = column.map(IntoElement::into_any_element);
        self
    }
    pub fn foot(mut self, foot: Option<impl IntoElement>) -> Self {
        self.foot = foot.map(IntoElement::into_any_element);
        self
    }
    /// For a page that can use every column, like a terminal. Other pages stay easy to read.
    pub fn full_width(mut self) -> Self {
        self.full_width = true;
        self
    }
}

/// The header of a page: icon, title, one muted line, and its tools at the right.
pub struct Header {
    pub icon: IconName,
    pub title: SharedString,
    pub line: SharedString,
    pub tools: Vec<AnyElement>,
    /// Before the icon: the way back, for a page inside another one.
    pub back: Option<AnyElement>,
}

impl Header {
    pub fn new(icon: IconName, title: impl Into<SharedString>, line: impl Into<SharedString>) -> Self {
        Self { icon, title: title.into(), line: line.into(), tools: vec![], back: None }
    }
    pub fn back(mut self, button: impl IntoElement) -> Self {
        self.back = Some(button.into_any_element());
        self
    }
    /// An icon button, or the main action of the page as a text button. Left to right.
    pub fn tool(mut self, el: impl IntoElement) -> Self {
        self.tools.push(el.into_any_element());
        self
    }
}

const CALL_HEIGHT: Pixels = px(52.);

pub(super) fn prompt_height(state: &AppState) -> Pixels {
    if state.page != Page::Settings && state.call_prompt().is_some() { CALL_HEIGHT } else { px(0.) }
}

/// Shared by full-height Meeting and Code content as well as standard pages.
/// When navigation is hidden the session controls also move above the page.
pub(crate) fn session_height(state: &AppState) -> Pixels {
    prompt_height(state) + if crate::ui::desktop::side() > px(0.) {
        px(0.)
    } else {
        foot::height(state) - t::USER_PANEL
    }
}

/// The room a page has from edge to edge, without its padding and without a people column. For a
/// page that divides it into whole pixels.
pub fn body_width(window: &Window) -> Pixels {
    (window.viewport_size().width - crate::ui::desktop::nav() - px(1.)).min(BODY_MAX) - t::PAGE_PAD * 2.
}

/// A stable, non-modal prompt inside the workspace. Never open or focus a
/// window on detection, and keep the controls out of the shared overlay.
fn call_prompt(view: &WorkspaceView, state: &AppState) -> Option<Div> {
    if state.page == Page::Settings { return None; }
    let prompt = state.call_prompt()?;
    let ready = state.transcription_ready();
    let action = if ready {
        kit::button("call-start", "Start listening").icon(icons::AUDIO).probe("callStart")
            .on_click(view.act(Action::StartDetected(prompt)))
    } else {
        let weak = view.view.clone();
        kit::button("call-setup", "Set up transcription").probe("callSetup")
            .on_click(move |_, _, cx| {
                let _ = weak.update(cx, |v, cx| {
                    if v.store.read(cx).state.call_prompt() == Some(prompt) {
                        v.open_settings_at(crate::ui::settings::Section::Transcription, cx);
                    }
                });
            })
    };
    let detail = if ready {
        format!("{} · Let everyone know before listening.", crate::ui::home::audio_label(state.audio_source()))
    } else {
        "Choose a transcription service before listening.".to_owned()
    };
    Some(div().relative().flex_none().h(CALL_HEIGHT).w_full().flex().items_center()
        .px(px(16.)).gap(px(12.)).bg(t::wash(t::brand())).border_b_1().border_color(t::wash_border(t::brand()))
        .child(kit::icon(icons::LISTEN, 20.).text_color(t::brand()))
        .child(div().flex_1().min_w_0().flex().flex_col()
            .child(kit::section_title(format!("Possible call in {}", prompt.client.label())).cut())
            .child(kit::small(detail).text_color(t::help()).cut()))
        .child(kit::button("call-dismiss", "Not now").quiet().probe("callDismiss")
            .on_click(view.act(Action::DismissDetected(prompt))))
        .child(action.primary().disabled(view.audio.testing()))
        .child(probe("callPrompt")))
}

/// Available height on a standard page without a footer, after page padding,
/// the title bar divider, and the optional focus banner.
pub fn body_height(window: &Window, state: &AppState) -> Pixels {
    let banner = if state.focus_active() && !state.session_open() { px(48.) } else { px(0.) };
    (window.viewport_size().height - crate::ui::desktop::title() - t::HEADER - px(41.) - banner - session_height(state))
        .max(px(0.))
        .floor()
}

/// No page is wider than this; the rest of a wide window stays empty at both sides.
const BODY_MAX: Pixels = px(1132.);

pub(super) fn act(view: &WorkspaceView, action: Action) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let store = view.store.clone();
    move |_, _, cx| Store::dispatch(&store, action.clone(), cx)
}

/// The whole window.
pub fn window(view: &WorkspaceView, state: &AppState, frame: Frame, window: &Window, cx: &mut Context<WorkspaceView>) -> Div {
    crate::ui::probe::rendered(crate::ui::probe::Part::Shell);
    let place = place_of(view, state);
    // The Board says itself when its people are there: their button works at any size.
    let wide = (window.viewport_size().width >= t::PEOPLE_FROM && !view.desktop.layout.focus) || state.page == Page::Board;
    div()
        .size_full()
        .relative()
        .flex()
        .flex_col()
        .bg(t::chrome())
        .text_color(t::text())
        .font_family(t::FONT)
        .type_label()
        .when(!window.is_fullscreen(), |d| d.child(titlebar::titlebar(view, state, place, window)))
        .children(call_prompt(view, state))
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .child(
                    // One line at the top and at the left, round where they meet.
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .flex()
                        .border_t_1()
                        .border_l_1()
                        .border_color(t::divider())
                        .rounded_tl(t::RADIUS_8)
                        .when(crate::ui::desktop::side() > px(0.), |d| d.child(sidebar::sidebar(view, state, cx)))
                        .child(crate::ui::home::takes_files(page(view, state, frame, wide, window, cx), view, state)),
                ),
        )
        .when(crate::ui::desktop::side() > px(0.), |d| d.child(foot::panels(view, state, place)))
}

fn page(view: &WorkspaceView, state: &AppState, frame: Frame, wide: bool, window: &Window, cx: &Context<WorkspaceView>) -> Div {
    // A ticket confirmation must not cover the recap's bottom actions.
    let inline_notice = state.page == Page::History && view.page_state.selected_meeting.is_some();
    div()
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .flex_col()
        .bg(t::page())
        .child(header::header(if window.is_fullscreen() {
            frame.header.tool(crate::ui::desktop::controls(view, state, window))
        } else {
            frame.header
        }))
        .when(crate::ui::desktop::side() == px(0.), |d| d.children(session_box(view, state)))
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .flex()
                        .flex_col()
                        .children(focus_line(view, state))
                        .child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .relative()
                                .child(probe("page"))
                                .child(
                                    div()
                                        .id("main")
                                        .size_full()
                                        .overflow_y_scroll()
                                        .track_scroll(&view.main_scroll)
                                        .child(div().when(!frame.full_width, |d| d.max_w(BODY_MAX)).mx_auto().px(t::PAGE_PAD).pt(px(16.)).pb(if frame.full_width { t::FLOAT } else { px(24.) }).child(frame.body)),
                                )
                                .child(kit::scrollbar("main".into(), &view.main_scroll))
                                .when(!inline_notice, |d| d.children(toast(view, state, false).map(deferred))),
                        )
                        .when(inline_notice, |d| d.children(toast(view, state, true)))
                        .when_some(frame.foot, |d, foot| d.child(div().flex_none().px(t::FLOAT).pb(t::FLOAT).child(foot))),
                )
                .when_some(frame.people.filter(|_| wide), |d, people| d.child(crate::ui::desktop::handle(crate::ui::desktop::Panel::Details,cx)).child(div().flex_none().w(crate::ui::desktop::details()-px(5.)).h_full().border_l_1().border_color(t::divider()).bg(t::page()).child(people))),
        )
}

/// The line under the header while Meeting focus was switched on by hand. During a session the
/// pages stay as they are: nothing moves when listening starts.
fn focus_line(view: &WorkspaceView, state: &AppState) -> Option<Div> {
    (state.focus_active() && !state.session_open()).then(|| {
        kit::header_line(icons::FOCUS, None, "", "Meeting focus is on. Your workspaces are hidden, and their messages wait until it ends.")
            .h(px(48.))
            .child(kit::button("leave-focus", "Leave focus").probe("leaveFocus").on_click(act(view, Action::Workbench(WorkbenchAction::LeaveFocus))))
    })
}

/// The message of the app, one at a time, above whatever stays at the bottom.
fn toast(view: &WorkspaceView, state: &AppState, inline: bool) -> Option<Div> {
    let notice = state.notice.as_ref()?;
    let link = notice.link.filter(|page| !page.is_work() || !state.focus_active());
    let ttl = if notice.error || link.is_some() { 9 } else { 4 };
    (notice.at.elapsed().as_secs() < ttl).then(|| {
        let toast = kit::toast(notice.text.clone(), if notice.error { Tone::Bad } else { Tone::Good })
            .when_some(link, |d, page: Page| d.child(kit::button("notice-link", format!("Open {}", page.title())).link().probe("noticeLink").on_click(act(view, Action::OpenPage(page)))));
        div().px(px(16.)).flex().justify_center()
            .when(inline, |d| d.flex_none().pb(t::FLOAT))
            .when(!inline, |d| d.absolute().bottom(px(16.)).left_0().right_0())
            .child(toast.occlude())
    })
}
