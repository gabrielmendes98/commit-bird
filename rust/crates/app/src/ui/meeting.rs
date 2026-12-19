//! The Meeting page (the session, the question, the answer) and the Transcript page.
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::controller::{Action, Store};
use crate::model::{AppState, Page};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::kit::{self, Tone, icons};
use crate::ui::workspace::WorkspaceView;
use crate::ui::{markdown, pages};

/// The head of a card: a title at the left, buttons at the right, a line under it.
fn card_head(title: impl Into<SharedString>, tools: impl IntoElement) -> Div {
    div().h(px(48.)).pl(px(16.)).pr(px(8.)).flex().items_center().justify_between().gap(px(12.)).border_b_1().border_color(t::divider()).child(kit::section_title(title)).child(tools)
}

/// A card without padding of its own, for something with a [`card_head`].
fn plain_card() -> Div {
    div().mb(px(16.)).rounded(t::RADIUS_8).bg(t::card()).border_1().border_color(t::border_panel())
}

impl WorkspaceView {
    /// "New chat", for the headers of Meeting and Saved meetings.
    pub(super) fn new_chat_button(&self, state: &AppState, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let view = cx.entity();
        kit::icon_button("new-chat", icons::NEW_CHAT, "New chat").shortcut(state.setting("CLEAR_CHAT_HOTKEY")).disabled(state.busy).probe("newChat").on_click(move |_, window, cx| {
            view.update(cx, |v, cx| {
                Store::dispatch(&v.store, Action::NewChat, cx);
                Store::dispatch(&v.store, Action::OpenPage(Page::Meeting), cx);
                v.question.update(cx, |q, cx| q.focus(window, cx));
            })
        })
    }

    pub(super) fn meeting_page(&mut self, state: &AppState, cx: &mut Context<Self>) -> Div {
        div()
            .children((!state.configuration_error.is_empty()).then(|| {
                let open = kit::button("banner-settings", "Open settings").raised().on_click(self.act(Action::OpenPage(Page::Settings)));
                div().mb(px(16.)).child(kit::banner(Tone::Warn, state.configuration_error.clone()).action(open))
            }))
            .child(self.session_card(state))
            .child(self.ask_card(state, cx))
            .child(self.reply_card(state))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(kit::help("Something on your screen?").flex_1().min_w_0())
                    .child(kit::button("ask-screenshot", "Ask from a screenshot").quiet().icon(icons::SCREENSHOT).shortcut(state.setting("SCREENSHOT_HOTKEY")).disabled(state.busy).on_click(self.act(Action::Screenshot)))
                    .child(kit::button("ask-full-screenshot", "Full screenshot").quiet().icon(icons::SCREEN).shortcut(state.setting("FULL_SCREENSHOT_HOTKEY")).disabled(state.busy).on_click(self.act(Action::FullScreenshot))),
            )
    }

    /// The state of the session, its clock, and what can be done with it.
    fn session_card(&self, state: &AppState) -> Div {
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
        let ink = if listening { t::green_text() } else { t::help() };
        kit::card()
            .mb(px(16.))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(12.))
            .child(div().size(px(40.)).flex_none().flex().items_center().justify_center().rounded_full().bg(if listening { t::tag(t::green()) } else { t::secondary_raised() }).child(kit::icon(icons::AUDIO, 20.).text_color(ink)))
            .child(div().flex_1().min_w(px(260.)).flex().flex_col().gap(px(2.)).child(kit::section_title(title)).child(kit::help(description)))
            .child(
                // Below the words when the window is narrow.
                div()
                    .flex_none()
                    .ml_auto()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .when_some(state.clock(), |d, clock| d.child(div().flex_none().type_heading().text_color(t::text()).child(clock)))
                    .when(open, |d| {
                        d.child(if listening {
                            kit::button("pause-session", "Pause audio").raised().icon(icons::PAUSE).disabled(busy).on_click(self.act(Action::Pause))
                        } else {
                            kit::button("end-session", "End session").raised().icon(icons::END).disabled(busy).on_click(self.act(Action::EndSession))
                        })
                    })
                    .child(capture.shortcut(state.setting("HOTKEY")).disabled(busy).on_click(self.act(Action::Capture))),
            )
    }

    fn ask_card(&self, state: &AppState, cx: &mut Context<Self>) -> Div {
        let mode = state.active_mode();
        let (view, view_edit, view_ask) = (cx.entity(), cx.entity(), cx.entity());
        let new_mode = kit::button("new-mode", "New mode").quiet().icon(icons::ADD).on_click(move |_, window, cx| {
            view.update(cx, |v, cx| {
                pages::open_mode_editor(v, None, window, cx);
                Store::dispatch(&v.store, Action::OpenPage(Page::Modes), cx);
            })
        });
        let edit_mode = kit::button("edit-mode", if mode.is_some_and(|m| !m.built_in) { "Edit mode" } else { "Customize mode" }).quiet().icon(icons::EDIT).on_click(move |_, window, cx| {
            view_edit.update(cx, |v, cx| {
                pages::open_selected_mode(v, false, window, cx);
                Store::dispatch(&v.store, Action::OpenPage(Page::Modes), cx);
            })
        });
        let conversation = (!state.conversation.is_empty()).then(|| {
            div().id("conversation").mb(px(16.)).max_h(px(260.)).overflow_y_scroll().track_scroll(&self.page_state.conversation_scroll).flex().flex_col().children(state.conversation.iter().map(|turn| {
                div()
                    .flex_none()
                    .py(px(12.))
                    .border_b_1()
                    .border_color(t::divider())
                    .child(div().mb(px(4.)).type_label().font_weight(t::WEIGHT_NAME).text_color(t::strong()).child(turn.question.clone()))
                    .child(markdown::render_at(&turn.answer, 14., t::text().into()))
            }))
        });
        plain_card()
            .child(card_head(
                "Ask AI",
                div().flex().items_center().gap(px(4.)).child(edit_mode).child(new_mode).child(div().w(px(180.)).child(kit::select(&self.mode_select).compact())),
            ))
            .child(
                div()
                    .p(px(16.))
                    .children(conversation)
                    .child(kit::text_area(&self.question, 96.).label("Your question"))
                    .child(
                        div()
                            .mt(px(12.))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(kit::switch("chat-screen", state.use_screen_context).label("Use screen context").on_change(self.change(Action::SetScreenContext(!state.use_screen_context))))
                            .child(div().flex_1())
                            .when(state.chat_active, |d| d.child(kit::button("stop-chat", "Stop response").raised().icon(icons::STOP).on_click(self.act(Action::CancelChat))))
                            .child(
                                kit::button("submit-chat", "Ask AI")
                                    .primary()
                                    .shortcut(state.setting("SCREEN_ASSIST_HOTKEY"))
                                    .disabled(state.busy)
                                    .on_click(move |_, window, cx| view_ask.update(cx, |v, cx| v.submit_question(window, cx))),
                            ),
                    ),
            )
    }

    fn reply_card(&self, state: &AppState) -> Div {
        let busy = state.busy;
        let is_error = state.overlay.status == crate::model::Status::Error;
        let text = if is_error || (busy && !state.overlay.text.is_empty()) { state.overlay.text.clone() } else { state.latest_reply.clone() };
        let heading = if is_error {
            "Something needs attention"
        } else if busy {
            "Your copilot is working…"
        } else {
            "Your copilot’s response"
        };
        let has_code = state.latest_reply.contains("```");
        let tools = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .when(has_code, |d| d.child(kit::button("improve-solution", "Improve solution").quiet().icon(icons::IMPROVE).disabled(busy || state.conversation.is_empty()).on_click(self.act(Action::ImproveSolution))))
            .child(kit::button("copy-reply", "Copy response").quiet().icon(icons::COPY).disabled(state.latest_reply.is_empty()).on_click(self.act(Action::CopyReply)));
        plain_card().child(card_head(heading, tools)).child(div().p(px(16.)).min_h(px(72.)).child(if text.is_empty() {
            kit::help("Your response will appear here and in the floating overlay.").into_any_element()
        } else {
            markdown::render_at(&text, 16., t::text().into()).into_any_element()
        }))
    }

    pub(super) fn transcript_page(&mut self, state: &AppState, max_height: f32) -> Div {
        let text = state.transcript.trim().to_string();
        // `renderTranscript`: follow new speech unless the user scrolled up.
        if text != self.last_transcript {
            let scroll = &self.page_state.transcript_scroll;
            if f32::from(scroll.max_offset().y + scroll.offset().y) <= 48. {
                scroll.scroll_to_bottom();
            }
            self.last_transcript = text.clone();
        }
        if text.is_empty() {
            return div().child(kit::empty_state(
                icons::TRANSCRIPT,
                "Nothing heard yet",
                if state.live {
                    "Start listening from Meeting. Recognized speech will appear here and stay until the next meeting starts."
                } else {
                    "Cloud transcripts appear when you pause or stop recording."
                },
            ));
        }
        div().child(
            div()
                .id("transcript")
                .max_h(px(max_height))
                .overflow_y_scroll()
                .track_scroll(&self.page_state.transcript_scroll)
                .type_body()
                .text_color(t::text())
                .child(text),
        )
    }
}
