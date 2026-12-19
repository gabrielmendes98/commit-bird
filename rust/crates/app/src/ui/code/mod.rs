//! The Code page.
pub mod bench;
mod boxes;
mod grid;
mod keys;
mod page;
mod setup;
mod stage;
mod terminal;
pub mod trial;

pub use page::page;
pub use stage::*;
// What the page takes to show a terminal.
#[allow(unused_imports)]
pub use {
    keys::TabKey,
    terminal::{TerminalEvent, TerminalView, answer_paste, ask_paste},
};
