//! The Code page: a ticket before its work starts ([`super::setup`]), or the session of one.
use gpui_kit::*;

use super::setup;
use crate::controller::Action;
use crate::model::{AppState, Page};
use crate::ui::kit::{self, icons};
use crate::ui::shell::{Frame, page_header};
use crate::ui::workspace::WorkspaceView;
use crate::workbench::WorkbenchAction;
use crate::workbench::code::{CodeAction, Phase};

pub(super) fn code(action: CodeAction) -> Action {
    Action::Workbench(WorkbenchAction::Code(action))
}

pub fn page(view: &WorkspaceView, state: &AppState, window: &mut Window, cx: &mut Context<WorkspaceView>) -> Frame {
    let header = page_header(Page::Code);
    // Terminals of an automated run or a still.
    if let Some(trial) = super::trial::body(window, cx) {
        return Frame::new(header, trial);
    }
    let c = &state.workbench.code;
    let ticket = c.ticket.as_ref().and_then(|id| state.workbench.all_tickets.iter().find(|t| t.id == *id));
    match (ticket, &c.setup) {
        (Some(ticket), Some(plan)) if c.current().is_none() => {
            let busy = matches!(plan.phase, Phase::Checking | Phase::Creating);
            let check = kit::icon_button("code-recheck", icons::REFRESH, "Check again").disabled(busy).probe("codeRecheck").on_click(view.act(code(CodeAction::Recheck)));
            Frame::new(header.tool(check), setup::setup(view, state, ticket, plan, cx))
        }
        // The terminals, the right column, closing and quitting are still to come.
        (Some(ticket), _) if c.current().is_some() => Frame::new(header, kit::title(format!("#{} {}", ticket.number, ticket.title))),
        _ => {
            let board = kit::button("code-board", "Open Board").primary().probe("codeOpenBoard").on_click(view.act(Action::OpenPage(Page::Board)));
            Frame::new(header, kit::empty_state(icons::CODE, "No ticket is open here", "Approve a ticket on the Board, then start its work. Each ticket gets its own folders.").child(board))
        }
    }
}
