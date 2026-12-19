//! The Meeting page: the conversation, the composer at the foot, and before a session "Listen" at
//! the top. Without a key for the agent the composer says that it waits for one.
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
    /// Listening stopped, or did not start: the answer is to try again.
    Stopped { title: &'static str, text: String, listen: Option<&'static str> },
    /// Something is missing in Settings.
    Setup(String),
}

/// No answer can come: there is no key for the agent. Then the composer says what is missing.
fn waits(state: &AppState) -> bool {
    !state.has_agent_key && !state.configuration_error.is_empty()
}

fn top(state: &AppState) -> Option<Top> {
    let open = state.session_open();
    if !state.listen_problem.is_empty() {
        let title = if open { "Listening stopped" } else { "Listening did not start" };
        let listen = (!state.listening && state.has_stt_key).then_some(if open { "Resume audio" } else { "Listen" });
        Some(Top::Stopped { title, text: state.listen_problem.clone(), listen })
    } else if waits(state) {
        None
    } else if !state.configuration_error.is_empty() {
        Some(Top::Setup(state.configuration_error.clone()))
    } else {
        (!open).then_some(Top::Ready)
    }
}

/// "Listen" is among the tools of the header while no bar at the top has it: something is missing
/// in Settings, but not the key for speech.
fn listen_in_header(state: &AppState) -> bool {
    state.has_stt_key && !state.session_open() && (waits(state) || !state.configuration_error.is_empty()) && state.listen_problem.is_empty()
}

/// What may be sent now, and if "Ask AI" is the one main button of the page. Before a session
/// that is "Listen", until something is written.
fn asking(state: &AppState, written: bool, messages: bool) -> bool {
    written || state.session_started_at.is_some() || (state.use_screen_context && messages)
}

pub(super) fn ask_first(view: &WorkspaceView, state: &AppState, cx: &App) -> bool {
    asking(state, !fields::textarea_value(&view.question, cx).trim().is_empty(), !view.page_state.conversation.read(cx).is_empty())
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
    let mut header = page_header(Page::Meeting);
    if listen_in_header(state) {
        header = header.tool(kit::icon_button("capture", icons::LISTEN, "Listen").shortcut(state.setting("HOTKEY")).disabled(state.busy).probe("capture").on_click(view.act(Action::Capture)));
    }
    let header = header.tool(edit_mode).tool(new_chat_button(state, cx));

    let chat = &view.page_state.conversation;
    let messages = !chat.read(cx).is_empty();
    let ask_first = ask_first(view, state, cx);
    let top = top(state).map(|top| top_bar(view, state, top, !ask_first, wide));
    let content = if messages { chat.clone().into_any_element() } else { super::middle(start(cx)).into_any_element() };
    let body = super::fill(view, state, window).children(top).child(div().flex_1().min_h_0().relative().child(content).child(probe("conversation")));
    Frame::new(header, body).foot(Some(super::foot(view, composer(view, state, ask_first, wide, cx), cx)))
}

fn top_bar(view: &WorkspaceView, state: &AppState, top: Top, main: bool, wide: bool) -> Div {
    let key = state.setting("HOTKEY");
    let capture = |label| {
        let button = kit::button("capture", label).icon(if state.session_open() { icons::PLAY } else { icons::LISTEN }).disabled(state.busy).probe("capture").on_click(view.act(Action::Capture));
        let button = if main { button.primary() } else { button.raised() };
        if wide { button.shortcut(key.clone()) } else { button.tip(kit::Tip::new("Start or end session").shortcut(key.clone())) }
    };
    match top {
        Top::Ready => ready_line().child(capture("Listen")),
        Top::Stopped { title, text, listen } => kit::header_line(icons::WARNING, Some(Tone::Warn), title, text)
            // Trying again can fail for what is missing in Settings; the composer says the rest.
            .when(!state.configuration_error.is_empty() && !waits(state), |d| d.child(open_settings(view, false)))
            .when_some(listen, |d, label| d.child(capture(label))),
        Top::Setup(text) => kit::header_line(icons::WARNING, Some(Tone::Warn), "", text).child(open_settings(view, main)),
    }
}

/// The answer to what is missing in Settings.
fn open_settings(view: &WorkspaceView, main: bool) -> kit::Button {
    let button = kit::button("banner-settings", "Open settings").probe("bannerSettings").on_click(view.act(Action::OpenPage(Page::Settings)));
    if main { button.primary() } else { button.raised() }
}

/// `kit::header_line` with its second line in the grey of what only explains.
fn ready_line() -> Div {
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
        .bg(t::panel())
        .child(kit::icon(icons::AUDIO, 20.).flex_none().text_color(t::help()))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().type_label().font_weight(t::WEIGHT_NAME).text_color(t::strong()).child("Ready for your next meeting"))
                .child(kit::help("Capture the conversation from your meeting app.")),
        )
}

const EXAMPLES: [&str; 3] = ["What should I say next?", "Summarize what was said", "Explain what is on my screen"];

/// As wide as the sentence of `kit::empty_state` can be, for everything on an empty page.
const START: Pixels = px(440.);

/// A page without messages: questions to begin with. The last meetings are in the sidebar.
fn start(cx: &mut Context<WorkspaceView>) -> Div {
    let entity = cx.entity();
    let examples = EXAMPLES.into_iter().enumerate().map(|(n, question)| {
        let entity = entity.clone();
        kit::button(("example", n), question).raised().full().probe(format!("example{n}")).on_click(move |_, window, cx| {
            entity.update(cx, |v, cx| {
                v.question.update(cx, |field, cx| {
                    field.set_value(question, window, cx);
                    field.focus(window, cx);
                });
                cx.notify();
            })
        })
    });
    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .child(kit::empty_state(icons::MEETING, "What’s on your mind?", "Ask about the conversation, your screen or your files. Answers also show in the overlay.").py(px(0.)))
        .child(div().mt(px(8.)).w_full().max_w(START).flex().flex_col().gap(px(8.)).children(examples))
}

/// What the question goes with at the left, the field, the mode and "Ask AI" at the right. Where
/// the window is narrow the field has the first line for itself. While it waits for a key it says so
/// in the place of the field, and "Open settings" stands for "Ask AI".
fn composer(view: &WorkspaceView, state: &AppState, ask_first: bool, wide: bool, cx: &mut Context<WorkspaceView>) -> Div {
    let (busy, screen, waits) = (state.busy, state.use_screen_context, waits(state));
    // They send a picture to the agent at once.
    let blocked = waits.then_some("It needs an API key.");
    let entity = cx.entity();
    let tools = div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(4.))
        .child(kit::icon_button("ask-screenshot", icons::SCREENSHOT, "Ask from a screenshot").shortcut(state.setting("SCREENSHOT_HOTKEY")).disabled(busy).blocked(blocked).probe("askScreenshot").on_click(view.act(Action::Screenshot)))
        .child(
            kit::icon_button("ask-full-screenshot", icons::SCREEN, "Full screenshot")
                .shortcut(state.setting("FULL_SCREENSHOT_HOTKEY"))
                .disabled(busy)
                .blocked(blocked)
                .probe("askFullScreenshot")
                .on_click(view.act(Action::FullScreenshot)),
        );
    let context = kit::switch("chat-screen", screen).tip(kit::Tip::new("Use screen context").line(if screen { "Your screen goes with every question." } else { "Only your words and the conversation are sent." })).probe("chatScreen");
    let context = if wide { context.label("Screen") } else { context.label("Use screen context") }.on_change(view.change(Action::SetScreenContext(!screen)));
    // Words can be written meanwhile, and the field keeps the keyboard. While it is empty the reason
    // lies over it.
    let reason = (waits && fields::textarea_value(&view.question, cx).is_empty()).then(|| state.configuration_error.clone());
    let field = div()
        .flex_1()
        .min_w_0()
        .relative()
        .child(div().in_middle().when(reason.is_some(), |d| d.opacity(0.)).child(kit::bare_area(&view.question)))
        .when_some(reason, |d, reason| {
            let sign = kit::icon(icons::WARNING, 20.).flex_none().text_color(Tone::Warn.ink());
            d.child(div().absolute().top_0().left_0().size_full().flex().items_center().gap(px(8.)).child(sign).child(kit::help(reason)))
        })
        .child(probe("question"));
    let mode = div().flex_none().w(px(148.)).child(kit::select(&view.mode_select).compact().probe("modeSelect"));
    let send = if state.chat_active {
        kit::button("stop-chat", "Stop response").raised().icon(icons::STOP).probe("stopChat").on_click(view.act(Action::CancelChat))
    } else if waits {
        open_settings(view, true)
    } else {
        let send = kit::button("submit-chat", "Ask AI");
        // It can be pressed when there is nothing to send, too: that leads to the field.
        let send = if ask_first { send.primary() } else { send.raised() };
        send.shortcut(state.setting("SCREEN_ASSIST_HOTKEY")).disabled(busy).probe("submitChat").on_click(move |_, window, cx| entity.update(cx, |v, cx| v.submit_question(window, cx)))
    };
    if wide {
        kit::composer().child(tools).child(field).when(!waits, |d| d.child(context).child(mode)).child(send)
    } else {
        kit::composer().flex_col().items_stretch().gap(px(8.)).child(field.px(px(4.))).child(div().flex().items_center().gap(px(12.)).child(tools).when(!waits, |d| d.child(context)).child(div().flex_1()).when(!waits, |d| d.child(mode)).child(send))
    }
}

#[cfg(test)]
mod tests {
    use super::{Top, asking, listen_in_header, top, waits};
    use crate::model::AppState;
    use crate::shots::base_state;
    use core::prelude::v1::test;

    /// The places that have "Listen" or "Resume audio": there is never more than one.
    fn listens(state: &AppState) -> Vec<&'static str> {
        let bar = match top(state) {
            Some(Top::Stopped { listen, .. }) => listen,
            Some(Top::Ready) => Some("Listen"),
            Some(Top::Setup(_)) | None => None,
        };
        bar.into_iter().chain(listen_in_header(state).then_some("in the header")).collect()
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
        assert!(matches!(top(&s), Some(Top::Stopped { title: "Listening stopped", listen: Some("Resume audio"), .. })));
        s.session_started_at = None;
        assert!(matches!(top(&s), Some(Top::Stopped { title: "Listening did not start", listen: Some("Listen"), .. })));
        assert_eq!(listens(&s), ["Listen"]);
    }

    #[test]
    fn without_a_key_the_app_says_so_in_one_place_and_does_what_it_can() {
        // Without the key of the agent the composer waits, and it can still listen.
        let mut s = AppState { configuration_error: "Add your API keys.".into(), has_agent_key: false, ..base_state() };
        assert!(waits(&s) && top(&s).is_none());
        assert_eq!(listens(&s), ["in the header"]);
        (s.listening, s.session_started_at) = (true, Some(std::time::Instant::now()));
        assert!(waits(&s) && top(&s).is_none() && listens(&s).is_empty(), "in a session");
        (s.listening, s.listen_problem) = (false, "The device is gone.".into());
        assert_eq!(listens(&s), ["Resume audio"]);
        // Without the key for speech questions can be asked, and nothing can listen.
        let mut s = AppState { configuration_error: "Add your API keys.".into(), has_stt_key: false, ..base_state() };
        assert!(!waits(&s) && matches!(top(&s), Some(Top::Setup(_))) && listens(&s).is_empty());
        // Both keys are there, and the settings could not be read.
        s.has_stt_key = true;
        assert!(!waits(&s) && matches!(top(&s), Some(Top::Setup(_))));
        assert_eq!(listens(&s), ["in the header"]);
        // Without both there is one place that says it.
        (s.has_stt_key, s.has_agent_key) = (false, false);
        assert!(waits(&s) && top(&s).is_none() && listens(&s).is_empty());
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
