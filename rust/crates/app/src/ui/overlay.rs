//! Commit Bird floating window. The three presentations share capture, the latest
//! answer, the composer, and the two independent scroll handles.
mod content;
mod controls;

use commit_bird_core::workbench::settings::OverlayLayout;
use std::time::Duration;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::controller::{Action, AskTarget, Store, StoreEvent};
use crate::model::{AppState, Status};
use crate::theme as t;
use crate::ui::probe::overlay_probe;
use crate::ui::{home::Waveform, kit::{self, icons}};

pub const LAYOUTS: [(OverlayLayout, &str, &str); 3] = [
    (OverlayLayout::Glance, "Glance", "overlayGlance"),
    (OverlayLayout::CueStrip, "Cue strip", "overlayCueStrip"),
    (OverlayLayout::Sidecar, "Sidecar", "overlaySidecar"),
];

pub fn layout_name(layout: OverlayLayout) -> &'static str {
    LAYOUTS.iter().find(|row| row.0 == layout).unwrap().1
}

/// Includes the transparent margins of the native popup.
pub fn overlay_width(layout: OverlayLayout, collapsed: bool) -> f32 {
    if collapsed { return 348.; }
    match layout {
        OverlayLayout::Glance => 546.,
        OverlayLayout::CueStrip => 666.,
        OverlayLayout::Sidecar => 396.,
    }
}

pub struct OverlayView {
    store: Entity<Store>,
    composer: Entity<InputState>,
    layout: OverlayLayout,
    transcript_open: bool,
    collapsed: bool,
    asking: bool,
    pub(crate) cue: usize,
    previous: bool,
    waveform: Entity<Waveform>,
    more_open: bool,
    mode_menu_open: bool,
    focus: FocusHandle,
    /// Where in the window the handle was grabbed, while it is being dragged.
    drag: Option<Point<Pixels>>,
    /// Natural height of the card plus its margins, measured at the last paint.
    pub content_height: f32,
    pub content_width: f32,
    pub reply_scroll: ScrollHandle,
    transcript_scroll: ScrollHandle,
    last_reply: String,
    last_transcript: String,
    /// Paint the backdrop colour behind the card (reference stills only).
    pub backdrop: bool,
    _subscriptions: Vec<Subscription>,
}

impl OverlayView {
    pub fn new(store: Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let layout = store.read(cx).state.workbench.settings.overlay_layout;
        let waveform = cx.new(|_| Waveform::new(store.clone()));
        let composer = cx.new(|cx| InputState::new(window, cx).placeholder("Ask a follow-up…"));
        let subs = vec![
            cx.observe(&store, |_, _, cx| cx.notify()),
            cx.subscribe_in(&store, window, |this, _, event: &StoreEvent, window, cx| match event {
                StoreEvent::ChatDone { question, ok: true } => {
                    let current = this.composer.read(cx).value().to_string();
                    if &current == question {
                        this.clear_composer(window, cx);
                    }
                }
                StoreEvent::NewChat => {
                    this.cue = 0;
                    this.clear_composer(window, cx);
                }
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
            layout,
            transcript_open: layout == OverlayLayout::Sidecar,
            collapsed: false,
            asking: false,
            cue: 0,
            previous: false,
            waveform,
            more_open: false,
            mode_menu_open: false,
            focus: cx.focus_handle(),
            drag: None,
            content_height: 0.,
            content_width: overlay_width(layout, false),
            reply_scroll: ScrollHandle::new(),
            transcript_scroll: ScrollHandle::new(),
            last_reply: String::new(),
            last_transcript: String::new(),
            backdrop: false,
            _subscriptions: subs,
        }
    }

    pub fn set_more_open(&mut self, open: bool) {
        self.more_open = open;
    }

    pub fn open_transcript(&mut self, open: bool) {
        self.transcript_open = open;
    }

    pub fn focus_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.collapsed = false;
        self.asking = true;
        self.more_open = false;
        self.mode_menu_open = false;
        cx.notify();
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
            self.focus_composer(window, cx);
            return;
        }
        self.previous = false;
        self.act(Action::Chat { question, screen, smart: false }, cx);
    }

    fn act(&self, action: Action, cx: &mut Context<Self>) {
        Store::dispatch(&self.store, action, cx);
    }
}

impl OverlayView {
    fn previous_text<'a>(&self, state: &'a AppState) -> &'a str {
        state.conversation.iter().rev().nth(1).map_or("", |turn| turn.answer.as_str())
    }

    fn follow(&mut self, state: &AppState, transcript: &str) {
        let layout = state.workbench.settings.overlay_layout;
        if layout != self.layout {
            self.layout = layout;
            self.transcript_open = layout == OverlayLayout::Sidecar;
            self.collapsed = false;
            self.asking = false;
            self.more_open = false;
            self.mode_menu_open = false;
            self.cue = 0;
        }
        let reply = content::reply(state);
        if reply != self.last_reply {
            if near_bottom(&self.reply_scroll) { self.reply_scroll.scroll_to_bottom(); }
            self.cue = 0;
            self.previous = false;
            self.last_reply = reply.to_owned();
        }
        if !content::current(state) || state.conversation.len() < 2 { self.previous = false; }
        if transcript != self.last_transcript {
            if near_bottom(&self.transcript_scroll) { self.transcript_scroll.scroll_to_bottom(); }
            self.last_transcript = transcript.to_owned();
        }
    }
}

impl Render for OverlayView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::probe::clear_overlay();
        let store = self.store.clone();
        let state = &store.read(cx).state;
        let transcript = state.heard_elsewhere().map_or(state.transcript.as_str(), |other| other.transcript.as_str());
        self.follow(state, transcript);
        let mini = !state.stealth && self.collapsed;
        let drawer = !mini && !state.stealth && (self.more_open || self.mode_menu_open);
        let cue = !mini && !drawer && !state.stealth && self.layout == OverlayLayout::CueStrip;
        let composer = !state.stealth && !mini && !drawer && (!cue || self.asking);
        let show_transcript = !state.stealth && !mini && !drawer && self.transcript_open;
        let text = if self.previous { self.previous_text(state) } else { content::reply(state) };
        let complete = state.overlay.status == Status::Answer && !state.chat_active && !text.is_empty();
        let pages = if cue && complete { content::cues(text) } else { vec![text] };
        // A temporary menu or collapse should preserve the position in a cue.
        if cue { self.cue = self.cue.min(pages.len() - 1); }
        let page = if cue { pages[self.cue] } else { text };
        let actions = complete && !state.stealth && !cue;
        let opacity = state.overlay_opacity.clamp(0.3, 1.);
        let width = overlay_width(self.layout, mini);
        self.content_width = width;

        // Bound the scrollable panes independently. Reserve room for fixed
        // controls before measuring, even in the first frame after expansion.
        let limit = if self.backdrop {
            f32::from(window.viewport_size().height)
        } else {
            crate::win::hwnd_of(window).map_or(540., |hwnd| crate::windows::overlay_max_height(hwnd, crate::win::desktop_scale(window)))
        };
        let room = (limit - 22.) - if cue { 108. } else { 54. };
        let available = room - if composer { 62. } else { 0. } - if actions || pages.len() > 1 { 40. } else { 0. };
        let transcript_height = if show_transcript {
            (available * if text.is_empty() { 1. } else { 0.43 }).clamp(28., 183.)
        } else { 0. };
        let reply_height = (available - transcript_height).max(30.);
        let mut card = div().id("card").flex_none().w_full().flex().flex_col()
            .rounded(px(if mini { 28. } else { 18. })).bg(t::page())
            .border_1().border_color(if state.overlay.status == Status::Error { t::wash_border(t::yellow()) } else { t::o_card_border() })
            .overflow_hidden()
            .child(if cue { self.cue_mark(cx) } else { self.header(state, mini, cx) });
        if drawer {
            card = card.child(self.drawer(state, room.max(50.), cx));
        } else if !mini {
            if show_transcript {
                card = card.child(content::transcript(state, transcript, transcript_height, &self.transcript_scroll, self.full_transcript()));
            }
            if !text.is_empty() {
                let layout = if state.stealth { OverlayLayout::Glance } else { self.layout };
                let reply = content::answer(state, layout, page, opacity, self.previous);
                card = card.child(div().id("overlay-text").relative().flex_none().max_h(px(reply_height))
                    .overflow_y_scroll().track_scroll(&self.reply_scroll).child(reply).child(overlay_probe("overlayAnswer")));
            } else if cue {
                card = card.child(kit::help(if state.listening { "Listening for speech…" } else { "Ask a question or start listening." })
                    .text_center().py(px(16.)));
            }
            if pages.len() > 1 { card = card.child(self.pages(pages.len(), cx)); }
            if actions { card = card.child(self.actions(state, text, cx)); }
            if composer { card = card.child(self.composer(state, cx)); }
        }
        let entity = cx.entity();
        let backdrop = self.backdrop;
        let stack = div().w_full().flex().flex_col().opacity(opacity)
            .on_children_prepainted(move |bounds, window, cx| {
                let content = bounds.iter().map(|b| f32::from(b.size.height)).sum::<f32>() + 20.;
                entity.update(cx, |this, _| this.content_height = content);
                if !backdrop {
                    window.defer(cx, move |window, _| crate::windows::fit_overlay(window, width, content));
                }
            })
            .child(card)
            .when(cue, |d| d.child(self.cue_controls(state, cx)));
        div().size_full().when(self.backdrop, |d| d.bg(t::o_backdrop()))
            .font_family(t::FONT).line_height(relative(1.33)).text_color(t::o_ink())
            .track_focus(&self.focus).child(drag_listeners(cx.entity()))
            .child(div().px(px(14.)).py(px(10.)).child(stack))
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
                let (nx, ny) = dragged_origin((x, y), grab, event.position, crate::win::desktop_scale(window));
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
