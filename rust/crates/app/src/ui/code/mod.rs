//! The Code page.
use crate::ui::kit::icons;
use crate::workbench::code::CliKind;

impl From<CliKind> for icons::Mark {
    fn from(kind: CliKind) -> Self {
        match kind {
            CliKind::Codex => Self::Codex,
            CliKind::Claude => icons::AGENT.into(),
        }
    }
}

pub(super) fn tool_mark(id: Option<&str>) -> icons::Mark {
    id.and_then(CliKind::named).map_or_else(|| icons::AGENT.into(), Into::into)
}

#[test]
fn codex_uses_its_own_mark() {
    assert_eq!(tool_mark(Some("codex")), icons::Mark::Codex);
    assert_eq!(tool_mark(Some("Codex CLI")), icons::Mark::Codex);
    assert_ne!(tool_mark(Some("claude")), icons::Mark::Codex);
    assert_ne!(tool_mark(None), icons::Mark::Codex);
    assert_ne!(icons::Mark::from(icons::CODE), icons::Mark::Codex);
}

pub mod bench;
mod boxes;
mod changes;
mod local;
mod grid;
mod keys;
mod prompt;
mod page;
pub(crate) mod pair;
mod questions;
pub(crate) mod sessions;
mod setup;
mod stage;
mod tabs;
mod terminal;
pub mod trial;

pub use page::{CodeView, page};
pub use questions::questions;
pub(crate) use questions::quit_question;
pub use stage::*;
pub(crate) use tabs::tab_label;
// What the page takes to show a terminal.
#[allow(unused_imports)]
pub use {
    keys::TabKey,
    terminal::{TerminalEvent, TerminalView, answer_paste, ask_paste},
};
