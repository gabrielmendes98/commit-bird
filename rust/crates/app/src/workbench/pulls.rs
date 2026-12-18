//! Pull requests and their reviews (`docs/PULL_REQUESTS.md`).
use std::sync::Arc;

use copilot_core::workbench::reviews::Review;
use super::*;

#[derive(Clone, Debug)]
pub enum PullAction {
    /// Opens the dialog that creates the pull requests of this ticket. Nothing is sent.
    OpenCreate(String),
}

/// What the Pull requests page shows.
#[derive(Clone, Debug, Default)]
pub struct PullsState {
    /// Every review on this PC, newest first.
    pub reviews: Arc<Vec<Review>>,
    /// The ticket whose pull requests are being created.
    pub create: Option<String>,
}

impl Store {
    pub(super) fn pull_action(&mut self, action: PullAction, cx: &mut Context<Self>) {
        match action {
            PullAction::OpenCreate(ticket) => {
                self.state.workbench.pulls.create = Some(ticket);
                cx.emit(StoreEvent::WorkbenchChanged);
                cx.notify();
            }
        }
    }
}
