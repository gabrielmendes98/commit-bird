//! The view of one terminal: it draws the screen of a [`Session`] and sends it keys, text and the
//! mouse. It lies in a [`super::slot`], so its output draws only itself.
//!
//! ```ignore
//! let view = TerminalView::open(&store, tab, window, cx)?;   // `None` while the tab starts
//! code::slot(view.clone().into(), cx)                        // where it goes on the page
//! cx.subscribe(&view, |_, _, event, cx| match event { TerminalEvent::Tab(key) => .., _ => {} })
//! ```
use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use commit_bird_term::{CursorShape, service::Client as Session, Snapshot};
use gpui_kit::base::ScrollbarHandle;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::bench;
use super::grid::{self, Grid, Measures};
use super::keys::{self, Pasting, Route, TabKey};
use crate::clipboard;
use crate::controller::Store;
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::kit::{self, MenuEntry, icons, menu_row, menu_separator};
use crate::ui::probe::{self, Part};
use crate::workbench::code::terminals::OutputListener;

/// Letters and rows of `type_code`.
const LETTERS: f32 = 14.;
const ROW: f32 = 18.;
/// Between the edge of the slot and the first cell.
const PAD: Pixels = px(8.);
/// The cursor is on and off for this long, and stays on when nobody typed for a while.
const BLINK: Duration = Duration::from_millis(530);
const BLINKS_FOR: Duration = Duration::from_secs(10);
/// How often a drag past the edge scrolls.
const DRAG_SCROLLS: Duration = Duration::from_millis(40);

const CONTEXT: &str = "Terminal";

/// What the page has to know or to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TerminalEvent {
    SuggestedName(String),
    /// The grid got or lost the keyboard.
    Cursor(bool),
    /// Several lines wait to be pasted. [`ask_paste`] asks, and [`TerminalView::paste_now`] sends.
    AskPaste { text: String, lines: usize },
    /// A key of the tabs.
    Tab(TabKey),
}

pub struct TerminalView {
    session: Arc<Session>,
    focus: FocusHandle,
    /// It has the keyboard, and the window is the active one.
    awake: bool,
    inside: bool,
    grid: Grid,
    shot: Snapshot,
    /// What is being started, for the line that is there until something was printed.
    starts: SharedString,
    printed: bool,
    /// The size the session was told last.
    size: (u16, u16),
    /// The corner of the first cell and the room for cells, in the window.
    place: Bounds<Pixels>,
    /// What an accent or an input method shows before it is text.
    composing: String,
    first_prompt: Option<super::prompt::FirstPrompt>,
    /// The pointer while the left button is down.
    drag: Option<Point<Pixels>>,
    scrolls: Option<Task<()>>,
    /// Parts of a line that the wheel still owes.
    wheel: f32,
    bar: Bar,
    lit: bool,
    used: Instant,
    blink: Option<Task<()>>,
    /// When the last render began, and the time it and the layout took.
    began: Instant,
    spent: Duration,
    _told: [Subscription; 3],
    /// Keeps the calls for output coming.
    _output: Option<OutputListener>,
}

impl EventEmitter<TerminalEvent> for TerminalView {}

/// Takes Tab and Ctrl+C from the window while a terminal has the keyboard.
fn bind_keys(cx: &mut App) {
    struct Bound;
    impl Global for Bound {}
    if !cx.has_global::<Bound>() {
        cx.set_global(Bound);
        cx.bind_keys(["tab", "shift-tab", "ctrl-c"].map(|key| KeyBinding::new(key, NoAction {}, Some(CONTEXT))));
    }
}

impl TerminalView {
    /// The focused grid owns control sequences even before its cursor event reaches the store.
    pub(in crate::ui) fn has_keyboard(window: &Window) -> bool {
        window.context_stack().iter().any(|context| context.contains(CONTEXT))
    }

    /// The view of a tab of the store: it hears of output, says when it has the keyboard, and asks
    /// before it pastes several lines. `None` while the terminal is being started. A tab that was
    /// started again has another session and needs a new view.
    pub fn open(store: &Entity<Store>, tab: &str, window: &mut Window, cx: &mut App) -> Option<Entity<Self>> {
        let session = store.read(cx).terminal(tab)?;
        let view = cx.new(|cx| Self::new(session, window, cx));
        let weak = view.downgrade();
        let draw = move |cx: &mut App| {
            let _ = weak.update(cx, |view, cx| view.output(cx));
        };
        let output = store.update(cx, |store, _| store.on_terminal_output(tab, draw));
        let starts = store.read(cx).state.workbench.code.tab(tab).map(|tab| tab.name.clone()).unwrap_or_default();
        let auto_name = store.read(cx).state.workbench.code.unnamed_cli_folder(tab).is_some();
        view.update(cx, |view, _| {
            view._output = Some(output);
            view.first_prompt = auto_name.then(Default::default);
            view.starts(starts);
        });
        let says = {
            let (store, tab) = (store.clone(), tab.to_string());
            move |inside: bool, cx: &mut App| store.update(cx, |store, _| store.terminal_cursor(&tab, inside))
        };
        let gone = says.clone();
        let (store, tab) = (store.clone(), tab.to_owned());
        cx.observe_release(&view, move |_, cx| gone(false, cx)).detach();
        cx.subscribe(&view, move |_, event, cx| {
            if let TerminalEvent::SuggestedName(title) = event {
                store.update(cx, |s, cx| s.name_project_session(&tab, title, cx));
            }
            if let TerminalEvent::Cursor(inside) = event {
                says(*inside, cx);
                if *inside && store.read(cx).state.workbench.code.active.as_ref() != Some(&tab) {
                    Store::dispatch(&store, super::page::code(crate::workbench::code::CodeAction::SelectTab(tab.clone())), cx);
                }
            }
        })
        .detach();
        answer_paste(&view, window, cx);
        Some(view)
    }

    /// A CLI can return to its shell or another tab can name the session.
    pub(super) fn stop_naming(&mut self) { self.first_prompt = None; }

    /// The view of a session alone. Whoever makes it calls [`Self::output`].
    pub fn new(session: Arc<Session>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        bind_keys(cx);
        let focus = cx.focus_handle();
        let told = [
            cx.on_focus(&focus, window, |view, window, cx| view.focus_moved(window, cx)),
            cx.on_blur(&focus, window, |view, window, cx| view.focus_moved(window, cx)),
            cx.observe_window_activation(window, |view, window, cx| view.focus_moved(window, cx)),
        ];
        let grid = Grid::new(Measures::new(LETTERS, ROW, window));
        session.set_palette(grid.inks.told());
        Self {
            bar: Bar { session: session.clone(), now: Rc::default() },
            session,
            focus,
            awake: false,
            inside: false,
            grid,
            shot: Snapshot::default(),
            starts: SharedString::default(),
            printed: false,
            size: (0, 0),
            place: Bounds::default(),
            composing: String::new(),
            first_prompt: None,
            drag: None,
            scrolls: None,
            wheel: 0.,
            lit: true,
            used: Instant::now(),
            blink: None,
            began: Instant::now(),
            spent: Duration::ZERO,
            _told: told,
            _output: None,
        }
    }

    /// The name of what runs in it: "Claude Code", or a shell.
    pub(super) fn starts(&mut self, name: impl Into<SharedString>) {
        self.starts = name.into();
    }

    /// It runs, and there is nothing to see yet.
    pub(super) fn waits(&self) -> bool {
        !self.printed && !self.starts.is_empty() && self.session.is_running()
    }

    /// Smaller letters, for a trial with more cells than fit on a screen.
    pub(super) fn set_type(&mut self, letters: f32, row: f32, window: &Window, cx: &mut Context<Self>) {
        self.grid = Grid::new(Measures::new(letters, row, window));
        self.shot = Snapshot::default();
        cx.notify();
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    pub(super) fn session(&self) -> &Arc<Session> {
        &self.session
    }
    pub(super) fn shot(&self) -> &Snapshot {
        &self.shot
    }
    pub(super) fn composing(&self) -> &str {
        &self.composing
    }
    pub(super) fn is_awake(&self) -> bool {
        self.awake
    }
    /// Draws the cursor as with the keyboard and without blinking, in a still.
    pub(super) fn pretend_awake(&mut self) {
        self.awake = true;
        self.used = self.used.checked_sub(BLINKS_FOR).unwrap_or(self.used);
    }
    /// Where a cell is in the window.
    pub(super) fn cell(&self, row: u16, column: u16) -> Bounds<Pixels> {
        let cell = self.grid.measures.cells(row, column, 1);
        Bounds::new(self.place.origin + cell.origin, cell.size)
    }

    /// There may be something new on the screen. A terminal that nobody sees does nothing: it
    /// takes its picture when it is drawn again.
    pub fn output(&mut self, cx: &mut Context<Self>) {
        if self.session.generation() != self.shot.generation && super::is_shown(cx.entity_id(), cx) {
            cx.notify();
        }
    }

    fn focus_moved(&mut self, window: &Window, cx: &mut Context<Self>) {
        let inside = self.focus.is_focused(window);
        let awake = inside && window.is_window_active();
        if inside != self.inside {
            self.inside = inside;
            cx.emit(TerminalEvent::Cursor(inside));
        }
        if awake != self.awake {
            self.awake = awake;
            self.session.focus(awake);
            self.touched();
            if !inside {
                self.composing.clear();
            }
            cx.notify();
        }
    }

    // ---------- keys and text ----------

    /// The person did something: the cursor shows, and blinks again from now on.
    fn touched(&mut self) {
        self.used = Instant::now();
        self.lit = true;
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // While an accent or a word is composed, the keys belong to that.
        if !self.composing.is_empty() {
            return;
        }
        let press = &event.keystroke;
        let copies = press.modifiers.control && press.key == "c" && self.session.selected_text().is_some();
        match keys::route(press, event.prefer_character_input, copies) {
            Route::Text | Route::Pass => return,
            Route::Key(key, held) => {
                if self.session.key(key, held)
                    && let Some(title) = self.first_prompt.as_mut().and_then(|prompt| prompt.key(key, held)) {
                    self.first_prompt = None;
                    cx.emit(TerminalEvent::SuggestedName(title));
                }
            }
            Route::Copy => self.copy(cx),
            Route::Paste => self.paste(cx),
            Route::Scroll(pages) => self.session.scroll(pages * i32::from(self.size.1.max(2) - 1)),
            Route::Tab(key) => cx.emit(TerminalEvent::Tab(key)),
        }
        self.touched();
        self.output(cx);
        cx.stop_propagation();
        // No character follows, and no button under the terminal is pressed.
        window.prevent_default();
    }

    /// Copies what is selected and takes the selection away.
    pub fn copy(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = self.session.selected_text() {
            clipboard::copy(text, cx);
            self.session.select_clear();
            self.output(cx);
        }
    }

    /// Pastes one line at once. Several lines only raise [`TerminalEvent::AskPaste`].
    pub fn paste(&mut self, cx: &mut Context<Self>) {
        match keys::pasting(&clipboard::text(cx).unwrap_or_default()) {
            Pasting::Nothing => {}
            Pasting::Now(text) => self.paste_now(&text, cx),
            Pasting::Ask(text, lines) => cx.emit(TerminalEvent::AskPaste { text, lines }),
        }
    }

    /// The person said yes.
    pub fn paste_now(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.session.paste(text) && let Some(prompt) = &mut self.first_prompt { prompt.append(text); }
        self.touched();
        self.output(cx);
    }

    // ---------- the mouse ----------

    fn point(&self, at: Point<Pixels>) -> commit_bird_term::CellPoint {
        self.grid.measures.cell_at(at - self.place.origin, self.size)
    }

    fn press(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let at = self.point(event.position);
        match event.click_count {
            _ if event.modifiers.shift => self.session.select_extend(at),
            1 => {
                self.session.select_clear();
                self.session.select_start(at);
            }
            2 => self.session.select_word(at),
            _ => self.session.select_line(at),
        }
        self.drag = Some(event.position);
        self.output(cx);
    }

    fn drag_to(&mut self, to: Point<Pixels>, cx: &mut Context<Self>) {
        if self.drag.replace(to) == Some(to) {
            return;
        }
        self.session.select_extend(self.point(to));
        self.output(cx);
        if self.past_edge() == 0 {
            self.scrolls = None;
        } else if self.scrolls.is_none() {
            self.scrolls = Some(cx.spawn(async move |view, cx| {
                loop {
                    cx.background_executor().timer(DRAG_SCROLLS).await;
                    if !view.update(cx, |view, cx| view.drag_scrolls(cx)).unwrap_or(false) {
                        break;
                    }
                }
            }));
        }
    }

    /// Lines to scroll while the pointer is above (positive) or below the grid.
    fn past_edge(&self) -> i32 {
        let Some(at) = self.drag else { return 0 };
        let lines = |past: Pixels| (f32::from(past) / f32::from(self.grid.measures.cell.height)).ceil().min(8.) as i32;
        if at.y < self.place.top() {
            lines(self.place.top() - at.y)
        } else if at.y > self.place.bottom() {
            -lines(at.y - self.place.bottom())
        } else {
            0
        }
    }

    fn drag_scrolls(&mut self, cx: &mut Context<Self>) -> bool {
        let (lines, Some(at)) = (self.past_edge(), self.drag) else { return false };
        if lines != 0 {
            self.session.scroll(lines);
            self.session.select_extend(self.point(at));
            self.output(cx);
        }
        lines != 0
    }

    fn release(&mut self) {
        self.drag = None;
        self.scrolls = None;
    }

    fn turn_wheel(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        self.wheel += match event.delta {
            ScrollDelta::Lines(lines) => lines.y,
            ScrollDelta::Pixels(pixels) => f32::from(pixels.y) / f32::from(self.grid.measures.cell.height),
        };
        let lines = self.wheel.trunc();
        if lines != 0. {
            self.wheel -= lines;
            self.session.wheel(lines as i32, self.point(event.position));
            self.output(cx);
        }
        cx.stop_propagation();
    }

    fn open_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let cell = self.point(at);
        let on = |act: fn(&mut Self, &mut Context<Self>)| {
            let view = cx.weak_entity();
            move |_: &mut Window, cx: &mut App| {
                let _ = view.update(cx, |view, cx| act(view, cx));
            }
        };
        let mut entries: Vec<MenuEntry> = vec![
            menu_row("Copy").icon(icons::COPY).hint(if cfg!(target_os = "macos") { "Cmd+C" } else { "Ctrl+Shift+C" }).disabled(self.session.selected_text().is_none()).probe("terminalCopy").on_pick(on(Self::copy)).into(),
            menu_row("Paste").hint(if cfg!(target_os = "macos") { "Cmd+V" } else { "Ctrl+Shift+V" }).probe("terminalPaste").on_pick(on(Self::paste)).into(),
            menu_row("Select all")
                .probe("terminalSelectAll")
                .on_pick(on(|view, cx| {
                    view.session.select_all();
                    view.output(cx);
                }))
                .into(),
        ];
        if let Some(address) = grid::address_at(&self.shot.rows, cell.row, cell.column) {
            entries.push(menu_separator());
            entries.push(menu_row("Copy address").icon(icons::COPY).probe("terminalCopyAddress").on_pick(move |_, cx| clipboard::copy(address.clone(), cx)).into());
        }
        super::open_menu_at(cx.entity_id(), at, entries, window, cx);
    }

    // ---------- the cursor ----------

    fn blinks(&self) -> bool {
        self.awake && self.shot.cursor.blinking && self.shot.cursor.visible && self.used.elapsed() < BLINKS_FOR
    }

    fn keep_blinking(&mut self, cx: &mut Context<Self>) {
        if self.blink.is_some() || !self.blinks() {
            return;
        }
        self.blink = Some(cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor().timer(BLINK).await;
                let goes_on = view.update(cx, |view, cx| {
                    let goes_on = view.blinks() && super::is_shown(cx.entity_id(), cx);
                    let lit = !goes_on || !view.lit;
                    if lit != view.lit {
                        view.lit = lit;
                        cx.notify();
                    }
                    if !goes_on {
                        view.blink = None;
                    }
                    goes_on
                });
                if !goes_on.unwrap_or(false) {
                    break;
                }
            }
        }));
    }

    // ---------- drawing ----------

    /// Takes a new picture when there is one, and lays out the rows that are new in it.
    fn look(&mut self, window: &Window) {
        let recolor = self.grid.refresh_inks();
        if recolor {
            self.session.set_palette(self.grid.inks.told());
        }
        if recolor || self.session.generation() != self.shot.generation {
            self.shot = self.session.snapshot();
            // For good: a screen that is cleared later is empty because somebody wanted it.
            self.printed = self.printed || has_text(&self.shot);
            self.grid.set(&self.shot.rows, window);
            self.bar.now.set(BarNow { offset: self.shot.scroll.offset, history: self.shot.scroll.history, ..self.bar.now.get() });
        }
    }

    /// The slot has this place now.
    fn arrange(&mut self, bounds: Bounds<Pixels>) {
        self.place = bounds;
        let size = self.grid.measures.fit(bounds.size);
        if size != self.size {
            self.size = size;
            self.session.resize(size.0, size.1);
        }
        self.bar.now.set(BarNow { viewport: bounds, row: self.grid.measures.cell.height, ..self.bar.now.get() });
    }

    fn paint(&self, window: &mut Window, cx: &mut App) {
        let corner = self.place.origin;
        self.grid.paint(corner, &self.shot.rows, window);
        let cursor = self.shot.cursor;
        if !self.composing.is_empty() {
            let end = self.grid.paint_composing(corner, cursor.row, cursor.column, &self.composing, window, cx);
            let top = corner.y + self.grid.measures.cells(cursor.row, 0, 1).origin.y;
            window.paint_layer(|window| window.paint_quad(fill(Bounds::new(point(end, top), size(px(2.), self.grid.measures.cell.height)), t::text())));
            return;
        }
        if !cursor.visible || !self.lit {
            return;
        }
        let cell = self.grid.measures.cells(cursor.row, cursor.column, cursor.columns.max(1));
        let cell = Bounds::new(corner + cell.origin, cell.size);
        let ink = t::text();
        window.paint_layer(|window| {
            if !self.awake {
                window.paint_quad(outline(cell, ink, BorderStyle::Solid));
                return;
            }
            window.paint_quad(match cursor.shape {
                CursorShape::Block => fill(cell, ink),
                CursorShape::Underline => fill(Bounds::new(point(cell.left(), cell.bottom() - px(2.)), size(cell.size.width, px(2.))), ink),
                CursorShape::Beam => fill(Bounds::new(cell.origin, size(px(2.), cell.size.height)), ink),
            });
        });
        if self.awake && cursor.shape == CursorShape::Block {
            window.paint_layer(|window| self.grid.paint_cell(corner, cursor.row, cursor.column, t::chrome().into(), window));
        }
    }
}

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let began = Instant::now();
        probe::rendered(Part::Terminal);
        self.look(window);
        self.keep_blinking(cx);
        let view = cx.entity();
        let (before, after) = (view.clone(), view);
        let grid = canvas(
            move |bounds, _, cx| {
                before.update(cx, |view, _| {
                    let began = Instant::now();
                    view.arrange(bounds);
                    view.spent += began.elapsed();
                })
            },
            move |bounds, _, window, cx| {
                let began = Instant::now();
                let focus = after.read(cx).focus.clone();
                window.handle_input(&focus, ElementInputHandler::new(bounds, after.clone()), cx);
                follow_drag(&after, window);
                after.update(cx, |view, cx| {
                    window.with_content_mask(Some(ContentMask { bounds }), |window| view.paint(window, cx));
                    bench::painted(view, view.spent + began.elapsed(), view.began, cx.entity_id(), cx);
                });
            },
        );
        let el = div()
            .id("terminal")
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .p(PAD)
            .bg(t::chrome())
            .cursor_text()
            .on_key_down(cx.listener(Self::key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::press))
            .on_mouse_down(MouseButton::Right, cx.listener(|view, event: &MouseDownEvent, window, cx| view.open_menu(event.position, window, cx)))
            .on_scroll(cx.listener(|view, event, _, cx| view.turn_wheel(event, cx)))
            .child(grid.size_full())
            // Only drawn over the grid: it takes no room, no press and no key.
            .when(self.waits(), |d| d.child(div().absolute().top_0().left_0().size_full().font_family(t::FONT).child(waiting(&self.starts))))
            .when(self.shot.scroll.history > 0, |d| d.child(kit::scrollbar("terminal".into(), &self.bar)));
        (self.began, self.spent) = (began, began.elapsed());
        el
    }
}

/// Whether a program has printed something that can be seen.
fn has_text(shot: &Snapshot) -> bool {
    shot.scroll.history > 0 || shot.rows.iter().flat_map(|row| &row.runs).any(|run| !run.text.trim().is_empty())
}

/// The line in the middle of a terminal that has printed nothing yet.
pub(super) fn waiting(name: &str) -> Div {
    div().relative().size_full().flex().items_center().justify_center().child(kit::help(format!("Starting {name}"))).child(crate::ui::probe::probe("terminalWaits"))
}

/// While the button is down the pointer counts everywhere, also outside the terminal.
fn follow_drag(view: &Entity<TerminalView>, window: &mut Window) {
    let moved = view.downgrade();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
        if phase == DispatchPhase::Capture {
            let _ = moved.update(cx, |view, cx| match (view.drag, event.pressed_button) {
                (None, _) => {}
                (_, Some(MouseButton::Left)) => view.drag_to(event.position, cx),
                _ => view.release(),
            });
        }
    });
    let released = view.downgrade();
    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
        if phase == DispatchPhase::Capture {
            let _ = released.update(cx, |view, _| view.release());
        }
    });
}

/// Typed characters, accents and input methods. Only what is being composed can be changed: what
/// was typed belongs to the program.
impl EntityInputHandler for TerminalView {
    fn text_for_range(&mut self, range: Range<usize>, adjusted: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        let units: Vec<u16> = self.composing.encode_utf16().collect();
        let range = range.start.min(units.len())..range.end.min(units.len());
        *adjusted = Some(range.clone());
        Some(String::from_utf16_lossy(&units[range]))
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        let end = self.composing.encode_utf16().count();
        Some(UTF16Selection { range: end..end, reversed: false })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        (!self.composing.is_empty()).then(|| 0..self.composing.encode_utf16().count())
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.composing.clear();
        cx.notify();
    }

    fn replace_text_in_range(&mut self, _: Option<Range<usize>>, text: &str, _: &mut Window, cx: &mut Context<Self>) {
        if !self.composing.is_empty() {
            self.composing.clear();
            cx.notify();
        }
        if !text.is_empty() {
            if self.session.write(text.as_bytes()) && let Some(prompt) = &mut self.first_prompt { prompt.append(text); }
            self.touched();
            self.output(cx);
        }
    }

    fn replace_and_mark_text_in_range(&mut self, _: Option<Range<usize>>, text: &str, _: Option<Range<usize>>, _: &mut Window, cx: &mut Context<Self>) {
        self.composing = text.into();
        self.session.scroll_to_bottom();
        cx.notify();
    }

    fn bounds_for_range(&mut self, _: Range<usize>, _: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        Some(self.cell(self.shot.cursor.row, self.shot.cursor.column))
    }

    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        None
    }
}

// ---------- the question before a paste ----------

/// Answers [`TerminalEvent::AskPaste`] of this view with the dialog of the kit.
pub fn answer_paste(view: &Entity<TerminalView>, window: &mut Window, cx: &mut App) {
    window
        .subscribe(view, cx, |view, event, window, cx| {
            if let TerminalEvent::AskPaste { text, lines } = event {
                ask_paste(&view, text.clone(), *lines, window, cx);
            }
        })
        .detach();
}

/// How many lines the question shows.
const SHOWN: usize = 8;

pub fn ask_paste(view: &Entity<TerminalView>, text: String, lines: usize, window: &mut Window, cx: &mut App) {
    const KEY: &str = "terminal-paste";
    let (view, text) = (view.downgrade(), Rc::<str>::from(text));
    kit::open_dialog(KEY, window, cx, move |_, _| {
        let (view, pasted) = (view.clone(), text.clone());
        let mut shown: Vec<SharedString> = text.lines().take(SHOWN).map(|line| line.chars().take(200).collect::<String>().into()).collect();
        if lines > SHOWN {
            shown.push(format!("… {} more", lines - SHOWN).into());
        }
        let preview = div().p(px(12.)).rounded(t::RADIUS_8).bg(t::chrome()).border_1().border_color(t::border()).type_code().text_color(t::text());
        let preview = preview.children(shown.into_iter().map(|line| div().min_h(px(ROW)).cut().child(line)));
        let paste = kit::button("terminal-paste", "Paste").primary().probe("terminalPasteNow").on_click(move |_, window, cx| {
            kit::close_dialog(KEY, window, cx);
            let _ = view.update(cx, |view, cx| view.paste_now(&pasted, cx));
        });
        kit::dialog(format!("Paste {lines} lines?")).sentence("A shell runs each line at once, except the last one.").body(preview).action(paste)
    });
}

// ---------- the scrollbar ----------

#[derive(Clone, Copy, Default)]
struct BarNow {
    viewport: Bounds<Pixels>,
    row: Pixels,
    offset: usize,
    history: usize,
}

/// The scrollback as the scrollbar of the kit sees it: so many pixels of rows.
#[derive(Clone)]
struct Bar {
    session: Arc<Session>,
    now: Rc<Cell<BarNow>>,
}

impl ScrollbarHandle for Bar {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        self.now.get().viewport
    }
    fn offset(&self) -> Point<Pixels> {
        let now = self.now.get();
        point(px(0.), -(now.row * now.history.saturating_sub(now.offset) as f32))
    }
    fn set_offset(&self, offset: Point<Pixels>) {
        let now = self.now.get();
        if now.row <= px(0.) {
            return;
        }
        let above = (f32::from(-offset.y) / f32::from(now.row)).round().clamp(0., now.history as f32) as usize;
        let wanted = now.history - above;
        if wanted != now.offset {
            self.session.scroll(wanted as i32 - now.offset as i32);
            self.now.set(BarNow { offset: wanted, ..now });
        }
    }
    fn content_size(&self) -> Size<Pixels> {
        let now = self.now.get();
        size(now.viewport.size.width, now.viewport.size.height + now.row * now.history as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use commit_bird_term::{Row, Style, TextRun};
    use core::prelude::v1::test;

    #[test]
    fn only_what_can_be_seen_ends_the_line_of_an_empty_terminal() {
        let shot = |texts: &[&str]| {
            let run = |text: &&str| TextRun { column: 0, columns: text.len() as u16, text: text.to_string(), style: Style::default() };
            Snapshot { rows: texts.iter().map(|text| Row { runs: vec![run(text)], ..Row::default() }).collect(), ..Snapshot::default() }
        };
        assert!(!has_text(&Snapshot::default()) && !has_text(&shot(&["", "  "])));
        assert!(has_text(&shot(&["", " >"])));
    }
}
