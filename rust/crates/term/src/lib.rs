//! Terminals without a UI, and the runner of one CLI review.
//!
//! A [`Session`] is a shell in a pseudo console. It owns its threads, so every call returns
//! at once. The UI does three things: it starts a session with a callback for [`Event`]s, it
//! draws the [`Snapshot`], and it sends keys.
//!
//! ```no_run
//! use std::sync::mpsc;
//! use commit_bird_term::{Event, Key, Modifiers, Session, Start};
//!
//! // 1. Start, from a worker thread: it takes some tens of milliseconds.
//! let shell = commit_bird_term::shells().into_iter().next().expect("a shell");
//! let (sender, events) = mpsc::channel();
//! let session = Session::start(Start::new(shell, "C:\\work"), move |event| {
//!     // On a thread of the session: only pass it on (with GPUI, into a channel that a
//!     // foreground task reads and answers with `cx.notify()`).
//!     let _ = sender.send(event);
//! })?;
//!
//! // 2. Input. Everything that is not a key of the terminal is typed text.
//! if !session.key(Key::Char('c'), Modifiers::CTRL) {
//!     session.write("typed text, also é and 日本".as_bytes());
//! }
//! session.key(Key::Enter, Modifiers::NONE);
//! session.paste("from the clipboard");
//! session.resize(120, 40);
//!
//! // 3. Events, at most 60 a second, and what to draw.
//! let mut drawn = 0;
//! for event in events {
//!     match event {
//!         Event::Changed if session.generation() != drawn => {
//!             let snapshot = session.snapshot();
//!             drawn = snapshot.generation;
//!             for (y, row) in snapshot.rows.iter().enumerate() {
//!                 if let Some(columns) = &row.selected {
//!                     println!("selection in row {y}: columns {columns:?}");
//!                 }
//!                 for run in &row.runs {
//!                     // Place every run at its own column. A wide character is a run alone.
//!                     println!("{y}:{} {:?} {:?}", run.column, run.text, run.style.foreground);
//!                 }
//!             }
//!             if snapshot.cursor.visible {
//!                 println!("cursor at {}:{}", snapshot.cursor.row, snapshot.cursor.column);
//!             }
//!         }
//!         Event::Changed => {}
//!         Event::Title(title) => println!("title {title}"),
//!         Event::Bell => {}
//!         Event::Exited { code, .. } => {
//!             println!("ended with {code}");
//!             break;
//!         }
//!     }
//! }
//! // Dropping the session ends the shell and everything started in it.
//! # Ok::<(), commit_bird_term::StartError>(())
//! ```
//!
//! To start Claude Code or Codex on the ticket of a folder, add a [`Run`]:
//!
//! ```no_run
//! use commit_bird_term::{Cli, Run, Start, Task, find_cli, shells};
//!
//! let mut start = Start::new(shells().remove(0), "C:\\sessions\\ticket-12");
//! // `None`: not installed. Say so, and offer the shell alone.
//! if let Some(cli) = find_cli(Cli::ClaudeCode) {
//!     start.run = Some(Run { cli, kind: Cli::ClaudeCode, task: Task::Plan });
//! }
//! ```
//!
//! [`HeadlessRun`] runs one CLI without a terminal, for a review, and returns its answer.
//! [`MeetingRun`] asks Codex or Claude Code for one answer in a meeting, with no tool at all.
//!
//! # What to know when drawing
//!
//! - Colours are named, not mixed: [`Colour::Default`] and [`Colour::Indexed`] 0 to 15 are the
//!   theme of the UI, [`indexed_rgb`] gives the rest. [`Style::inverse`] swaps them.
//! - Mouse: turn a position into a [`CellPoint`] of the visible grid. Down is
//!   [`Session::select_start`], a double click [`Session::select_word`], a triple click
//!   [`Session::select_line`], a move [`Session::select_extend`]; copy
//!   [`Session::selected_text`]. The wheel goes to [`Session::wheel`].
//! - Titles, links and all text come from programs: plain and bounded, and never to be
//!   opened or run by the app itself.

mod cli;
mod console;
mod environment;
mod headless;
mod keys;
mod launch;
mod meeting;
mod notify;
mod screen;
mod session;
pub mod service;
mod shells;
mod snapshot;
mod tree;

pub use cli::{Cli, FIX, Run, Task, find_cli};
pub use headless::{verify_subscription, Cancel, HeadlessRun, RunError};
pub use keys::{Key, Modifiers};
pub use meeting::{MeetingError, MeetingRun, is_model_id};
pub use screen::CellPoint;
pub use session::{Event, Exit, Session, Size, Start, StartError};
pub use shells::{Shell, shells};
pub use snapshot::{
    Colour, Cursor, CursorShape, Modes, Palette, Rgb, Row, Run as TextRun, ScrollState, Snapshot, Style, indexed_rgb,
};

/// Lines a terminal keeps above the visible ones. A line costs 24 bytes per column.
pub const SCROLLBACK: usize = 10_000;
