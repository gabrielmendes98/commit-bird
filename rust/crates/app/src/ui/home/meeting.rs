//! The Meeting page: the session at the top, the conversation, and the composer at the foot.
use gpui_kit::component::input::TextareaState;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{open_mode_editor, open_selected_mode};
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
}

/// The answer is there, or there will be none: then the question is in the field again, above
/// what was written meanwhile.
pub fn answered(v: &mut WorkspaceView, ok: bool, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let asked = v.page_state.conversation.update(cx, |chat, _| chat.asked.take());
    let Some(asked) = asked.filter(|asked| !ok && !asked.is_empty()) else { return };
    let written = fields::textarea_value(&v.question, cx);
    let text = if written.trim().is_empty() { asked } else { format!("{asked}\n\n{written}") };
    v.question.update(cx, |field, cx| field.set_value(text, window, cx));
}

/// "New chat", for the headers of Meeting and Saved meetings.
pub(super) fn new_chat_button(view: &WorkspaceView, state: &AppState, cx: &mut Context<WorkspaceView>) -> impl IntoElement + use<> {
    let (entity, _) = (cx.entity(), view);
    kit::icon_button("new-chat", icons::NEW_CHAT, "New chat").shortcut(state.setting("CLEAR_CHAT_HOTKEY")).disabled(state.busy).probe("newChat").on_click(move |_, window, cx| {
        entity.update(cx, |v, cx| {
            Store::dispatch(&v.store, Action::NewChat, cx);
            Store::dispatch(&v.store, Action::OpenPage(Page::Meeting), cx);
            v.question.update(cx, |q, cx| q.focus(window, cx));
        })
    })
}

pub fn meeting(view: &WorkspaceView, state: &AppState, window: &Window, cx: &mut Context<WorkspaceView>) -> Frame {
    let wide = window.viewport_size().width >= t::PEOPLE_FROM;
    let (for_edit, for_new) = (cx.entity(), cx.entity());
    let own_mode = state.active_mode().is_some_and(|mode| !mode.built_in);
    let edit_mode = kit::icon_button("edit-mode", icons::MODES, if own_mode { "Edit mode" } else { "Customize mode" }).probe("editMode").on_click(move |_, window, cx| {
        for_edit.update(cx, |v, cx| {
            open_selected_mode(v, false, window, cx);
            Store::dispatch(&v.store, Action::OpenPage(Page::Modes), cx);
        })
    });
    let new_mode = kit::icon_button("new-mode", icons::ADD, "New mode").probe("newMode").on_click(move |_, window, cx| {
        for_new.update(cx, |v, cx| {
            open_mode_editor(v, None, window, cx);
            Store::dispatch(&v.store, Action::OpenPage(Page::Modes), cx);
        })
    });
    let header = page_header(Page::Meeting).tool(edit_mode).tool(new_mode).tool(new_chat_button(view, state, cx));

    let chat = &view.page_state.conversation;
    let messages = if chat.read(cx).is_empty() {
        super::middle(kit::empty_state(icons::MEETING, "What’s on your mind?", "Ask about the conversation, your screen or your files. Your response will appear here and in the floating overlay.")).into_any_element()
    } else {
        chat.clone().into_any_element()
    };
    let warning = (!state.configuration_error.is_empty()).then(|| {
        let open = kit::button("banner-settings", "Open settings").raised().probe("bannerSettings").on_click(view.act(Action::OpenPage(Page::Settings)));
        div().flex_none().px(t::FLOAT).pt(t::FLOAT).child(kit::banner(Tone::Warn, state.configuration_error.clone()).action(open))
    });
    let body = super::fill(view, state, window)
        .children(warning)
        .child(div().flex_none().px(t::FLOAT).pt(t::FLOAT).child(session(view, state, wide)))
        .child(div().flex_1().min_h_0().relative().child(messages).child(probe("conversation")));
    Frame::new(header, body).foot(Some(super::foot(view, composer(view, state, wide, cx), cx)))
}

/// The state of the session, its clock, and what can be done with it. It has the same height in
/// every state: nothing moves when listening starts.
fn session(view: &WorkspaceView, state: &AppState, wide: bool) -> Div {
    let (listening, busy) = (state.listening, state.busy);
    let (title, description) = match (listening, state.live) {
        (true, true) => ("Listening to the conversation", "Ask for help at any point. Listening continues."),
        (true, false) => ("Recording a meeting clip", "Choose an action to stop and transcribe this clip."),
        _ => ("Ready for your next meeting", "Capture the conversation from your meeting app."),
    };
    let open = state.session_started_at.is_some();
    let capture = match (listening, state.live, open) {
        (true, true, _) => kit::button("capture", "End session").danger().icon(icons::END),
        (true, false, _) => kit::button("capture", "Stop recording").danger().icon(icons::STOP),
        (false, _, true) => kit::button("capture", "Resume audio").primary().icon(icons::PLAY),
        (false, _, false) => kit::button("capture", "Listen").primary().icon(icons::LISTEN),
    };
    let key = state.setting("HOTKEY");
    let capture = if wide { capture.shortcut(key) } else { capture.tip(kit::Tip::new("Start or end session").shortcut(key)) };
    // A narrow window has no room for two buttons with words.
    let other = open.then(|| {
        let (id, icon, label, action) = if listening { ("pause-session", icons::PAUSE, "Pause audio", Action::Pause) } else { ("end-session", icons::END, "End session", Action::EndSession) };
        if wide {
            kit::button(id, label).raised().icon(icon).disabled(busy).probe(id).on_click(view.act(action)).into_any_element()
        } else {
            kit::icon_button(id, icon, label).filled().disabled(busy).probe(id).on_click(view.act(action)).into_any_element()
        }
    });
    let ink = if listening { t::green_text() } else { t::help() };
    kit::composer()
        .h(px(64.))
        .child(
            div()
                .size(px(40.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(if listening { t::tag(t::green()) } else { t::secondary_raised() })
                .child(kit::icon(icons::AUDIO, 20.).text_color(ink)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().cut().type_heading().text_color(if listening { t::green_text() } else { t::strong() }).child(title))
                .child(div().cut().type_label().text_color(t::help()).child(description)),
        )
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(8.))
                .when_some(state.clock(), |d, clock| d.child(div().flex_none().mr(px(4.)).type_heading().text_color(t::text()).child(clock)))
                .children(other)
                .child(capture.disabled(busy).probe("capture").on_click(view.act(Action::Capture))),
        )
}

/// What the question goes with at the left, the field, the mode and "Ask AI" at the right. Where
/// the window is narrow the field has the first line for itself.
fn composer(view: &WorkspaceView, state: &AppState, wide: bool, cx: &mut Context<WorkspaceView>) -> Div {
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
        kit::button("submit-chat", "Ask AI").primary().shortcut(state.setting("SCREEN_ASSIST_HOTKEY")).disabled(busy).probe("submitChat").on_click(move |_, window, cx| entity.update(cx, |v, cx| v.submit_question(window, cx)))
    };
    if wide {
        kit::composer().child(tools).child(field).child(context).child(mode).child(send)
    } else {
        kit::composer().flex_col().items_stretch().gap(px(8.)).child(field.px(px(4.))).child(div().flex().items_center().gap(px(12.)).child(tools).child(context).child(div().flex_1()).child(mode).child(send))
    }
}
