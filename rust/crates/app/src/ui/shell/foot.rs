//! The floating box over the foot of the rail and the sidebar: the session, while one is open, and
//! the user panel. It never scrolls away.
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{Place, act};
use crate::controller::{Action, Store};
use crate::github::Connection;
use crate::model::{AppState, Page};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::kit::{self, Status, icons};
use crate::ui::probe::probe;
use crate::ui::workspace::WorkspaceView;
use crate::workbench::WorkbenchAction;

const SESSION: Pixels = px(57.);

/// How much of the foot the box covers, for the lists that scroll under it.
pub(super) fn height(state: &AppState) -> Pixels {
    t::USER_PANEL + super::room::height(state) + if state.session_open() { SESSION } else { px(0.) }
}

pub(super) fn panels(view: &WorkspaceView, state: &AppState, place: Place) -> Div {
    div()
        .absolute()
        .left(t::FLOAT)
        .bottom(t::FLOAT)
        // From 8 px of the window to 8 px of the page: 311.
        .w(crate::ui::desktop::nav() + px(1.) - t::FLOAT * 2.)
        .flex()
        .flex_col()
        .rounded(t::RADIUS_8)
        .bg(t::panel())
        .border_1()
        .border_color(t::border_panel())
        .occlude()
        .children(super::room::panel(view, state))
        .when(state.session_open(), |d| d.child(session(view, state)))
        .child(user(view, state, place))
}

/// Where the call panel is in a chat app: what runs, how long, and how to pause or end it.
pub(super) fn session(view: &WorkspaceView, state: &AppState) -> Div {
    let (word, color, sign) = match (state.listening, state.live) {
        (true, true) => ("Listening", t::green_text(), icons::AUDIO),
        (true, false) => ("Recording", t::green_text(), icons::RECORD),
        (false, _) => ("Paused", t::yellow(), icons::PAUSE),
    };
    let line = match state.clock() {
        Some(clock) => format!("{} / {clock}", Page::Meeting.title()),
        None => Page::Meeting.title().to_string(),
    };
    let key = state.setting("HOTKEY");
    // The shortcut ends what runs and goes on with what is paused.
    let (pause, end) = if state.listening {
        let end = if state.live { "End session" } else { "Stop recording" };
        (kit::icon_button("session-pause", icons::PAUSE, "Pause audio").on_click(act(view, Action::Pause)), kit::icon_button("session-end", icons::END, end).shortcut(key))
    } else {
        (kit::icon_button("session-pause", icons::PLAY, "Resume audio").shortcut(key).on_click(act(view, Action::Capture)), kit::icon_button("session-end", icons::END, "End session"))
    };
    let tip = match (state.listening, state.live) {
        (true, true) => kit::Tip::new("Listening to the conversation").line("Ask for help at any point. Listening continues."),
        (true, false) => kit::Tip::new("Recording a meeting clip").line("Pause or stop it to transcribe this clip."),
        (false, _) => kit::Tip::new("Listening is paused").line("The session stays open until you end it."),
    };
    let store = view.store.clone();
    div()
        .flex_none()
        .w_full()
        .h(SESSION)
        .pl(px(3.))
        .pr(px(7.))
        .flex()
        .items_center()
        .gap(px(4.))
        .border_b_1()
        .border_color(t::divider())
        .child(
            // The words lead to the meeting, like the name of the channel of a call.
            kit::with_tip(div().id("session-open"), "session-open", tip)
                .relative()
                .flex_1()
                .min_w_0()
                .px(px(8.))
                .py(px(4.))
                .flex()
                .items_center()
                .gap(px(8.))
                .rounded(t::RADIUS_8)
                .cursor_pointer()
                .tab_index(0)
                .focus_visible(|s| s.bg(t::selected()))
                .hover(|s| s.bg(t::hover()))
                .active(|s| s.bg(t::hover_strong()))
                .on_click(move |_, _, cx| Store::dispatch(&store, Action::OpenPage(Page::Meeting), cx))
                // The same circle and the same place as the picture of the person under it.
                .child(div().size(px(32.)).flex_none().flex().items_center().justify_center().rounded_full().bg(if state.listening { t::tag(t::green()) } else { t::secondary_raised() }).child(kit::icon(sign, 16.).text_color(color)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(div().type_label().font_weight(t::WEIGHT_NAME).text_color(color).child(word))
                        .child(div().cut().type_small().text_color(t::help()).child(line)),
                )
                .child(probe("sessionPanel")),
        )
        .child(pause.disabled(state.busy).probe("sessionPause"))
        .child(end.danger().disabled(state.busy).probe("sessionEnd").on_click(act(view, Action::EndSession)))
}

fn user(view: &WorkspaceView, state: &AppState, place: Place) -> Div {
    let w = &state.workbench;
    // The account of the workspace, or the one gh uses when a place has none.
    let connected = || match &w.github.connection {
        Connection::Connected(accounts) => accounts.iter().find(|a| a.active).or(accounts.first()).map(|a| a.login.clone()),
        _ => None,
    };
    let account = w.active().account.clone().filter(|_| place == Place::Workspace).or_else(connected);
    let (status, words) = if state.busy {
        (Status::Working, "Commit Bird is working")
    } else if state.listening {
        (Status::Live, "In a meeting")
    } else if w.room.active().is_some() {
        (Status::Live, "In a room")
    } else if state.focus_active() {
        (Status::Quiet, "Meeting focus is on")
    } else {
        if view.onboarding.showing(state) || !state.agent_ready || !state.transcription_ready() {
            (Status::Quiet, "Setup in progress")
        } else {
            (Status::Ready, "Ready when you are")
        }
    };
    let picture = match &account {
        Some(login) => kit::avatar(login.clone(), 32.).github(),
        None => kit::avatar("This PC", 32.).icon(icons::DESKTOP),
    };
    let focus = kit::icon_button("user-focus", icons::FOCUS, if state.focus_active() { "Leave Meeting focus" } else { "Meeting focus" })
        .shortcut(w.focus_hotkey.clone())
        // While a session keeps it on it is no choice: no box, only a dimmed sign.
        .on(state.focus_active() && !state.session_open())
        .blocked(state.session_open().then_some("It stays on until the session ends."))
        .probe("userFocus")
        .on_click(act(view, Action::Workbench(WorkbenchAction::ToggleFocus)));
    let widget = kit::icon_button("user-widget", icons::WIDGET, if state.overlay_visible { "Hide floating widget" } else { "Floating widget" })
        .shortcut(state.setting("OVERLAY_TOGGLE_HOTKEY"))
        .on(state.overlay_visible)
        .disabled(state.busy)
        .probe("userWidget")
        .on_click(act(view, Action::ToggleOverlay));
    let settings = kit::icon_button("user-settings", icons::SETTINGS, "Settings")
        .shortcut(state.setting("SETTINGS_HOTKEY"))
        .on(state.page == Page::Settings)
        .probe("userSettings")
        .on_click(act(view, Action::OpenPage(Page::Settings)));
    div()
        .flex_none()
        .w_full()
        .h(t::USER_PANEL - px(2.))
        .relative()
        .child(probe("userPanel"))
        .pl(px(11.))
        .pr(px(7.))
        .flex()
        .items_center()
        .gap(px(8.))
        .child(picture.status(status, t::panel()))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(div().cut().type_label().font_weight(t::WEIGHT_NAME).text_color(t::strong()).child(account.unwrap_or_else(|| "This PC".into())))
                .child(div().cut().type_small().text_color(t::help()).child(words)),
        )
        .child(div().flex_none().flex().gap(px(4.)).child(focus).child(widget).child(settings))
}
