//! The Meeting page: the conversation, the composer at the foot, and before a session "Listen" at
//! the top.
use gpui_kit::component::input::TextareaState;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::open_selected_mode;
use crate::controller::{Action, Store};
use crate::model::{AppState, Page};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::fields;
use crate::ui::kit::{self, Tone, icons};
use crate::ui::probe::probe;
use crate::ui::shell::{Frame, page_header};
use crate::ui::workspace::WorkspaceView;

/// The field of the composer: one line that grows up to eight.
pub fn new_question(window: &mut Window, cx: &mut App) -> Entity<TextareaState> {
    cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 8).placeholder("Ask anything about your screen or conversation…"))
}

/// Sends the question. It leaves the field when the app took it, and is a message from then on.
pub fn ask(v: &mut WorkspaceView, question: String, screen: bool, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let busy = v.store.read(cx).state.busy;
    Store::dispatch(&v.store, Action::Chat { question: question.clone(), screen, smart: false }, cx);
    if busy || !v.store.read(cx).state.chat_active {
        return;
    }
    v.page_state.conversation.update(cx, |chat, cx| {
        chat.asked = Some(question);
        chat.to_the_end(cx);
    });
    v.question.update(cx, |field, cx| field.set_value("", window, cx));
    cx.notify();
}

/// The answer is there, or there will be none: then the question is in the field again, above
/// what was written meanwhile.
pub fn answered(v: &mut WorkspaceView, ok: bool, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let asked = v.page_state.conversation.update(cx, |chat, _| chat.asked.take());
    let Some(asked) = asked.filter(|asked| !ok && !asked.is_empty()) else { return };
    let written = fields::textarea_value(&v.question, cx);
    let text = if written.trim().is_empty() { asked } else { format!("{asked}\n\n{written}") };
    v.question.update(cx, |field, cx| field.set_value(text, window, cx));
    cx.notify();
}

/// The field has words, or has none any more: another button is the main one.
pub fn question_changed(v: &mut WorkspaceView, cx: &mut Context<WorkspaceView>) {
    let written = !fields::textarea_value(&v.question, cx).trim().is_empty();
    if std::mem::replace(&mut v.page_state.written, written) != written {
        cx.notify();
    }
}

/// "New chat", for the headers of Meeting and Saved meetings.
pub(super) fn new_chat_button(state: &AppState, cx: &mut Context<WorkspaceView>) -> impl IntoElement + use<> {
    let entity = cx.entity();
    kit::icon_button("new-chat", icons::NEW_CHAT, "New chat").shortcut(state.setting("CLEAR_CHAT_HOTKEY")).disabled(state.busy).probe("newChat").on_click(move |_, window, cx| new_chat(&entity, window, cx))
}

pub(super) fn new_chat(view: &Entity<WorkspaceView>, window: &mut Window, cx: &mut App) {
    view.update(cx, |v, cx| {
        Store::dispatch(&v.store, Action::NewChat, cx);
        Store::dispatch(&v.store, Action::OpenPage(Page::Meeting), cx);
        v.question.update(cx, |q, cx| q.focus(window, cx));
    })
}

/// What the page says on top: one bar, and none while a session runs without a problem. The session
/// itself is controlled in the panel at the foot of the sidebar, as a call is, on every page.
#[derive(Debug, PartialEq)]
enum Top {
    Ready,
    Problem { title: Option<&'static str>, text: String, settings: bool, listen: Option<&'static str> },
}

fn top(state: &AppState) -> Option<Top> {
    let open = state.session_open();
    let listen = (!state.listening && state.has_stt_key).then_some(if open { "Resume audio" } else { "Listen" });
    let (setup, stopped) = (&state.configuration_error, &state.listen_problem);
    if !stopped.is_empty() {
        let title = if open { "Listening stopped" } else { "Listening did not start" };
        Some(Top::Problem { title: Some(title), text: stopped.clone(), settings: !setup.is_empty(), listen })
    } else if !setup.is_empty() {
        Some(Top::Problem { title: None, text: setup.clone(), settings: true, listen: listen.filter(|_| !open) })
    } else {
        (!open).then_some(Top::Ready)
    }
}

/// What may be sent now, and if "Ask AI" is the one main button of the page. Before a session
/// that is "Listen", until something is written.
fn asking(state: &AppState, written: bool, messages: bool) -> bool {
    written || state.session_started_at.is_some() || (state.use_screen_context && messages)
}

pub fn meeting(view: &WorkspaceView, state: &AppState, window: &Window, cx: &mut Context<WorkspaceView>) -> Frame {
    let wide = window.viewport_size().width >= t::PEOPLE_FROM;
    let for_edit = cx.entity();
    let own_mode = state.active_mode().is_some_and(|mode| !mode.built_in);
    let edit_mode = kit::icon_button("edit-mode", icons::EDIT, if own_mode { "Edit mode" } else { "Customize mode" }).probe("editMode").on_click(move |_, window, cx| {
        for_edit.update(cx, |v, cx| {
            open_selected_mode(v, false, window, cx);
            Store::dispatch(&v.store, Action::OpenPage(Page::Modes), cx);
        })
    });
    let header = page_header(Page::Meeting).tool(edit_mode).tool(new_chat_button(state, cx));

    let chat = &view.page_state.conversation;
    let messages = !chat.read(cx).is_empty();
    let ask_first = asking(state, !fields::textarea_value(&view.question, cx).trim().is_empty(), messages);
    let top = top(state).map(|top| div().flex_none().px(t::FLOAT).pt(t::FLOAT).child(top_bar(view, state, top, !ask_first, wide)));
    let room = super::room(view, state, window) - if top.is_some() { px(72.) } else { px(0.) };
    let content = if messages { chat.clone().into_any_element() } else { super::middle(start(state, room, cx)).into_any_element() };
    let body = super::fill(view, state, window).children(top).child(div().flex_1().min_h_0().relative().child(content).child(probe("conversation")));
    Frame::new(header, body).foot(Some(super::foot(view, composer(view, state, ask_first, wide, cx), cx)))
}

fn top_bar(view: &WorkspaceView, state: &AppState, top: Top, main: bool, wide: bool) -> AnyElement {
    let key = state.setting("HOTKEY");
    let capture = |label| {
        let button = kit::button("capture", label).icon(if state.session_open() { icons::PLAY } else { icons::LISTEN }).disabled(state.busy).probe("capture").on_click(view.act(Action::Capture));
        let button = if main { button.primary() } else { button.raised() };
        if wide { button.shortcut(key.clone()) } else { button.tip(kit::Tip::new("Start or end session").shortcut(key.clone())) }
    };
    match top {
        Top::Ready => kit::composer()
            .h(px(64.))
            .child(div().size(px(40.)).flex_none().flex().items_center().justify_center().rounded_full().bg(t::secondary_raised()).child(kit::icon(icons::AUDIO, 20.).text_color(t::help())))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().cut().type_heading().text_color(t::strong()).child("Ready for your next meeting"))
                    .child(div().cut().type_label().text_color(t::help()).child("Capture the conversation from your meeting app.")),
            )
            .child(capture("Listen"))
            .into_any_element(),
        Top::Problem { title, text, settings, listen } => {
            let mut bar = kit::banner(Tone::Warn, text);
            if let Some(title) = title {
                bar = bar.title(title);
            }
            if settings {
                bar = bar.action(kit::button("banner-settings", "Open settings").raised().probe("bannerSettings").on_click(view.act(Action::OpenPage(Page::Settings))));
            }
            if let Some(label) = listen {
                bar = bar.action(capture(label));
            }
            bar.into_any_element()
        }
    }
}

const EXAMPLES: [&str; 3] = ["What should I say next?", "Summarize what was said", "Explain what is on my screen"];

/// A page without messages: questions to begin with, and the last meetings as far as there is room.
fn start(state: &AppState, room: Pixels, cx: &mut Context<WorkspaceView>) -> Div {
    let entity = cx.entity();
    let examples = EXAMPLES.into_iter().enumerate().map(|(n, question)| {
        let entity = entity.clone();
        kit::button(("example", n), question).raised().probe(format!("example{n}")).on_click(move |_, window, cx| {
            entity.update(cx, |v, cx| {
                v.question.update(cx, |field, cx| {
                    field.set_value(question, window, cx);
                    field.focus(window, cx);
                });
                cx.notify();
            })
        })
    });
    // Icon, words and questions take 280, the heading of the meetings 40.
    let rows = (((room - px(320.)) / (t::ROW + px(1.))).floor().max(0.) as usize).min(3);
    let last = state.recent_meetings.iter().take(rows).enumerate().map(|(n, meeting)| {
        let (entity, id) = (entity.clone(), meeting.id.clone());
        kit::row(("last", n), meeting.name())
            .icon(icons::SAVED)
            .trailing(kit::small(super::format_date(meeting.started_at)).flex_none())
            .probe(format!("lastMeeting{n}"))
            .on_press(move |_, cx| entity.update(cx, |v, cx| v.open_meeting(&id, cx)))
    });
    let last: Vec<_> = last.collect();
    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .child(kit::empty_state(icons::MEETING, "What’s on your mind?", "Ask about the conversation, your screen or your files. Answers also show in the overlay.").py(px(0.)))
        .child(div().mt(px(8.)).px(t::PAGE_PAD).flex().flex_wrap().justify_center().gap(px(8.)).children(examples))
        .when(!last.is_empty(), |d| d.child(div().mt(px(24.)).w_full().max_w(px(560.)).px(t::PAGE_PAD).flex().flex_col().gap(px(1.)).child(kit::category("Last meetings")).children(last)))
}

/// What the question goes with at the left, the field, the mode and "Ask AI" at the right. Where
/// the window is narrow the field has the first line for itself.
fn composer(view: &WorkspaceView, state: &AppState, ask_first: bool, wide: bool, cx: &mut Context<WorkspaceView>) -> Div {
    let (busy, screen) = (state.busy, state.use_screen_context);
    let entity = cx.entity();
    let tools = div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(4.))
        .child(kit::icon_button("ask-screenshot", icons::SCREENSHOT, "Ask from a screenshot").shortcut(state.setting("SCREENSHOT_HOTKEY")).disabled(busy).probe("askScreenshot").on_click(view.act(Action::Screenshot)))
        .child(
            kit::icon_button("ask-full-screenshot", icons::SCREEN, "Full screenshot")
                .shortcut(state.setting("FULL_SCREENSHOT_HOTKEY"))
                .disabled(busy)
                .probe("askFullScreenshot")
                .on_click(view.act(Action::FullScreenshot)),
        );
    let context = kit::switch("chat-screen", screen).tip(kit::Tip::new("Use screen context").line(if screen { "Your screen goes with every question." } else { "Only your words and the conversation are sent." })).probe("chatScreen");
    let context = if wide { context.label("Screen") } else { context.label("Use screen context") }.on_change(view.change(Action::SetScreenContext(!screen)));
    let field = div().flex_1().min_w_0().relative().child(kit::bare_area(&view.question)).child(probe("question"));
    let mode = div().flex_none().w(px(148.)).child(kit::select(&view.mode_select).compact().probe("modeSelect"));
    let send = if state.chat_active {
        kit::button("stop-chat", "Stop response").raised().icon(icons::STOP).probe("stopChat").on_click(view.act(Action::CancelChat))
    } else {
        let send = kit::button("submit-chat", "Ask AI");
        // It can be pressed when there is nothing to send, too: that leads to the field.
        let send = if ask_first { send.primary() } else { send.raised() };
        send.shortcut(state.setting("SCREEN_ASSIST_HOTKEY")).disabled(busy).probe("submitChat").on_click(move |_, window, cx| entity.update(cx, |v, cx| v.submit_question(window, cx)))
    };
    if wide {
        kit::composer().child(tools).child(field).child(context).child(mode).child(send)
    } else {
        kit::composer().flex_col().items_stretch().gap(px(8.)).child(field.px(px(4.))).child(div().flex().items_center().gap(px(12.)).child(tools).child(context).child(div().flex_1()).child(mode).child(send))
    }
}

#[cfg(test)]
mod tests {
    use super::{Top, asking, top};
    use crate::model::AppState;
    use crate::shots::base_state;
    use core::prelude::v1::test;

    fn listens(top: Option<Top>) -> Option<&'static str> {
        match top {
            Some(Top::Problem { listen, .. }) => listen,
            Some(Top::Ready) => Some("Listen"),
            None => None,
        }
    }

    #[test]
    fn the_bar_is_there_before_a_session_and_for_problems() {
        let mut s = base_state();
        assert_eq!(top(&s), Some(Top::Ready));
        (s.listening, s.session_started_at) = (true, Some(std::time::Instant::now()));
        assert_eq!(top(&s), None);
        s.listening = false;
        assert_eq!(top(&s), None, "paused");
        s.listen_problem = "The device is gone.".into();
        assert!(matches!(top(&s), Some(Top::Problem { title: Some("Listening stopped"), settings: false, listen: Some("Resume audio"), .. })));
        s.session_started_at = None;
        assert!(matches!(top(&s), Some(Top::Problem { title: Some("Listening did not start"), listen: Some("Listen"), .. })));
        // Without the key for speech nothing can listen; without the one of the agent it can.
        let mut s = AppState { configuration_error: "Add your API keys.".into(), ..base_state() };
        assert_eq!(listens(top(&s)), Some("Listen"));
        s.has_stt_key = false;
        assert!(matches!(top(&s), Some(Top::Problem { title: None, settings: true, listen: None, .. })));
    }

    #[test]
    fn only_one_button_is_the_main_one() {
        let mut s = base_state();
        assert!(!asking(&s, false, false) && asking(&s, true, false));
        s.use_screen_context = true;
        assert!(!asking(&s, false, false) && asking(&s, false, true));
        s.session_started_at = Some(std::time::Instant::now());
        assert!(asking(&s, false, false));
    }
}
