//! How a shared ticket (a GitHub issue) is put into words: where it lives, what is wrong with it,
//! and how long ago something was. The Board, the people of a workspace and the automation use
//! the same words.
use commit_bird_core::workbench::Ticket;

use crate::workbench::one_line;

/// "just now", "5 min ago", "3 days ago".
pub fn ago(now: u64, then: u64) -> String {
    let seconds = now.saturating_sub(then) / 1000;
    match seconds {
        0..=9 => "just now".into(),
        10..=59 => format!("{seconds} s ago"),
        60..=3599 => format!("{} min ago", seconds / 60),
        3600..=86_399 => format!("{} h ago", seconds / 3600),
        86_400..=172_799 => "1 day ago".into(),
        _ => format!("{} days ago", seconds / 86_400),
    }
}

/// The line on a card or in a ticket: where the ticket lives.
pub fn where_text(ticket: &Ticket) -> String {
    match ticket.remote.as_ref() {
        None => "Only on this PC".into(),
        Some(r) => match r.owner.as_deref() {
            Some(owner) => format!("Shared #{} · owner {}", r.number, one_line(owner)),
            None => format!("Shared #{} · no owner yet", r.number),
        },
    }
}

/// The small marks that follow the line: a conflict, a change to save, an issue that is gone.
pub fn state_marks(ticket: &Ticket) -> Vec<&'static str> {
    let mut marks = Vec::new();
    if let Some(r) = ticket.remote.as_ref() {
        if r.theirs.is_some() {
            marks.push("Conflict");
        } else if ticket.changed_here() {
            marks.push("Not saved to GitHub");
        }
        if r.gone {
            marks.push("Not visible on GitHub");
        }
    }
    marks
}
