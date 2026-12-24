//! A shared ticket that was changed here and on GitHub: both versions next to each other with
//! the words that differ marked, and a button under each that keeps it.
use std::ops::Range;

use commit_bird_core::workbench::Ticket;
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::act;
use crate::controller::Store;
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::kit::{self, Tone, icons};
use crate::ui::shared::ago;
use crate::workbench::shared::conflict_diffs;
use crate::workbench::{WorkbenchAction, now_ms};

/// So many words stand before the first one that differs, and a version shows at most so many signs.
/// The whole text is on GitHub and in the ticket below.
const WORDS_BEFORE: usize = 6;
const LONGEST: usize = 240;

/// Two versions of a text word by word: where they start to differ, and which words of each are
/// not in the other.
fn differing(mine: &[&str], theirs: &[&str]) -> (usize, Vec<bool>, Vec<bool>) {
    let start = mine.iter().zip(theirs).take_while(|(a, b)| a == b).count();
    let end = mine[start..].iter().rev().zip(theirs[start..].iter().rev()).take_while(|(a, b)| a == b).count();
    let (a, b) = (&mine[start..mine.len() - end], &theirs[start..theirs.len() - end]);
    let (mut in_a, mut in_b) = (vec![true; a.len()], vec![true; b.len()]);
    // The longest row of words both have, between the same start and end. Not for whole pages.
    if a.len() * b.len() <= 40_000 {
        let mut best = vec![vec![0u32; b.len() + 1]; a.len() + 1];
        for i in (0..a.len()).rev() {
            for j in (0..b.len()).rev() {
                best[i][j] = if a[i] == b[j] { best[i + 1][j + 1] + 1 } else { best[i + 1][j].max(best[i][j + 1]) };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < a.len() && j < b.len() {
            if a[i] == b[j] {
                (in_a[i], in_b[j]) = (false, false);
                (i, j) = (i + 1, j + 1);
            } else if best[i + 1][j] >= best[i][j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
    }
    let whole = |middle: Vec<bool>| [vec![false; start], middle, vec![false; end]].concat();
    (start, whole(in_a), whole(in_b))
}

/// The part of a version that shows, with the places of the words to mark. It starts a little
/// before the first difference, so that a change at the end of a long text is in view.
fn excerpt(words: &[&str], start: usize, changed: &[bool]) -> (String, Vec<Range<usize>>) {
    let from = if start > WORDS_BEFORE * 2 { start - WORDS_BEFORE } else { 0 };
    let mut text = String::from(if from > 0 { "… " } else { "" });
    let mut marks: Vec<Range<usize>> = Vec::new();
    let mut signs = 0;
    for (n, word) in words.iter().enumerate().skip(from) {
        signs += word.chars().count() + 1;
        if signs > LONGEST && n > from {
            text.push('…');
            break;
        }
        let at = text.len();
        text.push_str(word);
        if changed[n] {
            match marks.last_mut() {
                // Neighbours share one mark.
                Some(last) if n > from && changed[n - 1] => last.end = text.len(),
                _ => marks.push(at..text.len()),
            }
        }
        text.push(' ');
    }
    (text.trim_end().to_string(), marks)
}

/// The comparison, or nothing when there is no conflict.
pub(super) fn panel(ticket: &Ticket, store: &Entity<Store>) -> Option<Div> {
    let remote = ticket.remote.as_ref().filter(|r| r.theirs.is_some())?;
    let diffs = conflict_diffs(ticket);
    let half = || div().flex_1().min_w_0().px(px(16.));
    // One row of the block, with a line between the two versions.
    let both = |mine: Div, theirs: Div| div().flex().child(mine).child(theirs.border_l_1().border_color(t::divider()));
    let when = |place: &str, at: Option<i64>| match at.filter(|at| *at > 0) {
        Some(at) => format!("Updated {place}, {}", ago(now_ms(), at as u64)),
        None => format!("Updated {place}"),
    };
    let head = |picture: IconName, name: &'static str, line: String| {
        half()
            .pt(px(16.))
            .flex()
            .items_center()
            .gap(px(12.))
            .child(kit::avatar("", 32.).icon(picture))
            .child(div().flex_1().min_w_0().child(div().cut().type_label().font_weight(t::WEIGHT_NAME).text_color(t::strong()).child(name)).child(kit::small(line).cut()))
    };
    let field = |name: &'static str, (text, marks): (String, Vec<Range<usize>>)| {
        let words = if text.is_empty() { div().text_color(t::muted()).child("Empty") } else { div().text_color(t::text()).child(kit::marked(text, marks)) };
        half().pt(px(12.)).flex().flex_col().gap(px(4.)).child(kit::small(name)).child(words.type_label())
    };
    let resolve = |take_theirs: bool| act(store, WorkbenchAction::ResolveConflict { id: ticket.id.clone(), take_theirs });
    let changed_there = chrono::DateTime::parse_from_rfc3339(&remote.updated_at).ok().map(|at| at.timestamp_millis());
    let rows = diffs.iter().map(|d| {
        let (mine, theirs): (Vec<&str>, Vec<&str>) = (d.mine.split_whitespace().collect(), d.theirs.split_whitespace().collect());
        let (start, in_mine, in_theirs) = differing(&mine, &theirs);
        both(field(d.field, excerpt(&mine, start, &in_mine)), field(d.field, excerpt(&theirs, start, &in_theirs)))
    });
    let keep = kit::button("conflict-keep", "Keep mine").raised().full().probe("conflictKeep").on_click(resolve(false));
    let take = kit::button("conflict-theirs", "Take theirs").raised().full().probe("conflictTheirs").on_click(resolve(true));
    let message = div()
        .px(px(16.))
        .py(px(12.))
        .flex()
        .items_center()
        .gap(px(12.))
        .rounded_t(t::RADIUS_8)
        .bg(t::wash(Tone::Warn.accent()))
        .child(kit::icon(icons::WARNING, 20.).flex_none().text_color(Tone::Warn.ink()))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .type_label()
                .child(div().font_weight(t::WEIGHT_NAME).text_color(t::strong()).child("This ticket was changed here and on GitHub"))
                .child(div().text_color(t::help()).child("Keep mine replaces the one on GitHub. Take theirs replaces yours on this PC.")),
        );
    Some(
        div()
            .flex()
            .flex_col()
            .rounded(t::RADIUS_8)
            .bg(t::card())
            .border_1()
            .border_color(t::border())
            .child(message)
            .child(both(head(icons::DESKTOP, "Your version", when("on this PC", Some(ticket.updated_at))), head(icons::GITHUB, "Their version", when("on GitHub", changed_there))))
            .children(rows)
            .when(diffs.is_empty(), |d| d.child(kit::help("Both versions have the same text now. Either choice settles it.").px(px(16.)).pt(px(12.))))
            .child(both(half().py(px(16.)).child(keep), half().py(px(16.)).child(take))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    /// The marked words of both versions, and what each of them shows.
    fn compare(mine: &str, theirs: &str) -> [(String, Vec<String>); 2] {
        let (a, b): (Vec<&str>, Vec<&str>) = (mine.split_whitespace().collect(), theirs.split_whitespace().collect());
        let (start, in_a, in_b) = differing(&a, &b);
        [(a, in_a), (b, in_b)].map(|(words, changed)| {
            let (text, marks) = excerpt(&words, start, &changed);
            let marked = marks.into_iter().map(|place| text[place].to_string()).collect();
            (text, marked)
        })
    }

    #[test]
    fn only_the_words_that_differ_are_marked() {
        let [mine, theirs] = compare("Add an alert for duplicate charges", "Alert on duplicate charges within 5 minutes");
        assert_eq!(mine, ("Add an alert for duplicate charges".into(), vec!["Add an alert for".to_string()]));
        assert_eq!(theirs, ("Alert on duplicate charges within 5 minutes".into(), vec!["Alert on".to_string(), "within 5 minutes".to_string()]));
        // A word that is only gone from one side, and a side without any words.
        assert_eq!(compare("Send the key", "Send key").map(|side| side.1), [vec!["the".to_string()], vec![]]);
        assert_eq!(compare("", "New").map(|side| side.1), [vec![], vec!["New".to_string()]]);
    }

    #[test]
    fn a_change_at_the_end_of_a_long_text_is_in_view() {
        let long = "één woord ".repeat(300);
        let [mine, theirs] = compare(&format!("{long}old end"), &format!("{long}new end"));
        assert_eq!((mine.1, theirs.1), (vec!["old".to_string()], vec!["new".to_string()]));
        assert!(mine.0.starts_with("… ") && mine.0.ends_with("old end"), "{}", mine.0);
        // Two long texts that share nothing still end in dots.
        let [a, _] = compare(&"left ".repeat(400), &"right ".repeat(400));
        assert!(a.0.ends_with('…') && a.0.chars().count() < LONGEST + 10);
    }
}
