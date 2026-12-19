//! The floating overlay: `src/overlay/index.html`, `overlay.css` and `overlay.js`.
use std::time::Duration;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::controller::{Action, AskTarget, Store, StoreEvent};
use crate::model::Status;
use crate::theme as t;
use crate::ui::probe::overlay_probe;
use crate::ui::{overlay_kit, overlay_markdown};

/// The Improve solution bar: one 17 px line with 1 px above and below.
const IMPROVE_HEIGHT: f32 = 19.;

pub struct OverlayView {
    store: Entity<Store>,
    composer: Entity<InputState>,
    transcript_open: bool,
    more_open: bool,
    mode_menu_open: bool,
    focus: FocusHandle,
    /// Where in the window the handle was grabbed, while it is being dragged.
    drag: Option<Point<Pixels>>,
    /// Natural height of the card plus its margins, measured at the last paint.
    pub content_height: f32,
    /// Height of everything in the card except the reply.
    others_height: f32,
    /// The measured height includes the Improve solution bar.
    improve_measured: bool,
    pub reply_scroll: ScrollHandle,
    transcript_scroll: ScrollHandle,
    last_reply: String,
    last_transcript: String,
    /// Paint the backdrop colour behind the card (reference stills only).
    pub backdrop: bool,
    /// `overlayMaxHeight()`: 55% of the work area.
    pub max_height: f32,
    _subscriptions: Vec<Subscription>,
}

impl OverlayView {
    pub fn new(store: Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let composer = cx.new(|cx| InputState::new(window, cx).placeholder("Ask anything about your screen…"));
        let subs = vec![
            cx.observe(&store, |_, _, cx| cx.notify()),
            cx.subscribe_in(&store, window, |this, _, event: &StoreEvent, window, cx| match event {
                StoreEvent::ChatDone { question, ok: true } => {
                    let current = this.composer.read(cx).value().to_string();
                    if &current == question {
                        this.clear_composer(window, cx);
                    }
                }
                StoreEvent::NewChat => this.clear_composer(window, cx),
                StoreEvent::FocusComposer => this.focus_composer(window, cx),
                StoreEvent::AskShortcut(AskTarget::Overlay) => {
                    let input = this.composer.clone();
                    this.submit(input, window, cx);
                }
                StoreEvent::ScrollOverlay(distance) => {
                    this.scroll_reply(*distance);
                    cx.notify();
                }
                _ => {}
            }),
            cx.subscribe_in(&composer, window, |this, input, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.submit(input.clone(), window, cx);
                }
            }),
        ];
        // Tick the session clock.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(1000)).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
        .detach();
        Self {
            store,
            composer,
            transcript_open: false,
            more_open: false,
            mode_menu_open: false,
            focus: cx.focus_handle(),
            drag: None,
            content_height: 0.,
            others_height: 0.,
            improve_measured: false,
            reply_scroll: ScrollHandle::new(),
            transcript_scroll: ScrollHandle::new(),
            last_reply: String::new(),
            last_transcript: String::new(),
            backdrop: false,
            max_height: {
                let (_, _, _, h) = crate::win::work_area_at(0, 0);
                (h as f32 / window.scale_factor() * 0.55).round()
            },
            _subscriptions: subs,
        }
    }

    pub fn set_more_open(&mut self, open: bool) {
        self.more_open = open;
    }

    pub fn open_transcript(&mut self, open: bool) {
        self.transcript_open = open;
    }

    pub fn focus_composer(&self, window: &mut Window, cx: &mut App) {
        self.composer.update(cx, |input, cx| input.focus(window, cx));
    }

    pub fn clear_composer(&self, window: &mut Window, cx: &mut App) {
        self.composer.update(cx, |input, cx| input.set_value("", window, cx));
    }

    pub fn scroll_reply(&self, distance: f32) {
        let offset = self.reply_scroll.offset();
        self.reply_scroll.set_offset(point(offset.x, offset.y - px(distance)));
    }

    /// `overlay-ask` submit handler in overlay.js.
    pub fn submit(&mut self, input: Entity<InputState>, window: &mut Window, cx: &mut Context<Self>) {
        let question = input.read(cx).value().to_string();
        let (screen, started) = {
            let s = &self.store.read(cx).state;
            (s.use_screen_context, s.session_started_at.is_some())
        };
        if question.trim().is_empty() && !screen && !started {
            input.update(cx, |i, cx| i.focus(window, cx));
            return;
        }
        let _ = window;
        self.act(Action::Chat { question, screen, smart: false }, cx);
    }

    fn act(&self, action: Action, cx: &mut Context<Self>) {
        Store::dispatch(&self.store, action, cx);
    }
}

/// The "•••" summary of `.widget-more`.
fn more_button(cx: &mut Context<OverlayView>) -> Stateful<Div> {
    div()
        .id("overlay-more")
        .px(px(8.))
        .py(px(6.))
        .rounded(px(7.))
        .bg(rgba(0xffffff09))
        .text_color(rgb(0xc6c1bd))
        .cursor_pointer()
        .hover(|s| s.bg(rgba(0xffffff10)))
        .on_click(cx.listener(|this, _, _, cx| {
            this.more_open = !this.more_open;
            cx.notify()
        }))
        .child("•••")
}

fn tool_button_owned(id: SharedString, label: String, pressed: bool) -> Stateful<Div> {
    div()
        .id(id)
        .px(px(7.))
        .py(px(6.))
        .rounded(px(7.))
        .text_color(if pressed { rgb(0xa6d4f3) } else { rgb(0xdbd7d3) })
        .when(pressed, |d| d.bg(rgba(0x67b6e818)))
        .cursor_pointer()
        .hover(|s| s.bg(rgba(0xffffff10)))
        .child(label)
}

fn pill_colors(status: Status) -> (Rgba, Option<Rgba>) {
    match status {
        Status::Recording => (rgb(0xffd4d4), Some(rgba(0xdc323247))),
        Status::Transcribing | Status::Thinking => (rgb(0xd7e6ff), Some(rgba(0x5c85ff47))),
        Status::Answer => (rgb(0xe7eeff), Some(rgba(0x8eabff2e))),
        Status::Error => (rgb(0xffe0c2), Some(rgba(0xc86e144d))),
        _ => (rgb(0xe6e8f2), None),
    }
}

fn border_color(status: Status) -> Rgba {
    match status {
        Status::Recording => rgba(0xff606073),
        Status::Transcribing | Status::Thinking | Status::Answer => rgba(0x8eabff6b),
        Status::Error => rgba(0xffb05c80),
        _ => t::o_card_border(),
    }
}

impl Render for OverlayView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.store.read(cx).state.clone();
        let opacity = state.overlay_opacity.clamp(0.3, 1.0);
        let text_opacity = (opacity * 2.).min(1.);
        let status = if state.overlay.status == Status::Hidden { Status::Idle } else { state.overlay.status };
        let stealth = state.stealth;
        let (pill_text, pill_bg) = pill_colors(status);
        let label = state.overlay.label.clone().unwrap_or_else(|| status.label().to_string());
        let reply = state.overlay.text.clone();
        let has_code = status == Status::Answer && reply.contains("```");
        // `.card { max-height: calc(100vh - 20px) }`: while the window is still growing, the
        // reply gives way (and scrolls), so the composer and toolbar stay visible.
        let viewport = f32::from(window.viewport_size().height);
        let max_h = px(if self.backdrop { viewport } else { self.max_height });
        // The bar appears by itself in the middle of an answer: make room in the same frame.
        let has_improve = has_code && !stealth;
        let others = self.others_height + if has_improve && !self.improve_measured { IMPROVE_HEIGHT } else { 0. };
        let reply_max = px(if self.backdrop { viewport } else { (viewport.min(self.max_height) - 20. - others).max(if viewport < self.max_height { 0. } else { 24. }) });

        // `showReply`: follow the text unless the user scrolled up.
        if reply != self.last_reply {
            if near_bottom(&self.reply_scroll) {
                self.reply_scroll.scroll_to_bottom();
            }
            self.last_reply = reply.clone();
        }
        if state.transcript != self.last_transcript {
            if near_bottom(&self.transcript_scroll) {
                self.transcript_scroll.scroll_to_bottom();
            }
            self.last_transcript = state.transcript.clone();
        }

        let shortcuts = [
            ("Record", "HOTKEY", "Start / stop recording"),
            ("Ask AI", "SCREEN_ASSIST_HOTKEY", "Ask about your screen or audio"),
            ("Improve", "IMPROVE_SOLUTION_HOTKEY", "Improve the previous solution"),
            ("Screenshot", "SCREENSHOT_HOTKEY", "Screenshot"),
            ("Full screenshot", "FULL_SCREENSHOT_HOTKEY", "Full screenshot"),
            ("Show/hide", "OVERLAY_TOGGLE_HOTKEY", "Show / hide overlay"),
            (if stealth { "Restore" } else { "Stealth" }, "STEALTH_HOTKEY", "Stealth"),
        ];

        let header = div()
            .flex()
            .flex_row()
            .flex_none()
            .items_center()
            .gap(px(7.))
            .px(px(12.))
            .py(px(7.))
            .border_b_1()
            .border_color(rgba(0xffffff08))
            .opacity(text_opacity)
            .relative()
            .child(overlay_probe("header"))
            // `.drag-handle { -webkit-app-region: drag }`: drag the overlay by its handle.
            .child(
                div()
                    .id("drag-handle")
                    .px(px(4.))
                    .text_size(px(16.))
                    .text_color(t::o_muted())
                    .cursor(CursorStyle::OpenHand)
                    .when(!stealth, |d| {
                        d.on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, event: &MouseDownEvent, _, _| this.drag = Some(event.position)),
                        )
                    })
                    .relative()
                    .child(overlay_probe("handle"))
                    .child("⠿"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .px(px(6.))
                    .py(px(3.))
                    .rounded_full()
                    .text_size(px(9.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(pill_text)
                    .when_some(pill_bg, |d, bg| d.bg(bg))
                    .child(div().size(px(4.)).rounded_full().bg(pill_text))
                    .child(label),
            )
            .child(
                div().flex().flex_1().min_w_0().flex_wrap().justify_end().items_center().gap(px(4.)).children(shortcuts.iter().filter_map(|(name, key, _)| {
                    let value = state.setting(key);
                    (!value.is_empty()).then(|| {
                        div()
                            .flex()
                            .items_center()
                            .gap(px(3.))
                            .px(px(4.))
                            .py(px(2.))
                            .text_size(px(8.))
                            .child(div().text_color(t::o_muted()).child(*name))
                            .child(
                                div()
                                    .text_size(px(9.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(t::with_alpha(t::o_ink(), 0.85))
                                    .bg(rgba(0xffffff10))
                                    .border_1()
                                    .border_color(rgba(0xffffff08))
                                    .px(px(3.))
                                    .py(px(1.))
                                    .rounded(px(4.))
                                    .child(overlay_kit::shortcut_chip(&value)),
                            )
                    })
                })),
            );

        let has_reply = !reply.is_empty();
        let reply_el = has_reply.then(|| {
            div()
                .id("overlay-text")
                .flex_none()
                .max_h(reply_max)
                .overflow_y_scroll()
                .track_scroll(&self.reply_scroll)
                .px(px(18.))
                .py(px(15.))
                .opacity(text_opacity)
                .child(overlay_markdown::render(&reply, opacity))
        });

        let improve = has_improve.then(|| {
            div()
                .id("overlay-improve-solution")
                .flex_none()
                .w_full()
                .flex()
                .justify_center()
                .py(px(1.))
                .bg(rgb(0x6b6b6b))
                .text_color(white())
                .text_size(px(13.))
                .line_height(px(17.))
                .font_weight(FontWeight::SEMIBOLD)
                .cursor_pointer()
                .when(state.busy, |d| d.opacity(0.5))
                .on_click(cx.listener(|this, _, _, cx| this.act(Action::ImproveSolution, cx)))
                .child("Improve solution")
        });

        let composer = (!stealth).then(|| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(10.))
                .px(px(16.))
                .py(px(14.))
                .bg(t::with_alpha(rgba(0xffffff0c), opacity))
                .opacity(text_opacity)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(16.))
                        .text_color(t::o_ink())
                        .relative()
                        .child(overlay_probe("composer"))
                        .child(Input::new(&self.composer).appearance(false).px(px(0.)).py(px(0.)).ml(px(-1.)).mt(px(-2.)).text_size(px(16.)).line_height(px(24.)).h(px(32.))),
                )
                .when(state.chat_active, |d| {
                    d.child(
                        div()
                            .id("overlay-stop-chat")
                            .h(px(34.))
                            .px(px(10.))
                            .flex()
                            .items_center()
                            .rounded(px(10.))
                            .bg(rgba(0xffffff16))
                            .text_size(px(11.))
                            .text_color(rgb(0xeeeeee))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| this.act(Action::CancelChat, cx)))
                            .child("Stop"),
                    )
                })
                .child(
                    div()
                        .id("overlay-send")
                        .size(px(34.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(10.))
                        .bg(rgba(0xffffff16))
                        .text_size(px(23.))
                        .font_family("Segoe UI Symbol")
                        .text_color(rgb(0xeeeeee))
                        .cursor_pointer()
                        .when(state.busy, |d| d.opacity(0.4))
                        .on_click(cx.listener(|this, _, window, cx| {
                            let input = this.composer.clone();
                            this.submit(input, window, cx)
                        }))
                        .child("↵"),
                )
        });

        let tool_button = |id: &'static str, label: String, pressed: bool| {
            div()
                .id(id)
                .px(px(7.))
                .py(px(6.))
                .rounded(px(7.))
                .text_color(if pressed { rgb(0xa6d4f3) } else { rgb(0xdbd7d3) })
                .when(pressed, |d| d.bg(rgba(0x67b6e818)))
                .cursor_pointer()
                .hover(|s| s.bg(rgba(0xffffff10)))
                .child(label)
        };
        let mode_title = state.active_mode().map(|m| m.title.clone()).unwrap_or_else(|| "General".into());
        let audio_label = if state.listening { "Pause audio" } else if state.session_started_at.is_some() { "Resume audio" } else { "Listen" };

        let toolbar = (!stealth).then(|| {
            div()
                .flex()
                .flex_none()
                .flex_row()
                .items_center()
                .gap(px(10.))
                .px(px(14.))
                .py(px(10.))
                .text_size(px(11.))
                .text_color(t::o_ink())
                .opacity(text_opacity)
                .child(
                    div()
                        .id("overlay-settings")
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| this.act(Action::OpenPage(crate::model::Page::Settings), cx)))
                        .relative()
                        .child(overlay_probe("settings"))
                        .child(img(crate::assets::app_icon()).size(px(28.))),
                )
                .child(
                    div()
                        .ml_auto()
                        .flex()
                        .items_center()
                        .gap(px(3.))
                        .child(
                            div()
                                .id("overlay-include-screen")
                                .flex()
                                .items_center()
                                .gap(px(4.))
                                .p(px(6.))
                                .rounded(px(7.))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    let on = !this.store.read(cx).state.use_screen_context;
                                    this.act(Action::SetScreenContext(on), cx)
                                }))
                                .relative()
                                .child(overlay_probe("screen"))
                                .child(overlay_kit::checkbox_square(state.use_screen_context, 12.))
                                .child(div().text_color(rgb(0xdbd7d3)).child("▧ Screen")),
                        )
                        .child(
                            tool_button("overlay-protect", "◉ Protect".into(), state.screen_share_protection)
                                .on_click(cx.listener(|this, _, _, cx| this.act(Action::ToggleScreenShareProtection, cx))),
                        )
                        .child(
                            div()
                                .id("overlay-mode")
                                .w(px(120.))
                                .flex()
                                .items_center()
                                .justify_between()
                                .px(px(7.))
                                .py(px(6.))
                                .rounded(px(7.))
                                .bg(rgba(0xffffff0a))
                                .text_color(rgb(0xdbd7d3))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.mode_menu_open = !this.mode_menu_open;
                                    cx.notify()
                                }))
                                .relative()
                                .child(overlay_probe("mode"))
                                .child(div().overflow_hidden().whitespace_nowrap().text_ellipsis().child(mode_title))
                                .child(gpui_kit::component::Icon::new(gpui_kit::component::IconName::ChevronDown).size(px(12.)).text_color(rgb(0xdbd7d3))),
                        )
                        .child(
                            tool_button("overlay-audio", audio_label.into(), false)
                                .when(state.busy, |d| d.opacity(0.55))
                                .on_click(cx.listener(|this, _, _, cx| this.act(Action::OverlayAudio, cx))),
                        ),
                )
                .when_some(state.clock(), |d, clock| d.child(div().text_color(t::o_ink()).child(clock)))
                .child(tool_button("overlay-history", "History".into(), false).on_click(cx.listener(|this, _, _, cx| this.act(Action::OpenPage(crate::model::Page::History), cx))))
                // `.widget-more` summary; when open it wraps onto its own row below.
                .when(!self.more_open, |d| d.child(more_button(cx)))
        });

        let more = (self.more_open && !stealth).then(|| {
            let started = state.session_started_at.is_some();
            div()
                .flex()
                .flex_none()
                .flex_col()
                .px(px(14.))
                .pb(px(10.))
                .text_size(px(11.))
                .opacity(text_opacity)
                .child(div().flex().child(more_button(cx)))
                .child(
                    div()
                        .mt(px(6.))
                        .flex()
                        .flex_wrap()
                        .gap(px(4.))
                        .p(px(7.))
                        .rounded(px(8.))
                        .bg(rgb(0x262525))
                        .border_t_1()
                        .border_color(rgba(0xffffff10))
                        .child(tool_button("overlay-dashboard", "Open workspace".into(), false).on_click(cx.listener(|this, _, _, cx| this.act(Action::OpenWorkspace, cx))))
                        .child(tool_button("overlay-modes", "Modes & files".into(), false).on_click(cx.listener(|this, _, _, cx| this.act(Action::OpenPage(crate::model::Page::Modes), cx))))
                        .child(tool_button("overlay-new-chat", "New chat".into(), false).on_click(cx.listener(|this, _, _, cx| this.act(Action::NewChat, cx))))
                        .when(started, |d| d.child(tool_button("overlay-end", "End session".into(), false).on_click(cx.listener(|this, _, _, cx| this.act(Action::EndSession, cx)))))
                        .child(tool_button("overlay-transcript-toggle", "Transcript".into(), self.transcript_open).on_click(cx.listener(|this, _, _, cx| {
                            this.transcript_open = !this.transcript_open;
                            cx.notify()
                        })))
                        .child(tool_button("overlay-hide", "Hide widget".into(), false).on_click(cx.listener(|this, _, _, cx| this.act(Action::DismissOverlay, cx)))),
                )
        });

        // The `<select>` in the original opens a native list; here the list opens inside the
        // card (a popup would be clipped by the overlay window), and the window grows to fit.
        let mode_menu = (self.mode_menu_open && !stealth).then(|| {
            div()
                .flex()
                .flex_none()
                .flex_wrap()
                .gap(px(4.))
                .mx(px(14.))
                .mb(px(10.))
                .p(px(7.))
                .rounded(px(8.))
                .bg(rgb(0x262525))
                .text_size(px(11.))
                .opacity(text_opacity)
                .children(state.modes.iter().map(|m| {
                    let id = m.id.clone();
                    tool_button_owned(SharedString::from(format!("overlay-mode-{}", m.id)), m.title.clone(), m.id == state.selected_mode).on_click(cx.listener(move |this, _, _, cx| {
                        this.mode_menu_open = false;
                        this.act(Action::ChooseMode(id.clone()), cx)
                    }))
                }))
        });

        let transcript = (self.transcript_open && !stealth).then(|| {
            let text = if state.transcript.is_empty() { "Recognized speech will appear here.".to_string() } else { state.transcript.clone() };
            div()
                .id("overlay-transcript")
                .flex_none()
                .max_h(px(160.))
                .overflow_y_scroll()
                .track_scroll(&self.transcript_scroll)
                .border_t_1()
                .border_color(t::o_line())
                .px(px(18.))
                .py(px(15.))
                .text_size(px(12.))
                .line_height(relative(1.33))
                .text_color(t::o_ink())
                .opacity(text_opacity)
                .child(text)
        });

        let entity = cx.entity();
        let backdrop = self.backdrop;
        let measured = entity.clone();
        let card = div()
            // Measured by its children: the card itself is cut at the overlay's maximum height.
            .on_children_prepainted(move |bounds, window, cx| {
                let heights: Vec<f32> = bounds.iter().map(|b| f32::from(b.size.height)).collect();
                // Header, then the reply if there is one; plus the card's 1 px borders.
                let shown = if has_reply { heights[1] } else { 0. };
                let others = heights.iter().sum::<f32>() - shown + 2.;
                let (content, relayout) = measured.update(cx, |this, _| {
                    let hidden = if has_reply { f32::from(this.reply_scroll.max_offset().y) } else { 0. };
                    let relayout = (others - this.others_height).abs() > 0.5;
                    this.others_height = others;
                    this.improve_measured = has_improve;
                    this.content_height = others + shown + hidden + 20.;
                    (this.content_height, relayout)
                });
                if !backdrop {
                    // A notification is dropped while drawing, so redraw afterwards.
                    window.defer(cx, move |window, _| {
                        if relayout {
                            window.refresh();
                        }
                        crate::windows::fit_overlay(window, content);
                    });
                }
            })
            .id("card")
            .flex()
            .flex_col()
            .max_h(max_h - px(20.))
            .rounded(px(18.))
            .bg(linear_gradient(
                135.,
                linear_color_stop(t::with_alpha(t::o_card_top(), opacity), 0.),
                linear_color_stop(t::with_alpha(t::o_card_bottom(), opacity), 1.),
            ))
            .border_1()
            .border_color(t::with_alpha(border_color(status), opacity))
            .shadow(vec![BoxShadow {
                color: hsla(0., 0., 0., 0.33 * opacity),
                offset: point(px(0.), px(12.)),
                blur_radius: px(30.),
                spread_radius: px(0.),
                inset: false,
            }])
            .overflow_hidden()
            .font_family(t::FONT)
            .line_height(relative(1.33))
            .text_color(t::o_ink())
            .child(header)
            .children(reply_el)
            .children(improve)
            .children(composer)
            .children(toolbar)
            .children(mode_menu)
            .children(more)
            .children(transcript);

        div()
            .size_full()
            .when(self.backdrop, |d| d.bg(t::o_backdrop()))
            .track_focus(&self.focus)
            .child(drag_listeners(entity.clone()))
            .child(
                div()
                    .px(px(14.))
                    .py(px(10.))
                    .flex()
                    .flex_col()
                    .child(card),
            )
    }
}

/// Within 32 px of the end, as overlay.js measures it.
fn near_bottom(scroll: &ScrollHandle) -> bool {
    f32::from(scroll.max_offset().y + scroll.offset().y) < 32.
}

/// Window-level mouse listeners for the handle drag. Element listeners only fire while the
/// cursor is over the element, and a quick drag takes it outside before the window follows.
fn drag_listeners(view: Entity<OverlayView>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |_, _, window, _| {
            let moved = view.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                let Some(grab) = moved.read(cx).drag else { return };
                if event.pressed_button != Some(MouseButton::Left) {
                    moved.update(cx, |this, _| this.drag = None);
                    return;
                }
                let Some(hwnd) = crate::win::hwnd_of(window) else { return };
                let (x, y, _, _) = crate::win::client_rect(hwnd);
                let (nx, ny) = dragged_origin((x, y), grab, event.position, window.scale_factor());
                if (nx, ny) != (x, y) {
                    crate::win::move_client(hwnd, nx, ny);
                }
            });
            let released = view.clone();
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && event.button == MouseButton::Left && released.read(cx).drag.is_some() {
                    released.update(cx, |this, _| this.drag = None);
                }
            });
        },
    )
    .absolute()
    .size_0()
}

/// The client origin (physical pixels) that puts the grabbed point back under the cursor.
/// `grab` and `position` are window coordinates in logical pixels.
fn dragged_origin(origin: (i32, i32), grab: Point<Pixels>, position: Point<Pixels>, scale: f32) -> (i32, i32) {
    let moved = |from: Pixels, to: Pixels| (f32::from(to - from) * scale).round() as i32;
    (origin.0 + moved(grab.x, position.x), origin.1 + moved(grab.y, position.y))
}

#[cfg(test)]
mod tests {
    use super::dragged_origin;
    use gpui_kit::{point, px};

    #[test]
    fn a_drag_follows_the_cursor_in_physical_pixels() {
        let grab = point(px(34.), px(28.));
        assert_eq!(dragged_origin((540, 32), grab, grab, 1.0), (540, 32));
        assert_eq!(dragged_origin((540, 32), grab, point(px(44.), px(33.)), 1.0), (550, 37));
        // Outside the window, up and left.
        assert_eq!(dragged_origin((540, 32), grab, point(px(-46.), px(-32.)), 1.0), (460, -28));
        // A 125% display: 80 logical pixels are 100 physical ones.
        assert_eq!(dragged_origin((540, 32), grab, point(px(114.), px(68.)), 1.25), (640, 82));
    }
}
