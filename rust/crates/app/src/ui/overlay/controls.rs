//! Popup controls live inside the overlay. A workspace menu would open in a
//! different window and could take focus away from the current call.
use super::*;
use crate::theme::TypeStyles as _;
use crate::model::{Page, ReplyEdit};
use crate::ui::overlay_kit::shortcut_chip;
use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;

fn base(id: &'static str) -> Stateful<Div> {
    div().id(id).relative().flex_none().h(px(32.)).min_w(px(32.))
        .flex().items_center().justify_center().gap(px(6.)).rounded(t::RADIUS_8)
        .text_size(px(13.)).line_height(px(18.)).font_weight(t::WEIGHT_BUTTON)
        .cursor_pointer().tab_index(0).child(overlay_probe(id))
}

fn button(id: &'static str) -> Stateful<Div> {
    base(id).text_color(t::help())
        .focus_visible(|s| s.bg(t::selected()).text_color(t::strong()))
        .hover(|s| s.bg(t::hover()).text_color(t::strong()))
        .active(|s| s.bg(t::hover_strong()))
}

fn icon(id: &'static str, name: IconName, label: &'static str) -> Stateful<Div> {
    button(id).child(kit::icon(name, 17.)).tooltip(move |window, cx| Tooltip::new(label).build(window, cx))
}

fn tool(id: &'static str, name: IconName, label: &'static str) -> Stateful<Div> {
    button(id).px(px(9.)).child(kit::icon(name, 15.)).child(label)
}

fn primary(id: &'static str, name: IconName, label: Option<&'static str>) -> Stateful<Div> {
    base(id).child(kit::icon(name, 17.)).when_some(label, |d, label| d.px(px(11.)).child(label)).bg(t::brand()).text_color(t::on_brand())
        .hover(|s| s.bg(t::brand_hover()).text_color(t::on_brand()))
        .focus_visible(|s| s.bg(t::brand_hover()).text_color(t::on_brand()))
}

fn selected(button: Stateful<Div>, on: bool) -> Stateful<Div> {
    button.when(on, |d| d.bg(t::mention()).text_color(t::brand()))
}

fn grip(cx: &Context<OverlayView>) -> Stateful<Div> {
    div().id("overlay-grip").relative().w(px(60.)).h(px(16.)).flex().justify_center().items_center()
        .cursor(CursorStyle::OpenHand)
        .on_mouse_down(MouseButton::Left, cx.listener(|this, event: &MouseDownEvent, _, _| this.drag = Some(event.position)))
        .child(div().w(px(31.)).h(px(3.)).rounded_full().bg(t::border())).child(overlay_probe("handle"))
}

fn mode_button(state: &AppState, cx: &Context<OverlayView>) -> Stateful<Div> {
    let name = state.active_mode().map(|m| m.title.clone()).unwrap_or_else(|| "General".into());
    button("mode").px(px(8.)).max_w(px(124.)).bg(t::hover())
        .child(div().min_w_0().cut().child(name))
        .child(kit::icon(icons::DOWN, 13.).flex_none())
        .on_click(cx.listener(|this, _, _, cx| {
            this.mode_menu_open = !this.mode_menu_open;
            this.more_open = false;
            cx.notify();
        }))
}

impl OverlayView {
    fn send(&self, action: Action) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static + use<> {
        let store = self.store.clone();
        move |_, _, cx| Store::dispatch(&store, action.clone(), cx)
    }

    fn menu_item(&self, id: &'static str, name: IconName, label: &'static str, action: Action, cx: &Context<Self>) -> Stateful<Div> {
        tool(id, name, label).on_click(cx.listener(move |this, _, _, cx| {
            this.more_open = false;
            this.act(action.clone(), cx);
            cx.notify();
        }))
    }

    fn more(&self, cx: &Context<Self>) -> Stateful<Div> {
        selected(icon("overlayMore", icons::MORE, "More and layout"), self.more_open)
            .on_click(cx.listener(|this, _, _, cx| {
                this.more_open = !this.more_open;
                this.mode_menu_open = false;
                cx.notify();
            }))
    }

    fn close_overlay(&self, cx: &Context<Self>) -> Stateful<Div> {
        icon("closeOverlay", icons::CLOSE, "Close overlay (Esc)")
            .on_click(cx.listener(|this, _, _, cx| {
                this.mode_menu_open = false;
                this.more_open = false;
                this.act(Action::DismissOverlay, cx);
            }))
    }

    fn collapse(&self, cx: &Context<Self>) -> Stateful<Div> {
        icon("collapseOverlay", icons::COLLAPSE, "Collapse").on_click(cx.listener(|this, _, window, cx| {
            this.collapsed = true;
            this.mode_menu_open = false;
            this.more_open = false;
            window.focus(&this.focus, cx);
            cx.notify();
        }))
    }

    pub(super) fn full_transcript(&self) -> Stateful<Div> {
        tool("fullTranscript", icons::OPEN, "Open full transcript").on_click(self.send(Action::OpenPage(Page::Transcript)))
    }

    fn transcript_switch(&self, cx: &Context<Self>) -> Stateful<Div> {
        selected(icon("toggleTranscript", icons::TRANSCRIPT, "Transcript"), self.transcript_open)
            .on_click(cx.listener(|this, _, _, cx| {
                this.transcript_open = !this.transcript_open;
                this.more_open = false;
                this.mode_menu_open = false;
                cx.notify();
            }))
    }

    fn live(&self, state: &AppState, compact: bool) -> Div {
        let (status, action, hint) = if state.listening {
            (state.capture_label(), icons::PAUSE, "Pause audio")
        } else if state.session_open() {
            (state.capture_label(), icons::PLAY, "Resume audio")
        } else if let Some(source) = state.heard_elsewhere().filter(|s| !s.over && state.overlay.status != Status::Error) {
            (if source.room { "Voice room" } else { "Meeting agent" }, icons::LISTEN, "Start local listening")
        } else {
            (state.overlay.label.as_deref().unwrap_or_else(|| state.overlay.status.label()), icons::LISTEN, "Start listening")
        };
        div().flex().items_center().gap(px(7.)).min_w_0()
            .when(state.listening, |d| d.child(div().w(px(48.)).h(px(22.)).flex_none().child(self.waveform.clone())))
            .when(!compact || !state.listening || state.listening_status.warning(), |d| d.child(div().cut().text_size(px(13.)).font_weight(t::WEIGHT_NAME)
                .text_color(if state.session_open() { state.capture_health().color() } else if state.overlay.status == Status::Error { t::red_text() } else { t::strong() })
                .child(status.to_owned())))
            .children(state.clock().map(|clock| kit::small(clock).text_color(state.capture_health().color()).flex_none()))
            .when(!state.stealth, |d| d.child(icon("overlayAudio", action, hint)
                .when(!state.session_open(), |b| b.bg(t::mention()).text_color(t::brand()))
                .on_click(self.send(Action::OverlayAudio))))
    }

    pub(super) fn header(&self, state: &AppState, mini: bool, cx: &Context<Self>) -> Div {
        let bird = img(crate::assets::brand_bird()).size(px(27.));
        let narrow = mini || self.layout == OverlayLayout::Sidecar;
        div().relative().flex_none().flex().items_center().h(px(54.))
            .gap(px(if narrow { 5. } else { 9. })).px(px(if narrow { 9. } else { 12. }))
            .bg(t::input()).border_b_1().border_color(t::divider()).child(overlay_probe("header"))
            .child(if state.stealth {
                bird.into_any_element()
            } else {
                button("settings").child(bird).tooltip(|w, cx| Tooltip::new("Open settings").build(w, cx))
                    .on_click(self.send(Action::OpenPage(Page::Settings))).into_any_element()
            })
            .child(div().flex_none().w(px(1.)).h(px(18.)).bg(t::border()))
            .child(self.live(state, mini || (narrow && state.listening)))
            .child(div().flex_1().relative().h(px(24.)).child(overlay_probe("headerGap")))
            .when(!state.stealth && !mini, |d| {
                d.when(self.layout == OverlayLayout::Glance && !state.session_open(), |d| d.child(mode_button(state, cx)))
                    .child(div().flex().items_center().gap(px(2.)).child(self.transcript_switch(cx)).child(self.more(cx)).child(self.collapse(cx)))
            })
            .when(mini, |d| d.child(button("expandOverlay").px(px(7.)).text_color(t::brand())
                .child("Expand").on_click(cx.listener(|this, _, _, cx| {
                    this.collapsed = false;
                    cx.notify();
                }))))
            .when(!state.stealth, |d| d.child(self.close_overlay(cx)))
            .when(!state.stealth, |d| d.child(div().absolute().top_0().left_0().right_0().flex().justify_center().child(grip(cx))))
    }

    pub(super) fn composer(&self, state: &AppState, cx: &Context<Self>) -> Div {
        let send = primary("sendOverlay", icons::SUBMIT, None)
            .tooltip(|w, cx| Tooltip::new("Ask Commit Bird").build(w, cx))
            .when(state.busy, |d| d.opacity(0.45))
            .when(!state.busy, |d| d.on_click(cx.listener(|this, _, window, cx| {
                this.submit(this.composer.clone(), window, cx)
            })));
        let screen = selected(icon("screen", icons::DESKTOP, "Include screen with question"), state.use_screen_context)
            .on_click(self.send(Action::SetScreenContext(!state.use_screen_context)));
        div().flex_none().px(px(12.)).pb(px(12.)).pt(px(4.)).child(
            div().flex().items_center().gap(px(6.)).p(px(6.)).rounded(t::RADIUS_12)
                .bg(t::input()).border_1().border_color(t::border()).child(screen)
                .child(div().relative().flex_1().min_w_0().child(overlay_probe("composer"))
                    .child(Input::new(&self.composer).appearance(false).px(px(0.)).py(px(0.))
                        .text_size(px(14.)).line_height(px(22.)).h(px(30.))))
                .child(if state.chat_active {
                    tool("stopOverlay", icons::STOP, "Stop").on_click(self.send(Action::CancelChat))
                } else { send })
        )
    }

    fn save(&self, state: &AppState) -> Stateful<Div> {
        let saved = state.saved_answers.as_ref().ok().and_then(|answers| answers.find(state.displayed_reply()));
        if let Some(saved) = saved {
            selected(tool("unsaveOverlay", icons::CHECK, "Saved"), true).on_click(self.send(Action::RemoveSavedAnswer(saved.id.clone())))
        } else {
            tool("saveOverlay", icons::SAVED, "Save").on_click(self.send(Action::SaveReply))
        }
    }

    fn shorten(&self, state: &AppState, cx: &Context<Self>) -> Stateful<Div> {
        if matches!(state.reply_edit, ReplyEdit::Shortening) {
            tool("stopShorteningOverlay", icons::STOP, "Stop shortening").on_click(self.send(Action::CancelChat))
        } else if state.displayed_reply() != state.latest_reply {
            self.menu_item("restoreOverlay", icons::RESET, "Restore", Action::ShortenReply, cx)
        } else {
            self.menu_item("shortenOverlay", icons::IMPROVE, "Shorten", Action::ShortenReply, cx)
        }
    }

    pub(super) fn actions(&self, state: &AppState, text: &str, cx: &Context<Self>) -> Div {
        let current = content::current(state) && !self.previous;
        let shortening = matches!(state.reply_edit, ReplyEdit::Shortening);
        div().flex().flex_none().h(px(40.)).items_center().px(px(12.)).gap(px(3.))
            .when(current && (!state.busy || shortening), |d| d.child(self.shorten(state, cx)))
            .when(current && !state.busy, |d| d.child(self.save(state)))
            .when(self.previous && !self.more_open, |d| d.child(tool("latestOverlay", icons::FORWARD, "Latest reply")
                .on_click(cx.listener(|this, _, _, cx| { this.previous = false; this.cue = 0; this.more_open = false; cx.notify(); }))))
            .when(current && !state.busy && text.contains("```"), |d| d.child(self.menu_item("improveOverlay", icons::CODE, "Improve", Action::ImproveSolution, cx)))
            .child(div().flex_1())
            .child(icon("copyOverlay", icons::COPY, "Copy answer").on_click(self.send(Action::CopyText(text.to_string()))))
    }

    pub(super) fn cue_controls(&self, state: &AppState, cx: &Context<Self>) -> Div {
        let mut row = div().flex().items_center().justify_center().gap(px(6.)).flex_wrap().px(px(12.)).py(px(8.))
            .rounded(px(26.)).border_1().border_color(t::border()).bg(t::chrome())
            .child(self.live(state, false))
            .child(div().h(px(18.)).w(px(1.)).bg(t::border()))
            .child(primary("cueAsk", icons::MEETING, Some(if self.asking { "Close" } else { "Ask" })).rounded(px(18.))
                .on_click(cx.listener(|this, _, w, cx| {
                    if this.asking { this.asking = false; w.focus(&this.focus, cx); cx.notify(); }
                    else { this.focus_composer(w, cx); }
                })));
        if state.chat_active && !self.asking {
            row = row.child(tool("stopOverlay", icons::STOP, "Stop").on_click(self.send(Action::CancelChat)));
        } else if matches!(state.reply_edit, ReplyEdit::Shortening) {
            row = row.child(self.shorten(state, cx));
        } else if !state.busy && content::current(state) && !self.previous {
            row = row.child(self.save(state));
        }
        div().pt(px(10.)).flex().flex_none().justify_center().child(row.child(self.more(cx)).child(self.collapse(cx)))
    }

    pub(super) fn pages(&self, count: usize, cx: &Context<Self>) -> Div {
        let arrow = |forward| {
            let (name, symbol, hint) = if forward { ("nextCue", icons::RIGHT, "Next cue") } else { ("prevCue", icons::PREVIOUS, "Previous cue") };
            icon(name, symbol, hint).on_click(cx.listener(move |this, _, _, cx| {
                this.cue = if forward { (this.cue + 1) % count } else { (this.cue + count - 1) % count };
                this.reply_scroll.set_offset(point(px(0.), px(0.)));
                cx.notify()
            }))
        };
        div().flex().flex_none().h(px(40.)).items_center().justify_center().gap(px(9.))
            .child(arrow(false)).child(kit::help(format!("{} / {count}", self.cue + 1))).child(arrow(true))
    }

    pub(super) fn cue_mark(&self, cx: &Context<Self>) -> Div {
        div().flex_none().relative().h(px(48.)).flex().justify_center().items_end()
            .child(img(crate::assets::brand_bird()).size(px(30.)))
            .child(div().absolute().top_0().child(grip(cx)))
            .child(div().absolute().top(px(8.)).right(px(10.)).child(self.close_overlay(cx)))
    }

    pub(super) fn drawer(&self, state: &AppState, max: f32, cx: &Context<Self>) -> Stateful<Div> {
        let row = || div().flex().flex_wrap().items_center().gap(px(4.));
        let mut panel = div().flex().flex_col().gap(px(10.)).p(px(12.));
        if self.mode_menu_open {
            let choices = state.modes.iter().map(|mode| {
                let id = mode.id.clone();
                div().id(SharedString::from(format!("overlay-mode-{id}"))).px(px(10.)).py(px(7.)).max_w_full()
                    .cursor_pointer().rounded(t::RADIUS_8).text_size(px(13.)).tab_index(0)
                    .focus_visible(|s| s.bg(t::selected())).hover(|s| s.bg(t::hover()))
                    .when(id == state.selected_mode, |d| d.bg(t::mention()).text_color(t::brand()))
                    .child(div().cut().child(mode.title.clone())).on_click(cx.listener(move |this, _, _, cx| {
                        this.mode_menu_open = false;
                        this.act(Action::ChooseMode(id.clone()), cx);
                        cx.notify();
                    }))
            });
            panel = panel.child(row().child(kit::section_title("Meeting mode")).child(div().flex_1())
                .child(icon("closeModes", icons::CLOSE, "Close modes").on_click(cx.listener(|this, _, _, cx| {
                    this.mode_menu_open = false;
                    cx.notify();
                })))).child(row().children(choices));
        } else {
            let layouts = LAYOUTS.map(|(choice, label, id)| {
                let current = self.layout == choice;
                selected(button(id).px(px(10.)).when(current, |b| b.child(kit::icon(icons::CHECK, 15.))).child(label), current)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.more_open = false;
                        this.act(Action::SetOverlayLayout(choice), cx);
                        cx.notify();
                    }))
            });
            let mut actions = row()
                .when(self.layout != OverlayLayout::Glance || state.session_open(), |d| d.child(mode_button(state, cx)))
                .child(selected(self.menu_item("protect", icons::LOCK, "Protect", Action::ToggleScreenShareProtection, cx), state.screen_share_protection))
                .when(state.session_open(), |d| d.child(self.menu_item("overlayEnd", icons::END, "End session", Action::EndSession, cx)));
            if !state.busy && content::current(state) {
                if self.layout == OverlayLayout::CueStrip {
                    actions = actions.child(self.actions(state, if self.previous { self.previous_text(state) } else { state.displayed_reply() }, cx));
                }
                if state.conversation.len() > 1 {
                    let label = if self.previous { "Latest reply" } else { "Previous reply" };
                    actions = actions.child(tool("previousReply", icons::BACK, label).on_click(cx.listener(|this, _, _, cx| {
                        this.previous = !this.previous;
                        this.cue = 0;
                        this.more_open = false;
                        cx.notify();
                    })));
                }
                if !self.previous && !state.displayed_reply().contains("```") {
                    actions = actions.child(self.menu_item("improveOverlay", icons::IMPROVE, "Improve", Action::ImproveSolution, cx));
                }
            }
            let pages = row()
                .child(self.menu_item("workspace", icons::OPEN, "Open workspace", Action::OpenWorkspace, cx))
                .child(self.menu_item("overlayHistory", icons::SAVED, "History", Action::OpenPage(Page::History), cx))
                .child(self.menu_item("overlayModes", icons::MODES, "Modes & files", Action::OpenPage(Page::Modes), cx))
                .child(self.menu_item("overlayNewChat", icons::NEW_CHAT, "New chat", Action::NewChat, cx))
                .child(self.menu_item("overlayHide", icons::STEALTH, "Hide widget", Action::DismissOverlay, cx));
            let keys = [
                ("Listen", "HOTKEY"), ("Ask AI", "SCREEN_ASSIST_HOTKEY"), ("Improve", "IMPROVE_SOLUTION_HOTKEY"),
                ("Screenshot", "SCREENSHOT_HOTKEY"), ("Full screenshot", "FULL_SCREENSHOT_HOTKEY"),
                ("Show / hide", "OVERLAY_TOGGLE_HOTKEY"), ("Stealth", "STEALTH_HOTKEY"),
            ];
            let shortcuts = keys.into_iter().filter_map(|(name, key)| {
                let value = state.setting(key);
                (!value.is_empty()).then(|| div().flex().gap(px(6.)).items_center().px(px(4.))
                    .child(kit::small(name)).child(kit::small(shortcut_chip(&value)).px(px(5.)).py(px(2.)).rounded(px(5.)).bg(t::hover())))
            });
            panel = panel.child(kit::small("Overlay layout").pl(px(6.)))
                .child(row().children(layouts)).child(kit::divider()).child(actions)
                .child(pages).child(kit::divider()).child(row().children(shortcuts));
        }
        div().id(if self.mode_menu_open { "overlay-mode-list" } else { "overlay-tools" })
            .flex_none().max_h(px(max)).overflow_y_scroll().child(panel)
    }
}
