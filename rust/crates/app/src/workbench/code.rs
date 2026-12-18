//! Code sessions: the worktrees of a ticket and the terminals in them (`docs/CODE_PANEL.md`).
use std::sync::Arc;

use copilot_core::workbench::sessions::CodeSession;
use super::*;

#[derive(Clone, Debug)]
pub enum CodeAction {
    /// Opens the Code page with this ticket. Nothing is made.
    Choose(String),
}

/// What the Code page shows. Live terminals are not in here: the state is cloned.
#[derive(Clone, Debug, Default)]
pub struct CodeState {
    /// Every session on disk, of every workspace, closed ones too. Oldest first.
    pub sessions: Arc<Vec<CodeSession>>,
    /// The ticket the page is about.
    pub ticket: Option<String>,
}

impl Store {
    pub(super) fn code_action(&mut self, action: CodeAction, cx: &mut Context<Self>) {
        match action {
            CodeAction::Choose(ticket) => {
                self.state.workbench.code.ticket = Some(ticket);
                self.state.page = Page::Code;
                cx.emit(StoreEvent::WorkbenchChanged);
                cx.notify();
            }
        }
    }
}
