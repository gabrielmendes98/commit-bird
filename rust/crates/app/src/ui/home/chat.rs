//! Messages as a list that draws only what is in view, for Meeting and Transcript.
//!
//! Every message is a view of its own. The store tells the window about every word of an answer;
//! [`Chat::show`] compares what should be there with what is there and only touches the messages
//! that differ. GPUI keeps what a view drew as long as it is told its size and the view stays where
//! it is, so a message that is done is measured once and then drawn at that height. While an answer
//! grows, the others are built again only when the page is full and a new line moves them
//! (`renders` in `state.json` counts it).
pub(super) mod reader;
use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use commit_bird_core::workbench::meetings::{Speaker, speaker_of};

use crate::controller::{Action, Store};
use crate::model::{AppState, ReplyEdit, Status, heard_time};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::kit::{self, icons};
use crate::ui::{markdown, probe};

/// What a message is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    /// A question of the person.
    Asked,
    Answered,
    /// An answer that still grows.
    Answering,
    /// No word of the answer yet: what the app is doing.
    Working,
    Failed,
    /// Speech of the meeting, and more of it under the same name.
    Heard,
    HeardMore,
}

impl Kind {
    /// Who it is from. A message keeps its view only for the same one.
    fn from(self) -> u8 {
        match self {
            Kind::Asked => 0,
            Kind::Answered | Kind::Answering | Kind::Working | Kind::Failed => 1,
            Kind::Heard => 2,
            Kind::HeardMore => 3,
        }
    }

    fn pending(self) -> bool {
        matches!(self, Kind::Answering | Kind::Working)
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Line {
    kind: Kind,
    text: SharedString,
    /// The answer that "Copy response" and "Improve solution" are about.
    current: bool,
    tools: Option<ReplyTools>,
    /// "Improve solution": none for an answer without code, else if it can be pressed now.
    improve: Option<bool>,
    /// When it was heard, for speech, in milliseconds since 1970. Nothing in the same minute as the
    /// paragraph before.
    at: Option<i64>,
    /// Whose words these are, where the source of the meeting knows it.
    who: Option<SharedString>,
}

/// Keep these in the cached row so changing a bookmark or restoring the
/// original redraws its controls even when the answer text stays the same.
#[derive(Clone, PartialEq, Debug)]
struct ReplyTools {
    shortened: bool,
    shortening: bool,
    saved_id: Option<String>,
}

impl Line {
    fn new(kind: Kind, text: impl Into<SharedString>) -> Self {
        Self { kind, text: text.into(), current: false, tools: None, improve: None, at: None, who: None }
    }

    fn same(&self, other: &Line) -> bool {
        self.kind.from() == other.kind.from() && self.text == other.text && self.who == other.who
    }
}

/// The conversation as messages. `asked` is the question that was sent from this window and is not
/// answered yet: the app keeps a question only together with its answer.
fn conversation(state: &AppState, asked: Option<&str>) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::with_capacity(state.conversation.len() * 2 + 2);
    for turn in &state.conversation {
        lines.push(Line::new(Kind::Asked, turn.question.clone()));
        lines.push(Line::new(Kind::Answered, turn.answer.clone()));
    }
    let last = state.conversation.last().map(|turn| turn.answer.as_str());
    let (status, text) = (state.overlay.status, state.overlay.text.as_str());
    let pending = match status {
        // Why nothing is heard any more is said at the top of the page.
        Status::Error if text == state.listen_problem => None,
        Status::Error if !text.is_empty() => Some(Line::new(Kind::Failed, text.to_string())),
        Status::Answer if state.busy && !text.is_empty() && last != Some(text) => Some(Line::new(Kind::Answering, text.to_string())),
        Status::Thinking if state.busy && !text.is_empty() => Some(Line::new(Kind::Working, text.to_string())),
        _ if state.chat_active => Some(Line::new(Kind::Working, "Commit Bird is working…")),
        _ => None,
    };
    let reply = state.latest_reply.as_str();
    let answering = pending.as_ref().is_some_and(|line| line.kind == Kind::Answering);
    // A reply that belongs to no question, for example one that is left after "New chat" was not used.
    if !answering && !reply.is_empty() && last != Some(reply) {
        lines.push(Line::new(Kind::Answered, reply.to_string()));
    }
    if let Some(question) = asked.filter(|question| state.chat_active && !question.is_empty()) {
        lines.push(Line::new(Kind::Asked, question.to_string()));
    }
    lines.extend(pending);
    let can_improve = !state.busy && !state.conversation.is_empty();
    if let Some(line) = lines.iter_mut().rev().find(|line| matches!(line.kind, Kind::Answered | Kind::Answering) && !reply.is_empty() && line.text == reply) {
        line.current = true;
        let shortening = matches!(state.reply_edit, ReplyEdit::Shortening);
        if line.kind == Kind::Answered && state.completed_reply() {
            let text = state.displayed_reply();
            let shortened = text != reply;
            if shortened {
                line.text = text.to_owned().into();
            }
            if !state.busy || shortening {
                line.tools = Some(ReplyTools {
                    shortened,
                    shortening,
                    saved_id: state.saved_answers.as_ref().ok().and_then(|answers| answers.find(text)).map(|answer| answer.id.clone()),
                });
            }
        }
        line.improve = line.text.contains("```").then_some(can_improve);
    }
    lines
}

/// Speech in pieces that can be read: its own paragraphs, and long ones after the sentence that
/// makes them long. The same beginning always gives the same pieces, so only the last one changes.
pub(super) fn paragraphs(text: &str) -> Vec<&str> {
    const LONG: usize = 280;
    let mut out = Vec::new();
    for paragraph in text.split("\n\n").map(str::trim).filter(|p| !p.is_empty()) {
        let mut start = 0;
        let mut before = ' ';
        for (at, c) in paragraph.char_indices() {
            if c.is_whitespace() && matches!(before, '.' | '?' | '!' | '…') && at - start >= LONG {
                out.push(paragraph[start..at].trim());
                start = at;
            }
            before = c;
        }
        let rest = paragraph[start..].trim();
        if !rest.is_empty() {
            out.push(rest);
        }
    }
    out
}

/// The transcript as paragraphs with the time each was heard, when that is another minute than
/// before. The text itself has no times.
fn transcript(text: &str, marks: &[(usize, i64)]) -> Vec<Line> {
    let mut minute = None;
    let line = |(ix, words): (usize, &str)| {
        let from = words.as_ptr() as usize - text.as_ptr() as usize;
        let at = heard_time(marks, from);
        let before = std::mem::replace(&mut minute, at.map(|ms| ms.div_euclid(60_000)));
        Line { at: at.filter(|_| minute != before), ..Line::new(if ix == 0 { Kind::Heard } else { Kind::HeardMore }, words.to_string()) }
    };
    // The speech worker joins confirmed chunks with a single space. Show
    // each such confirmation as a row without changing the stored words.
    // Ignore partial corrections, which may point into a UTF-8 character.
    let mut start = 0;
    let mut pieces = Vec::new();
    for &(offset, _) in marks {
        if offset > start && text.get(offset..).is_some_and(|rest| rest.starts_with(' ')) {
            pieces.extend(paragraphs(&text[start..offset]));
            start = offset;
        }
    }
    pieces.extend(paragraphs(&text[start..]));
    pieces.into_iter().enumerate().map(line).collect()
}

/// What an agent heard: a message for everybody who spoke, with their name.
fn named(text: &str, speakers: &[Speaker]) -> Vec<Line> {
    let mut last: Option<Option<&str>> = None;
    let mut lines = Vec::new();
    for paragraph in text.split("\n\n").filter(|p| !p.trim().is_empty()) {
        let (who, words) = speaker_of(paragraph, speakers).map_or((None, paragraph), |(name, words)| (Some(name), words));
        for (n, piece) in paragraphs(words).into_iter().enumerate() {
            let more = n > 0 || last == Some(who);
            let who = (!more).then(|| SharedString::from(who.unwrap_or("Unknown speaker").to_string()));
            lines.push(Line { who, ..Line::new(if more { Kind::HeardMore } else { Kind::Heard }, piece.to_string()) });
        }
        last = Some(who);
    }
    lines
}

/// How the old messages become the new ones: the first `front` go, the next `keep` stay as they
/// are, the last `tail` of both belong together, and what is between is replaced.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
struct Change {
    front: usize,
    keep: usize,
    tail: usize,
}

fn change(old: &[&Line], new: &[Line]) -> Change {
    let mut best = Change { front: 0, keep: 0, tail: 0 };
    for front in 0..old.len() {
        let keep = old[front..].iter().zip(new).take_while(|(old, new)| old.same(new)).count();
        if keep > best.keep {
            best = Change { front, keep, tail: 0 };
        }
        // Only an open question and its answer are after it.
        if keep + 2 >= old.len() - front {
            break;
        }
    }
    let (old, new) = (&old[best.front + best.keep..], &new[best.keep..]);
    best.tail = old.iter().rev().zip(new.iter().rev()).take_while(|(old, new)| old.kind.from() == new.kind.from()).count();
    best
}

/// What a [`Chat`] shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Of {
    Conversation,
    Transcript,
}

/// Messages on a page.
pub struct Chat {
    reader: reader::Reader,
    pub root_focus: Option<FocusHandle>,
    of: Of,
    earlier: bool,
    store: Entity<Store>,
    list: ListState,
    // The standalone transcript is bottom-aligned. Its split counterpart starts
    // at the top and has its own reading position, but shares all message rows.
    split_list: Option<ListState>,
    rows: Vec<Entity<MessageView>>,
    /// The transcript the messages were made from.
    heard: std::sync::Arc<str>,
    /// A question that was sent from this window and waits for its answer.
    pub asked: Option<String>,
    /// The width of the window the heights of the messages were measured in.
    width: Pixels,
    /// How often a message that is done was drawn at another place than before.
    moved: Rc<Cell<usize>>,
}

/// Brings the messages to what the app has now. `seen` is false for what was there before this
/// window: nobody knows when it was said.
pub fn follow(chat: &Entity<Chat>, seen: bool, cx: &mut App) {
    let this = chat.read(cx);
    let state = &this.store.read(cx).state;
    let started = state.session_started_at;
    if this.of == Of::Transcript && ((started.is_some() && started != this.reader.started)
        || state.account.changing_profile || (!this.heard.is_empty() && state.transcript.is_empty() && state.heard_elsewhere().is_none())) {
        chat.update(cx, |chat, cx| chat.reset_reader(started, cx));
    }
    let this = chat.read(cx);
    let state = &this.store.read(cx).state;
    let (next, mode) = match this.of {
        Of::Conversation => (conversation(state, this.asked.as_deref()), state.active_mode().map(|mode| SharedString::from(mode.title.clone()))),
        Of::Transcript => {
            let other = state.heard_elsewhere();
            if other.is_none() && std::sync::Arc::ptr_eq(&this.heard, &state.transcript) {
                return;
            }
            let heard = other.as_ref().map_or(state.transcript.as_ref(), |other| other.transcript.as_str());
            if this.heard.as_ref() == heard {
                return;
            }
            let lines = other.as_ref().map_or_else(|| transcript(heard, &state.heard_at), |other| named(heard, other.speakers));
            let heard = if other.is_none() { state.transcript.clone() } else { heard.into() };
            chat.update(cx, |chat, _| chat.heard = heard);
            (lines, None)
        }
    };
    chat.update(cx, |chat, cx| chat.show(next, mode, seen, cx));
}

impl Chat {
    pub fn new(of: Of, store: &Entity<Store>) -> Self {
        // Speech grows from the bar upwards, as a channel does; an answer is read from its start.
        let list = ListState::new(0, if of == Of::Transcript { ListAlignment::Bottom } else { ListAlignment::Top }, px(200.));
        list.set_follow_mode(FollowMode::Tail);
        let split_list = (of == Of::Transcript).then(|| {
            let pane = ListState::new(0, ListAlignment::Top, px(200.));
            pane.set_follow_mode(FollowMode::Tail);
            pane
        });
        Self { of, reader: Default::default(), root_focus: None, earlier: false, split_list, store: store.clone(), list, rows: Vec::new(), heard: Default::default(), asked: None, width: px(0.), moved: Rc::default() }
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Goes to the end and stays there while the conversation grows.
    pub fn to_the_end(&mut self, cx: &mut Context<Self>) {
        self.list.set_follow_mode(FollowMode::Tail);
        cx.notify();
    }

    /// For the off-screen checks: how many messages there are and how many of them are in view, if
    /// the end is followed, and how often a message that is done moved.
    pub fn json(&self) -> serde_json::Value {
        let view = self.list.viewport_bounds();
        let visible = (0..self.rows.len()).filter(|ix| self.list.bounds_for_item(*ix).is_some_and(|row| row.intersects(&view))).count();
        serde_json::json!({ "messages": self.rows.len(), "visible": visible, "following": self.list.is_following_tail(), "moved": self.moved.get(), "reader": self.reader.json() })
    }

    fn show(&mut self, next: Vec<Line>, tag: Option<SharedString>, seen: bool, cx: &mut Context<Self>) {
        let Change { front, keep, tail } = {
            let old: Vec<&Line> = self.rows.iter().map(|row| &row.read(cx).line).collect();
            change(&old, &next)
        };
        let mut changed = false;
        if front > 0 {
            self.rows.drain(..front);
            self.list.splice(0..front, 0);
            if let Some(pane) = &self.split_list { pane.splice(0..front, 0); }
            changed = true;
        }
        let (old, new) = (keep..self.rows.len() - tail, keep..next.len() - tail);
        if !old.is_empty() || !new.is_empty() {
            let time = seen.then(now);
            let added: Vec<_> = next[new.clone()]
                .iter()
                .map(|line| {
                    let (store, line, time, tag) = (self.store.clone(), line.clone(), time.clone(), tag.clone().filter(|_| seen));
                    let reader = (self.of == Of::Transcript).then(|| cx.weak_entity());
                    cx.new(|_| MessageView { measurement: Default::default(), reader, index: Cell::new(0), store, line, time, mode: tag, mode_is_new: false, pointed: false, height: Rc::default(), at: Rc::default() })
                })
                .collect();
            self.list.splice(old.clone(), added.len());
            if let Some(pane) = &self.split_list { pane.splice(old.clone(), added.len()); }
            self.rows.splice(old, added);
            changed = true;
        }
        if self.of == Of::Transcript { self.read_lines(&next, cx); }
        for (ix, line) in next.into_iter().enumerate() {
            let row = self.rows[ix].clone();
            row.read(cx).index.set(ix);
            if row.read(cx).line == line {
                continue;
            }
            row.update(cx, |row, cx| {
                // An answer keeps the time it began at; another message in its place has its own.
                let editing = row.line.tools.as_ref().is_some_and(|tools| tools.shortened)
                    || line.tools.as_ref().is_some_and(|tools| tools.shortened);
                if !editing && !row.line.kind.pending() && row.line.text != line.text && !line.text.starts_with(&*row.line.text) {
                    row.time = seen.then(now);
                    row.mode = tag.clone().filter(|_| seen);
                }
                row.line = line;
                row.height.set(None);
                cx.notify();
            });
            self.list.remeasure_items(ix..ix + 1);
            if let Some(pane) = &self.split_list { pane.remeasure_items(ix..ix + 1); }
            changed = true;
        }
        if changed {
            if self.rows.is_empty() || (keep == 0 && tail == 0) {
                self.earlier = false;
            }
            self.mark_modes(cx);
            cx.notify();
        }
    }

    /// An answer says its mode only when it is another one than the answer before had.
    fn mark_modes(&mut self, cx: &mut Context<Self>) {
        let mut before: Option<SharedString> = None;
        for (ix, row) in self.rows.iter().enumerate() {
            let (mode, was) = (row.read(cx).mode.clone(), row.read(cx).mode_is_new);
            let Some(mode) = mode.filter(|_| row.read(cx).line.kind.from() == 1) else { continue };
            let new = before.as_ref().is_some_and(|before| *before != mode);
            before = Some(mode);
            if was != new {
                row.update(cx, |row, cx| {
                    row.mode_is_new = new;
                    row.height.set(None);
                    cx.notify();
                });
                self.list.remeasure_items(ix..ix + 1);
            }
        }
    }
}

fn clock(ms: i64) -> SharedString {
    chrono::DateTime::from_timestamp_millis(ms).map(|d| d.with_timezone(&chrono::Local).format("%-I:%M %p").to_string()).unwrap_or_default().into()
}

/// The time of a message. A still has always the same.
fn now() -> SharedString {
    if crate::shots::active() {
        return "10:12 AM".into();
    }
    chrono::Local::now().format("%-I:%M %p").to_string().into()
}

/// A time marker for the first words in the standalone transcript.
fn beginning(at: Option<i64>) -> Div {
    div()
        .relative()
        .px(t::PAGE_PAD)
        .py(px(16.))
        .flex()
        .items_center()
        .gap(px(12.))
        .child(kit::section_icon(icons::TRANSCRIPT, 40.))
        .child(div().flex_none().flex().flex_col()
            .child(kit::section_title("Meeting transcript"))
            .children(at.map(|ms| kit::help(format!("Started {}", super::format_date(ms))).whitespace_nowrap())))
        .child(div().flex_1().h(px(1.)).bg(t::divider()))
        .child(probe::probe("transcriptStart"))
}

/// Only include a question immediately before the latest reply. A screenshot,
/// pending request or error can appear without its own question.
fn turn_start(len: usize, before: Option<Kind>) -> usize {
    len.saturating_sub(if before == Some(Kind::Asked) { 2 } else { 1 })
}

impl Chat {
    fn speaker(&self, cx: &mut Context<Self>) -> AnyElement {
        let len = self.rows.len();
        let last = self.rows.last().expect("only rendered with messages");
        let before = len.checked_sub(2).map(|i| self.rows[i].read(cx).line.kind);
        let start = turn_start(len, before);
        let row = last.read(cx);
        let line = &row.line;
        let mut column = div().flex().flex_col().gap(px(20.)).w_full().max_w(px(790.)).px(px(36.)).py(px(24.)).flex_none();
        if start > 0 {
            let chat = cx.entity();
            let label = if self.earlier { "Hide earlier conversation" } else { "Earlier conversation" };
            column = column.child(div().border_b_1().border_color(t::divider()).pb(px(10.)).child(
                kit::button("earlier", label).quiet().icon(icons::DOWN).probe("earlierConversation").on_click(move |_, _, cx| {
                    chat.update(cx, |this, cx| {
                        this.earlier = !this.earlier;
                        cx.notify();
                    });
                })
            ));
            if self.earlier {
                column = column.children(self.rows[..start].iter().cloned());
            }
        }
        if start + 1 < len {
            column = column.child(div().type_body().text_color(t::help()).text_center().child(self.rows[start].read(cx).line.text.clone()));
        }
        if matches!(line.kind, Kind::Answered | Kind::Answering) {
            let body = markdown::speaker_answer(&line.text, &|code| row.act(Action::CopyText(code)));
            column = column.child(div().flex().items_center().justify_center().gap(px(9.)).type_heading().text_color(t::brand())
                .child(img(crate::assets::brand_bird()).size(px(30.))).child("Commit Bird"))
                .child(body);
            if line.current {
                column = column.child(row.reply_actions(last.entity_id().as_u64()).justify_center());
            }
        } else {
            column = column.child(last.clone());
        }
        div().id(("speaker-scroll", self.rows[start].entity_id().as_u64())).size_full().overflow_y_scroll()
            .child(div().w_full().min_h_full().flex().flex_col().items_center().justify_center().child(column))
            .child(probe::probe("speakerFocus")).into_any_element()
    }
}

impl Render for Chat {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = &self.store.read(cx).state;
        if self.of == Of::Conversation && !self.rows.is_empty()
            && state.workbench.settings.meeting_layout == commit_bird_core::workbench::settings::MeetingLayout::SpeakerFocus
        {
            return self.speaker(cx);
        }
        if self.rows.is_empty() { return div().flex_none().w_full().children(self.toolbar(cx)).into_any_element(); }
        let split = super::layout::split(state);
        let viewport = window.viewport_size().width;
        let width = match super::layout::widths(viewport) {
            (right, Some(left)) if split => if self.of == Of::Transcript { left } else { right },
            _ => viewport - crate::ui::desktop::nav() - px(1.),
        };
        let pane = if split { self.split_list.as_ref().unwrap_or(&self.list) } else { &self.list };
        if self.width != width {
            self.width = width;
            if !self.rows.is_empty() {
                self.list.remeasure_items(0..self.rows.len());
                if let Some(split) = &self.split_list { split.remeasure_items(0..self.rows.len()); }
            }
            self.rows.iter().for_each(|row| row.read(cx).height.set(None));
        }
        let (chat, moved, of) = (cx.entity(), self.moved.clone(), self.of);
        let rows = list(pane.clone(), move |ix, _, cx| {
            let Some(row) = chat.read(cx).rows.get(ix).cloned() else { return div().into_any_element() };
            let more = row.read(cx).line.kind == Kind::HeardMore;
            // It belongs to the first message, so the list has as many rows as there are messages.
            let start = (ix == 0 && of == Of::Transcript && !split).then(|| beginning(row.read(cx).line.at));
            // Paragraphs are 8 apart, with the 2 that every message has above and below its words.
            let next_turn = ix > 0 && row.read(cx).line.kind == Kind::Asked;
            let content = div().w_full().children(start)
                .when(next_turn, |d| d.child(div().mx(t::PAGE_PAD).mt(px(12.)).border_t_1().border_color(t::divider())))
                .child(div().w_full().pt(px(if more { 4. } else if of == Of::Conversation { 16. } else { 8. }))
                    .child(MessageView::place(row, &moved, cx)));
            div().w_full().flex().justify_center().child(content.when(of == Of::Conversation, |d| d.max_w(px(850.)))).into_any_element()
        });
        let name = if self.of == Of::Conversation { "conversation" } else { "heard" };
        let behind = !pane.is_following_tail() && !self.rows.is_empty();
        let jump_label = if of == Of::Conversation { "Jump to the newest".to_string() }
            else if !state.session_open() { "Last line".to_string() }
            else if self.reader.text.unread == 0 { "Return to live".to_string() }
            else { format!("Return to live · {} new", self.reader.text.unread) };
        let body = div().flex_1().min_h_0().relative()
            .child(rows.size_full().pt(px(4.)).pb(px(24.)))
            .child(kit::scrollbar(name.into(), pane))
            .when(behind, |d| {
                let jump = kit::button((name, 1_usize), jump_label).raised().icon(icons::DOWN)
                    .probe(if of == Of::Transcript { "returnLive" } else { "returnChat" })
                    .on_click(cx.listener(move |chat, _, _, cx| chat.resume(cx)));
                d.child(div().absolute().bottom(px(8.)).left_0().right_0().flex().justify_center().child(kit::floating_panel().occlude().child(jump)))
            });
        div().size_full().flex().flex_col().children(self.toolbar(cx)).child(body)
            .on_mouse_up(MouseButton::Left, cx.listener(|chat, _, _, _| chat.reader.drag = false))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|chat, _, _, _| chat.reader.drag = false))
            .into_any_element()
    }
}

/// One message.
struct MessageView {
    // The test driver may run between frames. Keep the last painted speech
    // bounds for the lifetime of this cached row, just like its height.
    measurement: Rc<Cell<Option<Bounds<Pixels>>>>,
    reader: Option<WeakEntity<Chat>>,
    index: Cell<usize>,
    store: Entity<Store>,
    line: Line,
    /// When it was first seen in this window.
    time: Option<SharedString>,
    /// The mode it was answered in, and if that is another one than for the answer before.
    mode: Option<SharedString>,
    mode_is_new: bool,
    /// The pointer is on it, so it has its toolbar.
    pointed: bool,
    /// How high it was drawn, until something of it changes.
    height: Rc<Cell<Option<Pixels>>>,
    /// Where it was drawn last.
    at: Rc<Cell<Option<Point<Pixels>>>>,
}

impl MessageView {
    /// What the names of all buttons in a message begin with.
    fn names(row: EntityId) -> String {
        format!("message-{}-", row.as_u64())
    }

    /// The message in the list: as it was drawn when that still holds. One whose button has its
    /// tooltip open is built anew, because the tooltip asks in every frame where the button is.
    fn place(row: Entity<Self>, moved: &Rc<Cell<usize>>, cx: &App) -> AnyElement {
        let this = row.read(cx);
        let done = !this.line.kind.pending();
        let known = this.height.get().filter(|_| done && !kit::tip_is_of(&Self::names(row.entity_id()), cx));
        let (height, at, moved) = (this.height.clone(), this.at.clone(), moved.clone());
        let note = move |bounds: Bounds<Pixels>, _: &mut Window, _: &mut App| {
            height.set(Some(bounds.size.height));
            if at.replace(Some(bounds.origin)).is_some_and(|before| before != bounds.origin) && done {
                moved.set(moved.get() + 1);
            }
        };
        let message = match known {
            Some(height) => row.cached(StyleRefinement::default().w_full().h(height)).into_any_element(),
            None => row.into_any_element(),
        };
        div().relative().w_full().child(message).child(canvas(note, |_, _, _, _| {}).absolute().top_0().left_0().size_full()).into_any_element()
    }

    fn reply_actions(&self, key: u64) -> Div {
        div().pb(px(4.)).flex().flex_wrap().gap(px(8.))
            .child(kit::button(("copy-reply", key), "Copy response").quiet().icon(icons::COPY).probe("copyReply").on_click(self.act(Action::CopyReply)))
            .when_some(self.line.tools.as_ref(), |d, tools| {
                let (label, icon, hint, action) = if tools.shortening {
                    ("Stop shortening", icons::STOP, "Cancel and keep the original", Action::CancelChat)
                } else if tools.shortened {
                    ("Restore", icons::RESET, "Show the original answer", Action::ShortenReply)
                } else {
                    ("Shorten", icons::IMPROVE, "Shorten this answer with your AI agent", Action::ShortenReply)
                };
                let d = d.child(kit::button(("shorten-reply", key), label).quiet().icon(icon)
                    .tip(kit::Tip::new(hint)).probe(if tools.shortening { "stopShortening" } else if tools.shortened { "restoreReply" } else { "shortenReply" })
                    .on_click(self.act(action)));
                if tools.shortening { return d; }
                let (label, icon, hint, action) = match &tools.saved_id {
                    Some(id) => ("Saved", icons::CHECK, "Remove this version from saved answers", Action::RemoveSavedAnswer(id.clone())),
                    None => ("Save", icons::SAVED, "Save this version on this PC", Action::SaveReply),
                };
                d.child(kit::button(("save-reply", key), label).quiet().icon(icon)
                    .tip(kit::Tip::new(hint)).probe(if tools.saved_id.is_some() { "unsaveReply" } else { "saveReply" })
                    .on_click(self.act(action)))
            })
            .when_some(self.line.improve, |d, can| {
                d.child(kit::button(("improve-solution", key), "Improve solution").quiet().icon(icons::IMPROVE).disabled(!can).on_click(self.act(Action::ImproveSolution)))
            })
    }

    fn act(&self, action: Action) -> kit::Click {
        super::act(&self.store, action)
    }
}

/// Who it is from, and beside it what is said in small letters: on the same base line, which is 2
/// lower than the middle of the line `kit::message` has for both.
fn head(name: SharedString, beside: impl IntoIterator<Item = SharedString>) -> Div {
    div()
        .absolute()
        .top(px(-22.))
        .left_0()
        .flex()
        .gap(px(8.))
        .whitespace_nowrap()
        .child(div().type_body().font_weight(t::WEIGHT_NAME).text_color(if name == "Commit Bird" { t::brand() } else { t::strong() }).child(name))
        .children(beside.into_iter().map(|text| kit::small(text).mt(px(5.))))
}

impl Render for MessageView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let line = &self.line;
        probe::message_built(line.kind.pending());
        // Tooltips are found by the name of their control, so no two messages may share one.
        let (key, names) = (cx.entity_id().as_u64(), Self::names(cx.entity_id()));
        let (name, picture) = match line.kind {
            Kind::Heard if line.who.is_some() => ("", kit::avatar(line.who.clone().unwrap_or_default(), 40.).into_any_element()),
            Kind::Heard | Kind::HeardMore => ("Meeting audio", kit::avatar("Meeting audio", 40.).icon(icons::AUDIO).into_any_element()),
            Kind::Asked => ("You", kit::avatar("You", 40.).icon(icons::PERSON).into_any_element()),
            _ => ("Commit Bird", kit::AppPicture.into_any_element()),
        };
        let mode = self.mode.clone().filter(|_| self.mode_is_new);
        let name = line.who.clone().unwrap_or(name.into());
        let head = head(name, mode.into_iter().chain(line.at.map(clock).or(self.time.clone())));
        // The name is drawn by `head`, over the first line of the message.
        let message = kit::message(("message", key), "")
            .picture(picture)
            .when(!line.current && line.kind != Kind::Working && line.kind != Kind::HeardMore, |m| {
                let copy = kit::icon_button(SharedString::from(format!("{names}copy")), icons::COPY, "Copy").probe("copyMessage").on_click(self.act(Action::CopyText(line.text.to_string())));
                m.tool(copy).look(if self.pointed { kit::Look::Hover } else { kit::Look::Rest })
            });
        let first = |words: AnyElement| div().relative().child(head).child(words);
        let content = match line.kind {
            // The time begins where the pictures begin, on the base line of the words. Without AM or
            // PM, which the first one has: there is room for the digits only.
            Kind::HeardMore => kit::message_more(("message", key), None)
                .children(line.at.map(clock).map(|time| SharedString::from(time.split(' ').next().unwrap_or_default().to_string())).map(|time| div().absolute().left(t::PAGE_PAD).top(px(7.)).child(kit::small(time))))
                .child(self.speech(cx))
                .into_any_element(),
            Kind::Heard => message.body(first(self.speech(cx).into_any_element())).into_any_element(),
            Kind::Asked => message.body(first(line.text.clone().into_any_element())).into_any_element(),
            Kind::Working => message.body(first(div().flex().items_center().gap(px(8.)).text_color(t::help()).child(kit::spinner(16.)).child(line.text.clone()).into_any_element())).into_any_element(),
            Kind::Failed => message.error(true).body(first(div().font_weight(t::WEIGHT_ATTENTION).child("Something needs attention").into_any_element())).body(line.text.clone()).into_any_element(),
            Kind::Answered | Kind::Answering => message
                .body(first(markdown::render_at(&line.text, 16., t::text().into(), &names, &|code| self.act(Action::CopyText(code))).into_any_element()))
                .when(line.current, |m| {
                    // Always in view under the newest answer: one press, and Tab reaches them. They
                    // are quieter than the answer, and their icons begin where its words begin.
                    m.body(self.reply_actions(key).ml(px(-8.)))
                })
                .into_any_element(),
        };
        div().id("row").w_full().child(content).on_hover(cx.listener(|this, on: &bool, _, cx| {
            this.pointed = *on;
            cx.notify();
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::{Change, Kind, Line, change, conversation, paragraphs};
    use crate::model::{AppState, OverlayState, Status, Turn};
    use crate::shots::base_state;

    #[test]
    fn speaker_keeps_only_the_question_for_the_latest_turn() {
        assert_eq!(super::turn_start(1, None), 0);
        assert_eq!(super::turn_start(4, Some(Kind::Asked)), 2);
        assert_eq!(super::turn_start(3, Some(Kind::Answered)), 2);
    }

    #[test]
    fn what_an_agent_heard_has_the_name_of_everybody_who_spoke() {
        use commit_bird_core::workbench::meetings::Spoken;
        let mut spoken = Spoken::default();
        spoken.say(Some("Priya"), "Hello.");
        spoken.say(Some("Bob"), "Priya: I pay for it.");
        spoken.say(None, "Somebody is here too.");
        let lines = super::named(&spoken.transcript(), &spoken.speakers());
        let seen: Vec<_> = lines.iter().map(|l| (l.kind, l.who.as_deref(), &*l.text)).collect();
        assert_eq!(seen, [(Kind::Heard, Some("Priya"), "Hello."), (Kind::Heard, Some("Bob"), "Priya: I pay for it."), (Kind::Heard, Some("Unknown speaker"), "Somebody is here too.")]);
    }

    #[test]
    fn a_paragraph_has_the_time_it_was_heard_and_the_text_none() {
        use crate::model::heard_marks;
        let (first, second) = ("Hello. ", "Hello. How are you?\n\nFine.");
        let marks = heard_marks(vec![], "", first, 1_000);
        let marks = heard_marks(marks, first, second, 61_000);
        assert_eq!(marks, [(0, 1_000), (7, 61_000)]);
        let lines = super::transcript(second, &marks);
        assert_eq!(lines.iter().map(|l| (&*l.text, l.at)).collect::<Vec<_>>(), [("Hello. How are you?", Some(1_000)), ("Fine.", Some(61_000))]);
        // Nobody knows when the words of before were heard.
        assert_eq!(super::transcript(second, &[])[0].at, None);
        assert_eq!(super::transcript(second, &[(9, 5)])[0].at, None);
        // In the same minute the second one has no time, and the next minute has one again.
        let times = |marks: &[(usize, i64)]| super::transcript("One.\n\nTwo.\n\nThree.", marks).iter().map(|line| line.at).collect::<Vec<_>>();
        assert_eq!(times(&[(0, 61_000), (6, 119_000), (12, 120_000)]), [Some(61_000), None, Some(120_000)]);
        assert_eq!(times(&[(6, 119_000)]), [None, Some(119_000), None]);
        // Other words in the place of old ones are new, what is the same keeps its time.
        assert_eq!(heard_marks(marks.clone(), second, "Hello. Who is it?", 90_000), [(0, 1_000), (7, 90_000)]);
        assert_eq!(heard_marks(marks.clone(), second, second, 90_000), marks);
    }

    fn turns(range: std::ops::Range<usize>) -> Vec<Turn> {
        range.map(|n| Turn { question: format!("question {n}"), answer: format!("answer {n}") }).collect()
    }

    fn moved(old: &[Line], new: &[Line]) -> Change {
        change(&old.iter().collect::<Vec<_>>(), new)
    }

    #[test]
    fn a_growing_answer_changes_only_itself() {
        let mut s = AppState { conversation: turns(0..3), latest_reply: "answer 2".into(), ..base_state() };
        let before = conversation(&s, None);
        assert_eq!(before.len(), 6);
        assert!(before[5].current);
        (s.busy, s.chat_active) = (true, true);
        let waiting = conversation(&s, Some("question 3"));
        assert_eq!((waiting[6].kind, waiting[7].kind), (Kind::Asked, Kind::Working));
        assert_eq!(moved(&before, &waiting), Change { front: 0, keep: 6, tail: 0 });
        // While the next question is pending, the last completed answer
        // keeps its identity and copy button, but cannot start another edit.
        let mut stable = before.clone();
        assert!(stable[5].tools.take().is_some());
        assert_eq!(stable[..], waiting[..6]);
        s.overlay = OverlayState { status: Status::Answer, text: "answer".into(), label: None };
        s.latest_reply = "answer".into();
        let first = conversation(&s, Some("question 3"));
        assert_eq!(moved(&waiting, &first), Change { front: 0, keep: 7, tail: 1 });
        assert!(first[7].current && !first[5].current);
        assert!(first[7].tools.is_none());
        s.overlay.text = "answer 3".into();
        s.latest_reply = "answer 3".into();
        let more = conversation(&s, Some("question 3"));
        assert_eq!(first[..7], more[..7]);
        // Done: the turn is in the conversation, and the same two messages stay.
        (s.busy, s.chat_active, s.conversation) = (false, false, turns(0..4));
        let done = conversation(&s, None);
        assert_eq!(moved(&more, &done), Change { front: 0, keep: 8, tail: 0 });
        assert!(done[7].current && done[7].tools.is_some());
    }

    #[test]
    fn the_short_version_changes_only_the_displayed_answer() {
        let mut s = AppState { conversation: turns(0..2), latest_reply: "answer 1".into(), ..base_state() };
        let full = conversation(&s, None);
        s.reply_edit = crate::model::ReplyEdit::Short { text: "one".into(), visible: true };
        let short = conversation(&s, None);
        assert_eq!(full[..3], short[..3]);
        assert_eq!(&*short[3].text, "one");
        assert!(short[3].tools.as_ref().unwrap().shortened);
        assert_eq!(s.conversation[1].answer, "answer 1");
        assert_eq!(s.latest_reply, "answer 1");
        s.latest_reply = "new partial answer".into();
        assert_eq!(s.displayed_reply(), "new partial answer");
        assert!(conversation(&s, None).last().unwrap().tools.is_none());
    }

    #[test]
    fn only_code_can_be_improved_and_not_while_the_app_is_busy() {
        let code = "Use a set:\n```python\nseen = set()\n```";
        let mut s = AppState { conversation: turns(0..1), latest_reply: "answer 0".into(), ..base_state() };
        assert_eq!(conversation(&s, None)[1].improve, None);
        s.conversation[0].answer = code.into();
        s.latest_reply = code.into();
        assert_eq!(conversation(&s, None)[1].improve, Some(true));
        s.busy = true;
        assert_eq!(conversation(&s, None)[1].improve, Some(false));
    }

    #[test]
    fn the_oldest_turn_goes_at_the_front() {
        let mut s = AppState { conversation: turns(0..16), busy: true, chat_active: true, ..base_state() };
        s.overlay = OverlayState { status: Status::Answer, text: "answer 1".into(), label: None };
        let before = conversation(&s, Some("question 16"));
        (s.busy, s.chat_active, s.conversation) = (false, false, turns(1..17));
        assert_eq!(moved(&before, &conversation(&s, None)), Change { front: 2, keep: 31, tail: 1 });
    }

    #[test]
    fn a_spoken_question_comes_in_above_its_answer() {
        let mut s = AppState { conversation: turns(0..1), busy: true, chat_active: true, ..base_state() };
        s.overlay = OverlayState { status: Status::Answer, text: "answer 1".into(), label: None };
        let before = conversation(&s, None);
        (s.busy, s.chat_active, s.conversation) = (false, false, turns(0..2));
        assert_eq!(moved(&before, &conversation(&s, None)), Change { front: 0, keep: 2, tail: 1 });
    }

    #[test]
    fn errors_and_replies_without_a_question_are_shown() {
        let mut s = AppState { latest_reply: "left over".into(), ..base_state() };
        s.overlay = OverlayState { status: Status::Error, text: "No key".into(), label: None };
        let lines = conversation(&s, None);
        assert_eq!(lines.iter().map(|l| l.kind).collect::<Vec<_>>(), [Kind::Answered, Kind::Failed]);
        assert!(lines[0].current);
        // Notes are being written: the answer on the overlay is an old one, nothing is added.
        let s = AppState { busy: true, conversation: turns(0..1), latest_reply: "answer 0".into(), overlay: OverlayState { status: Status::Answer, text: "answer 0".into(), label: None }, ..base_state() };
        assert_eq!(conversation(&s, None).len(), 2);
        assert!(conversation(&base_state(), None).is_empty());
    }

    #[test]
    fn speech_is_cut_after_sentences_and_stays_cut() {
        let sentence = "We looked at the numbers of the last week and they are fine. ";
        let text = sentence.repeat(12);
        let pieces = paragraphs(&text);
        assert!(pieces.len() > 1 && pieces.iter().all(|p| p.ends_with('.')));
        assert_eq!(pieces.join(" "), text.trim());
        let longer = format!("{text}And one more thing");
        let more = paragraphs(&longer);
        assert_eq!(pieces[..pieces.len() - 1], more[..pieces.len() - 1]);
        assert_eq!(paragraphs("one\n\n\n\ntwo"), ["one", "two"]);
        assert!(paragraphs("  \n\n ").is_empty());
    }
}
