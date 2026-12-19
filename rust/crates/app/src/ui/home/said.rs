//! The transcript of a saved meeting, drawn only where the page shows it.
//!
//! The page scrolls as a whole, so this is no list of its own. Every paragraph has a height: a
//! guess at first, then the one it was drawn with. What is out of view takes its height and nothing
//! else. The guesses are put right a few at a time after the meeting was opened, from the top down,
//! so that an hour of talk opens at once and the scrollbar is true a moment later.
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui_kit::*;

use super::chat::paragraphs;
use crate::theme as t;
use crate::ui::kit::{self, icons};
use crate::ui::workspace::WorkspaceView;

/// How many paragraphs out of view are measured in one frame.
const STEP: usize = 16;
/// How far beyond what is seen paragraphs are drawn.
const MARGIN: f32 = 300.;
/// What a paragraph is taken for until it was drawn: so many letters in a line of 22, and the 8
/// between two paragraphs.
const LETTERS: usize = 110;

struct Piece {
    words: SharedString,
    height: f32,
    /// The width it was measured in, 0 when it was not yet.
    width: f32,
}

#[derive(Clone, Default)]
pub struct Said {
    pieces: Rc<RefCell<Vec<Piece>>>,
    /// Where it begins in the window, and how wide it is, as it was drawn last.
    place: Rc<Cell<Option<(f32, f32)>>>,
}

impl Said {
    pub fn new(transcript: &str) -> Self {
        let piece = |words: &str| Piece { words: words.to_string().into(), height: (words.chars().count().div_ceil(LETTERS) * 22 + 8) as f32, width: 0. };
        Self { pieces: Rc::new(RefCell::new(paragraphs(transcript).into_iter().map(piece).collect())), place: Rc::default() }
    }

    /// Which paragraphs are drawn, when those from `top` to `bottom` are seen: those, and the next
    /// ones whose height is a guess.
    fn chosen(&self, top: f32, bottom: f32, width: f32) -> Vec<bool> {
        let (mut y, mut left) = (0., STEP);
        let chosen = |piece: &Piece| {
            let seen = y + piece.height >= top && y <= bottom;
            y += piece.height;
            seen || (piece.width != width && left.checked_sub(1).map(|rest| left = rest).is_some())
        };
        self.pieces.borrow().iter().map(chosen).collect()
    }

    /// For the off-screen checks: how many paragraphs there are, and how many heights are guesses.
    pub fn json(&self) -> serde_json::Value {
        let pieces = self.pieces.borrow();
        serde_json::json!({ "paragraphs": pieces.len(), "guessed": pieces.iter().filter(|piece| piece.width == 0.).count() })
    }

    pub fn draw(&self, view: &WorkspaceView, window: &Window, cx: &mut Context<WorkspaceView>) -> Div {
        let seen = view.main_scroll.bounds();
        let (from, width) = self.place.get().unwrap_or((f32::from(seen.top()), 0.));
        let screen = f32::from(window.viewport_size().height);
        // Before it was drawn once nobody knows where it is: then it begins at the top of the page.
        let chosen = self.chosen(-from - MARGIN, screen - from + MARGIN, width);
        let (place, entity) = (self.place.clone(), cx.entity().downgrade());
        let pieces = self.pieces.clone();
        let where_it_is = canvas(
            move |bounds, window, _| {
                let now = (f32::from(bounds.top()), f32::from(bounds.size.width).round());
                let moved = place.replace(Some(now)).is_none_or(|before| before.1 != now.1);
                // Until every height is known there is another frame after this one.
                if moved || pieces.borrow().iter().any(|piece| piece.width != now.1) {
                    window.on_next_frame(move |_, cx| drop(entity.update(cx, |_, cx| cx.notify())));
                }
            },
            |_, _, _, _| {},
        );
        let mut rows: Vec<AnyElement> = Vec::new();
        let mut room = 0.;
        for (n, (piece, drawn)) in self.pieces.borrow().iter().zip(chosen).enumerate() {
            if !drawn {
                room += piece.height;
                continue;
            }
            if room > 0. {
                rows.push(div().flex_none().h(px(std::mem::take(&mut room))).into_any_element());
            }
            rows.push(self.row(n, piece.words.clone()).into_any_element());
        }
        if room > 0. {
            rows.push(div().flex_none().h(px(room)).into_any_element());
        }
        div().relative().flex().flex_col().children(rows).child(where_it_is.absolute().top_0().left_0().size_full())
    }

    fn row(&self, n: usize, words: SharedString) -> Div {
        let pieces = self.pieces.clone();
        let measure = canvas(
            move |bounds, _, _| {
                if let Some(piece) = pieces.borrow_mut().get_mut(n) {
                    (piece.height, piece.width) = (f32::from(bounds.size.height), f32::from(bounds.size.width).round());
                }
            },
            |_, _, _, _| {},
        );
        // A message keeps 48 free at its right. The words go on until the end of the lines that
        // divide the page, which is 16 from the edge.
        let words = div().mr(t::PAGE_PAD - px(48.)).child(words);
        let row = if n == 0 {
            kit::message("meeting-speech", "Meeting audio").picture(kit::avatar("Meeting audio", 40.).icon(icons::AUDIO)).body(words).into_any_element()
        } else {
            kit::message_more(("meeting-speech", n), None).child(words).into_any_element()
        };
        div().flex_none().relative().w_full().pb(px(4.)).child(row).child(measure.absolute().top_0().left_0().size_full())
    }
}

#[cfg(test)]
mod tests {
    use super::{STEP, Said};
    use core::prelude::v1::test;

    #[test]
    fn only_what_is_seen_and_a_few_guesses_are_drawn() {
        let text = vec!["One sentence that is not long."; 100].join("\n\n");
        let said = Said::new(&text);
        assert_eq!(said.pieces.borrow().len(), 100);
        let drawn = |top, bottom, width| said.chosen(top, bottom, width).into_iter().enumerate().filter(|(_, drawn)| *drawn).map(|(n, _)| n).collect::<Vec<_>>();
        // Each is 30 high by guess: the first ten are seen, the next ones are measured.
        assert_eq!(drawn(0., 299., 900.), (0..10 + STEP).collect::<Vec<_>>());
        said.pieces.borrow_mut().iter_mut().for_each(|piece| piece.width = 900.);
        assert_eq!(drawn(0., 299., 900.), (0..10).collect::<Vec<_>>());
        assert_eq!(drawn(1501., 1559., 900.), [50, 51]);
        // Another width: all are measured again, the seen ones first in any case.
        assert_eq!(drawn(1501., 1559., 700.), (0..STEP).chain([50, 51]).collect::<Vec<_>>());
    }
}
