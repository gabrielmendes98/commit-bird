//! Only the cards in the visible part of a column and a little around it are built. All others are
//! empty room of the same height: two hundred whole cards took 50 ms for every frame.
use std::collections::HashMap;
use std::ops::Range;

use gpui_kit::*;

/// Built above and below the visible part.
const AROUND: Pixels = px(160.);
/// A card that was not measured yet, only to find out which ones are near.
const GUESS: Pixels = px(150.);

/// What the height of a card follows from, beside the width of its column.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct Shape {
    pub title: String,
    pub tags: bool,
    pub from: bool,
    pub waits: bool,
}

/// How high the cards are, read from the frames that drew them.
#[derive(Default)]
pub(super) struct Heights {
    /// The width of a column and the scale of the screen they belong to.
    of: (Pixels, f32),
    known: HashMap<Shape, Pixels>,
    /// What the last frame built in each column, in order; `None` where it left only the room.
    built: [Vec<Option<Shape>>; 4],
}

impl Heights {
    /// Takes over what the last frame measured. Another width starts again.
    pub fn read(&mut self, of: (Pixels, f32), columns: &[ScrollHandle; 4]) {
        for (built, column) in self.built.iter_mut().zip(columns) {
            for (n, shape) in built.drain(..).enumerate() {
                if let Some((shape, bounds)) = shape.zip(column.bounds_for_item(n)) {
                    self.known.insert(shape, bounds.size.height);
                }
            }
        }
        if self.of != of {
            self.known.clear();
            self.of = of;
        }
    }

    /// The room each card of a column takes; `None` for one that has to be built to know it. With
    /// `in_use` a card is built wherever it is: the keyboard or a menu is on it.
    pub fn rooms(&mut self, column: usize, shapes: Vec<Shape>, in_use: &[bool], scrolled: Pixels, view: Pixels, spacing: (Pixels, Pixels)) -> Vec<Option<Pixels>> {
        let heights: Vec<Option<Pixels>> = shapes.iter().map(|shape| self.known.get(shape).copied()).collect();
        let near = near(&heights, scrolled, view, spacing);
        let last = heights.len().saturating_sub(1);
        // Tab goes from the last card of a column to the first one of the next.
        let rooms: Vec<Option<Pixels>> = heights.into_iter().enumerate().map(|(n, height)| height.filter(|_| !near.contains(&n) && n != 0 && n != last && !in_use[n])).collect();
        self.built[column] = shapes.into_iter().zip(&rooms).map(|(shape, room)| room.is_none().then_some(shape)).collect();
        rooms
    }
}

/// The cards in the visible part and around it. `spacing` is the room above the first card and the
/// one between two. A column that got shorter may still say that it is scrolled further than it can.
fn near(heights: &[Option<Pixels>], scrolled: Pixels, view: Pixels, (above, gap): (Pixels, Pixels)) -> Range<usize> {
    let mut ends = Vec::with_capacity(heights.len());
    let mut end = above;
    for height in heights {
        end += height.unwrap_or(GUESS);
        ends.push(end);
        end += gap;
    }
    let top = scrolled.min(end - view).max(px(0.)) - AROUND;
    let bottom = scrolled + view + AROUND;
    let first = ends.partition_point(|end| *end < top);
    let until = ends.iter().zip(heights).take_while(|(end, height)| **end - height.unwrap_or(GUESS) <= bottom).count();
    first..until.max(first)
}

#[cfg(test)]
mod tests {
    // GPUI has a `test` attribute of its own.
    use super::*;
    use core::prelude::v1::test;

    const SPACING: (Pixels, Pixels) = (px(16.), px(8.));

    fn shape(n: usize) -> Shape {
        Shape { title: n.to_string(), tags: true, from: true, waits: false }
    }

    #[test]
    fn only_the_cards_around_the_visible_part_are_near() {
        // One card every 100 px, the first at 16.
        let heights = vec![Some(px(92.)); 50];
        let near = |scrolled: f32| near(&heights, px(scrolled), px(700.), SPACING);
        assert_eq!(near(0.), 0..9);
        assert_eq!(near(2000.), 18..29);
        // At the end, and scrolled further than the column is long now: the same last cards.
        assert_eq!(near(4316.).end, 50);
        assert!(near(90_000.).contains(&43) && near(90_000.).end == 50);
        assert_eq!(super::near(&[], px(0.), px(700.), SPACING), 0..0);
    }

    #[test]
    fn a_card_is_built_to_be_measured_when_it_is_used_and_at_both_ends() {
        let mut heights = Heights::default();
        let shapes = || (0..50).map(shape).collect::<Vec<_>>();
        let rooms = |heights: &mut Heights, in_use: &[bool]| heights.rooms(0, shapes(), in_use, px(2000.), px(700.), SPACING);
        assert!(rooms(&mut heights, &[false; 50]).iter().all(Option::is_none));
        heights.known = (0..50).map(|n| (shape(n), px(92.))).collect();
        let mut in_use = [false; 50];
        in_use[40] = true;
        let built: Vec<usize> = rooms(&mut heights, &in_use).iter().enumerate().filter(|(_, room)| room.is_none()).map(|(n, _)| n).collect();
        assert_eq!(built, [0].into_iter().chain(18..29).chain([40, 49]).collect::<Vec<_>>());
    }
}
