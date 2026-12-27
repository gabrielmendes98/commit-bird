//! Per-window transcript state. All offsets are UTF-8 byte offsets into speech only.
use super::*;
use crate::ui::fields;
use gpui_kit::component::input::{InputEvent, InputState};
use std::ops::Range;

#[derive(Clone, Debug, PartialEq)]
struct Hit {
    row: usize,
    bytes: Range<usize>,
}

type Cursor = (usize, usize);

#[derive(Default)]
pub(super) struct Passages {
    words: Vec<SharedString>,
    query: Option<regex::Regex>,
    hits: Vec<Hit>,
    current: Option<usize>,
    removed: bool,
    selection: Option<(Cursor, Cursor)>,
    pub(super) unread: usize,
}

impl Passages {
    fn hit(&self) -> Option<&Hit> {
        self.current.and_then(|index| self.hits.get(index))
    }

    fn search(&mut self, text: &str) {
        self.query = if text.is_empty() {
            None
        } else {
            regex::RegexBuilder::new(&regex::escape(text)).case_insensitive(true).build().ok()
        };
        self.removed = false;
        self.hits.clear();
        self.current = None;
        self.index_from(0);
    }

    fn index_from(&mut self, start: usize) {
        let Some(pattern) = &self.query else { return };
        let old = self.hit().cloned();
        self.hits.truncate(self.hits.partition_point(|hit| hit.row < start));
        for (row, text) in self.words.iter().enumerate().skip(start) {
            self.hits.extend(pattern.find_iter(text).map(|m| Hit { row, bytes: m.range() }));
        }
        if let Some(old) = old {
            self.current = self.hits.iter().position(|hit| *hit == old);
            self.removed = self.current.is_none();
        } else if !self.removed && !self.hits.is_empty() {
            self.current = Some(0);
        }
    }

    fn replace(&mut self, lines: &[Line], following: bool) {
        let same = self.words.iter().zip(lines).take_while(|(a, b)| **a == b.text).count();
        if following {
            self.unread = 0;
        } else if !self.words.is_empty() {
            self.unread += lines.len().saturating_sub(self.words.len());
        }
        // Do not copy unrelated words if an earlier passage was corrected.
        if let Some((a, b)) = self.selection {
            let (first, last) = (a.min(b), a.max(b));
            if (first.0..=last.0).any(|i| {
                let Some(new) = lines.get(i) else { return true };
                let end = if i == last.0 { last.1 } else { self.words[i].len() };
                !new.text.starts_with(&self.words[i][..end])
            }) {
                self.selection = None;
            }
        }
        self.words.truncate(same);
        self.words.extend(lines[same..].iter().map(|line| line.text.clone()));
        self.index_from(same);
    }

    fn step(&mut self, back: bool) {
        let n = self.hits.len();
        if n == 0 {
            return;
        }
        self.current =
            Some(if back { (self.current.unwrap_or(0) + n - 1) % n } else { self.current.map_or(0, |i| (i + 1) % n) });
        self.removed = false;
    }

    fn label(&self) -> String {
        if self.removed {
            return format!("Match changed · {} left", self.hits.len());
        }
        match self.current {
            Some(i) => format!("{} of {}", i + 1, self.hits.len()),
            None if self.query.is_some() => "No results".into(),
            None => String::new(),
        }
    }

    fn range(&self, row: usize) -> Option<Range<usize>> {
        let (a, b) = self.selection?;
        let (start, end) = (a.min(b), a.max(b));
        if row < start.0 || row > end.0 {
            return None;
        }
        let from = if row == start.0 { start.1 } else { 0 };
        let to = if row == end.0 { end.1 } else { self.words.get(row)?.len() };
        (from < to).then_some(from..to)
    }

    fn copy(&self) -> Option<String> {
        let (a, b) = self.selection?;
        let text = (a.min(b).0..=a.max(b).0)
            .filter_map(|i| self.range(i).map(|range| &self.words[i][range]))
            .collect::<Vec<_>>()
            .join("\n");
        (!text.is_empty()).then_some(text)
    }
}

struct Find {
    field: Entity<InputState>,
    previous: Option<FocusHandle>,
    _watch: Subscription,
}

#[derive(Default)]
pub(super) struct Reader {
    pub(super) text: Passages,
    find: Option<Find>,
    pub(super) drag: bool,
    pub(super) started: Option<std::time::Instant>,
}

impl Reader {
    pub(super) fn json(&self) -> serde_json::Value {
        serde_json::json!({"open": self.find.is_some(), "result": self.text.label(), "new": self.text.unread,
            "selected": self.text.selection.is_some_and(|(a,b)| a != b)})
    }
}

impl Chat {
    fn lists(&self) -> impl Iterator<Item = &ListState> {
        std::iter::once(&self.list).chain(self.split_list.iter())
    }

    pub(super) fn reset_reader(&mut self, started: Option<std::time::Instant>, cx: &mut Context<Self>) {
        self.reader = Reader { started, ..Default::default() };
        self.reader.text.words = self.rows.iter().map(|row| row.read(cx).line.text.clone()).collect();
        self.resume(cx);
    }

    pub(super) fn read_lines(&mut self, lines: &[Line], cx: &mut Context<Self>) {
        let waiting = self.reader.text.hits.is_empty();
        let following = self.lists().all(|pane| pane.is_following_tail());
        self.reader.text.replace(lines, following);
        if waiting && self.reader.text.hit().is_some() {
            self.reveal(cx);
        }
    }

    fn pause(&self) {
        for pane in self.lists() {
            pane.set_follow_mode(FollowMode::Normal);
        }
    }

    pub(super) fn resume(&mut self, cx: &mut Context<Self>) {
        self.reader.text.unread = 0;
        self.reader.text.selection = None;
        self.reader.drag = false;
        for pane in self.lists() {
            pane.set_follow_mode(FollowMode::Tail);
        }
        self.refresh_text(cx);
    }

    fn refresh_text(&self, cx: &mut Context<Self>) {
        for row in &self.rows {
            if row.read(cx).height.take().is_some() {
                row.update(cx, |_, cx| cx.notify());
            }
        }
        cx.notify();
    }

    fn reveal(&self, cx: &mut Context<Self>) {
        if let Some(hit) = self.reader.text.hit() {
            self.pause();
            for pane in self.lists() {
                pane.scroll_to(ListOffset { item_ix: hit.row, offset_in_item: px(0.) });
            }
        }
        self.refresh_text(cx);
    }

    fn navigate(&mut self, back: bool, cx: &mut Context<Self>) {
        self.reader.text.step(back);
        self.reveal(cx);
    }

    fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.reader.find.is_none() {
            let previous = window.focused(cx);
            let field = fields::new_input("", "Find in transcript", false, window, cx);
            let watch = cx.subscribe(&field, |chat, field, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    chat.reader.text.search(&fields::input_value(&field, cx));
                    chat.reveal(cx);
                }
            });
            self.reader.find = Some(Find { field, previous, _watch: watch });
        }
        let field = &self.reader.find.as_ref().unwrap().field;
        field.update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    pub(crate) fn match_visible(&self, cx: &App) -> bool {
        self.reader.text.hit().is_some_and(|hit| self.passage_bounds(hit.row, cx).is_some())
    }

    pub(crate) fn passage_bounds(&self, row: usize, cx: &App) -> Option<Bounds<Pixels>> {
        let view = self.rows.get(row)?.read(cx);
        view.height.get()?;
        let bounds = view.measurement.get()?;
        self.list.viewport_bounds().contains(&bounds.center()).then_some(bounds)
    }

    pub(crate) fn replay_query(&self, value: String, window: &mut Window, cx: &mut App) {
        if let Some(find) = &self.reader.find {
            find.field.update(cx, |input, cx| {
                input.set_value(value, window, cx);
                cx.emit(InputEvent::Change);
            });
        }
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(find) = self.reader.find.take() {
            if let Some(focus) = find.previous {
                window.focus(&focus, cx);
            }
            self.reader.text.search("");
            self.refresh_text(cx);
        }
    }

    pub(super) fn toolbar(&self, cx: &Context<Self>) -> Option<Div> {
        let find = self.reader.find.as_ref()?;
        let enabled = !self.reader.text.hits.is_empty();
        Some(
            div()
                .flex_none()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(4.))
                .px(px(12.))
                .py(px(6.))
                .child(
                    div()
                        .min_w(px(110.))
                        .flex_1()
                        .child(kit::search_field(&find.field).compact().probe("transcriptQuery")),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(2.))
                        .child(kit::small(self.reader.text.label()))
                        .child(
                            kit::icon_button("prev-hit", icons::UP, "Previous · Shift+Enter")
                                .disabled(!enabled)
                                .probe("previousHit")
                                .on_click(cx.listener(|chat, _, _, cx| chat.navigate(true, cx))),
                        )
                        .child(
                            kit::icon_button("next-hit", icons::DOWN, "Next · Enter")
                                .disabled(!enabled)
                                .probe("nextHit")
                                .on_click(cx.listener(|chat, _, _, cx| chat.navigate(false, cx))),
                        )
                        .child(
                            kit::icon_button("close-find", icons::CLOSE, "Close Find · Escape")
                                .probe("closeFind")
                                .on_click(cx.listener(|chat, _, window, cx| chat.close(window, cx))),
                        ),
                ),
        )
    }

    fn select(&mut self, point: Cursor, down: bool, cx: &mut Context<Self>) {
        if down {
            self.pause();
            self.reader.drag = true;
            self.reader.text.selection = Some((point, point));
        } else if self.reader.drag
            && let Some((_, end)) = &mut self.reader.text.selection
            && *end != point
        {
            *end = point;
        } else {
            return;
        }
        self.refresh_text(cx);
    }
}

pub(in crate::ui) fn find_button(chat: &Entity<Chat>) -> impl IntoElement {
    let chat = chat.clone();
    kit::icon_button("transcript-find", icons::SEARCH, "Find in transcript")
        .probe("findTranscript")
        .on_click(move |_, window, cx| chat.update(cx, |chat, cx| chat.open(window, cx)))
}

pub(in crate::ui) fn shortcut(
    view: &mut crate::ui::workspace::WorkspaceView,
    event: &KeyDownEvent,
    window: &mut Window,
    cx: &mut Context<crate::ui::workspace::WorkspaceView>,
) {
    let state = &view.store.read(cx).state;
    let visible = state.page == crate::model::Page::Transcript
        || (super::super::layout::split(state)
            && (state.session_open() || !view.page_state.conversation.read(cx).is_empty())
            && !matches!(view.audio.panel, crate::ui::audio::Panel::Quick | crate::ui::audio::Panel::Prep)
            && (super::super::layout::widths(window.viewport_size().width).1.is_some()
                || view.page_state.split_transcript));
    // Sessions deliberately enable the focused meeting shell. The visible
    // reader there needs the same shortcuts even while capture is paused.
    if !visible || state.work_locked() || state.stealth || view.onboarding.showing(state) || kit::dialog_is_open(cx) {
        return;
    }
    let chat = &view.page_state.heard;
    let reader = &chat.read(cx).reader;
    let editing = reader.find.as_ref().is_some_and(|find| find.field.read(cx).focus_handle(cx).is_focused(window));
    if !editing && !view.focus.is_focused(window) {
        return;
    }
    let key = &event.keystroke;
    let mods = key.modifiers;
    let primary =
        if cfg!(target_os = "macos") { mods.platform && !mods.control } else { mods.control && !mods.platform };
    match key.key.as_str() {
        "f" if primary && !mods.alt && !mods.shift => chat.update(cx, |chat, cx| chat.open(window, cx)),
        "c" if primary && !mods.alt && !mods.shift && !editing => {
            let Some(words) = reader.text.copy() else { return };
            crate::clipboard::copy(words, cx);
        }
        "enter" if editing && !mods.control && !mods.platform && !mods.alt => {
            chat.update(cx, |chat, cx| chat.navigate(mods.shift, cx))
        }
        "escape" if reader.find.is_some() && !mods.modified() => chat.update(cx, |chat, cx| chat.close(window, cx)),
        _ => return,
    }
    cx.stop_propagation();
    window.prevent_default();
}

impl MessageView {
    pub(super) fn speech(&self, cx: &App) -> Div {
        let Some(chat) = self.reader.as_ref().and_then(WeakEntity::upgrade) else {
            return kit::spoken(self.line.text.clone());
        };
        let row = self.index.get();
        let text = &chat.read(cx).reader.text;
        let selected = text.range(row);
        let mark = text.hit().filter(|hit| hit.row == row).map(|hit| hit.bytes.clone());
        let mut highlights = Vec::new();
        for (range, color) in [(selected.clone(), t::link()), (mark, t::yellow())] {
            if let Some(range) = range
                && !highlights
                    .iter()
                    .any(|(r, _): &(Range<usize>, HighlightStyle)| r.end > range.start && r.start < range.end)
            {
                highlights.push((
                    range,
                    HighlightStyle {
                        background_color: Some(t::wash_border(color).into()),
                        color: Some(t::strong().into()),
                        ..Default::default()
                    },
                ));
            }
        }
        highlights.sort_by_key(|(r, _)| r.start);
        let words = StyledText::new(self.line.text.clone()).with_highlights(highlights);
        let start = words.layout().clone();
        let next = start.clone();
        let down = chat.downgrade();
        let moved = down.clone();
        div()
            .max_w(px(860.))
            .relative()
            .cursor_text()
            .child(words)
            .when(std::env::var_os("COMMIT_BIRD_AUTOMATION").is_some(), |d| {
                let measured = self.measurement.clone();
                d.child(
                    canvas(move |bounds, _, _| measured.set(Some(bounds)), |_, _, _, _| {})
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                )
            })
            .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                let at = start.index_for_position(event.position).unwrap_or_else(|end| end);
                let _ = down.update(cx, |chat, cx| {
                    if let Some(focus) = &chat.root_focus {
                        window.focus(focus, cx);
                    }
                    chat.select((row, at), true, cx);
                });
            })
            .on_mouse_move(move |event, _, cx| {
                if event.dragging() {
                    let at = next.index_for_position(event.position).unwrap_or_else(|end| end);
                    let _ = moved.update(cx, |chat, cx| chat.select((row, at), false, cx));
                }
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{Kind, Line, Passages};

    fn rows(words: &[&str]) -> Vec<Line> {
        words.iter().map(|s| Line::new(Kind::HeardMore, s.to_string())).collect()
    }

    #[test]
    fn correction_never_moves_to_an_unrelated_match() {
        let mut text = Passages::default();
        text.replace(&rows(&["one", "One", "ONE"]), true);
        text.search("one");
        text.step(false);
        text.replace(&rows(&["one", "updated", "ONE"]), false);
        assert!(text.removed && text.hit().is_none());
        assert_eq!(text.label(), "Match changed · 2 left");
        text.replace(&rows(&["one", "updated", "ONE", "one"]), false);
        assert!(text.hit().is_none());
        assert_eq!(text.unread, 1);
        text.step(true);
        assert_eq!(text.label(), "3 of 3");
    }

    #[test]
    fn exact_unicode_selection_works_in_both_directions_and_excludes_metadata() {
        let mut text = Passages::default();
        let mut lines = rows(&["Hi 👋", "Café [a].", "fin."]);
        lines[0].at = Some(100);
        lines[0].who = Some("Alice".into());
        text.replace(&lines, true);
        text.search("CAFÉ [a].");
        assert_eq!(text.hit().unwrap().bytes, 0..10);
        let ends = ((0, 3), (2, 2));
        for selection in [ends, (ends.1, ends.0)] {
            text.selection = Some(selection);
            assert_eq!(text.copy().as_deref(), Some("👋\nCafé [a].\nfi"));
        }
        text.replace(&lines, false);
        assert_eq!(text.unread, 0);
        text.replace(&rows(&["Hi 👋", "corrected", "fin."]), false);
        assert!(text.copy().is_none());
        text.selection = Some(((0, 1), (0, 1)));
        assert!(text.copy().is_none());
    }

    #[test]
    fn confirmation_boundaries_count_only_new_rows_and_search_is_local() {
        let mut text = Passages::default();
        text.replace(&super::super::transcript("First", &[(0, 1)]), true);
        text.search("staging");
        assert_eq!(text.label(), "No results");
        let rows = super::super::transcript("First staging last", &[(0, 1), (5, 2), (13, 3)]);
        text.replace(&rows, false);
        text.replace(&rows, false);
        assert_eq!(text.unread, 2);
        assert_eq!(text.label(), "1 of 1");
        text.replace(&super::super::transcript("First staging later", &[(0, 1), (5, 2), (13, 3), (16, 4)]), false);
        assert_eq!(text.unread, 2);
        assert_eq!(text.hit().unwrap().row, 1);
    }
}
