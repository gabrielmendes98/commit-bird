//! A fixed toolbar below navigation. Active calls keep their controls just above it.
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{Place, act};
use crate::controller::{Action, Store};
use crate::github::Connection;
use crate::model::{AppState, Page};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::kit::{self, icons};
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
        .left(px(0.))
        .bottom(px(0.))
        .w(crate::ui::desktop::nav())
        .flex()
        .flex_col()
        .bg(t::chrome())
        .border_t_1()
        .border_color(t::divider())
        .occlude()
        .children(super::room::panel(view, state))
        .when(state.session_open(), |d| d.child(session(view, state)))
        .child(toolbar(view, state, place))
}

/// Active capture, elapsed time and transport controls.
pub(super) fn session(view: &WorkspaceView, state: &AppState) -> Div {
    let word = state.capture_label();
    let color = state.capture_health().color();
    let sign = match (state.listening, state.live) {
        _ if state.listening_status.warning() || word == "Stopped" => icons::WARNING,
        (true, true) => icons::AUDIO,
        (true, false) => icons::RECORD,
        (false, _) => icons::PAUSE,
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
        _ if state.listening_status.warning() || word == "Stopped" => kit::Tip::new(word).line("Open the meeting for details."),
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

fn toolbar(view: &WorkspaceView, state: &AppState, place: Place) -> Div {
    let w = &state.workbench;
    // The account of the workspace, or the one gh uses when a place has none.
    let connected = || match &w.github.connection {
        Connection::Connected(accounts) => accounts.iter().find(|a| a.active).or(accounts.first()).map(|a| a.login.clone()),
        _ => None,
    };
    let account = w.active().account.clone().filter(|_| place == Place::Workspace).or_else(connected);
    let (label, ink) = if state.busy {
        ("Working", t::link())
    } else if state.session_open() {
        use commit_bird_core::AudioSource;
        let source = match state.audio_source() {
            AudioSource::Both => "Mic + system",
            AudioSource::Microphone => "Mic",
            AudioSource::System => "System",
        };
        (source, t::help())
    } else if w.room.active().is_some() {
        ("In a room", t::green_text())
    } else if state.focus_active() {
        ("Focus", t::link())
    } else if view.onboarding.showing(state) || !state.agent_ready || !state.transcription_ready() {
        ("Setup", t::muted())
    } else {
        ("Ready", t::help())
    };
    let identity = div().flex_1().min_w_0().flex().items_center().gap(px(8.));
    let identity = if let Some(login) = account {
        kit::with_tip(identity.id("toolbar-account"), "toolbar-account", kit::Tip::new(login.clone()).line(label))
            .child(kit::avatar(login.clone(), 22.).github())
            .child(div().cut().type_label().text_color(ink).child(login)).into_any_element()
    } else {
        identity.child(img(crate::assets::brand_bird()).size(px(22.)).flex_none())
            .child(div().cut().type_label().font_weight(t::WEIGHT_NAME).text_color(ink).child(label)).into_any_element()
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
        .h(t::USER_PANEL - px(1.))
        .relative()
        .child(probe("userPanel"))
        .pl(px(16.))
        .pr(px(9.))
        .flex()
        .items_center()
        .gap(px(4.))
        .child(identity)
        .child(focus)
        .child(widget)
        .child(div().flex_none().w(px(1.)).h(px(16.)).mx(px(3.)).bg(t::border()))
        .child(settings)
}
