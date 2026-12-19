//! The Code page.
pub mod bench;
mod boxes;
mod changes;
mod grid;
mod keys;
mod page;
pub(crate) mod pair;
mod questions;
mod setup;
mod stage;
mod tabs;
mod terminal;
pub mod trial;

pub use page::{CodeView, page};
pub use questions::questions;
pub use stage::*;
// What the page takes to show a terminal.
#[allow(unused_imports)]
pub use {
    keys::TabKey,
    terminal::{TerminalEvent, TerminalView, answer_paste, ask_paste},
};
