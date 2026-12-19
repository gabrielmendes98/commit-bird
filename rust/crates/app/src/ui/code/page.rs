//! The Code page: a ticket before its work starts ([`super::setup`]), or the session of one with
//! its terminals ([`super::tabs`]) and what the work changed ([`super::changes`]).
use gpui_kit::*;

use super::changes::{self, Changes};
use super::setup;
use super::tabs::{self, Views};
use crate::controller::Action;
use crate::model::{AppState, Page};
use crate::theme as t;
use crate::ui::kit::{self, icons};
use crate::ui::shell::{Frame, Header, page_header};
use crate::ui::workspace::WorkspaceView;
use crate::workbench::WorkbenchAction;
use crate::workbench::code::{CodeAction, Phase};

/// What the page remembers between two frames.
#[derive(Default)]
pub struct CodeView {
    pub(super) views: Views,
    pub changes: Changes,
}

pub(super) fn code(action: CodeAction) -> Action {
    Action::Workbench(WorkbenchAction::Code(action))
}

pub fn page(view: &mut WorkspaceView, state: &AppState, window: &mut Window, cx: &mut Context<WorkspaceView>) -> Frame {
    let header = page_header(Page::Code);
    // Terminals of an automated run or a still.
    if let Some(trial) = super::trial::body(window, cx) {
        return Frame::new(header, trial);
    }
    let c = &state.workbench.code;
    let ticket = c.ticket.as_ref().and_then(|id| state.workbench.all_tickets.iter().find(|t| t.id == *id));
    if let (Some(ticket), Some(session)) = (ticket, c.current().filter(|_| !state.focus_active())) {
        let wide = window.viewport_size().width >= t::PEOPLE_FROM;
        let instead = view.code.changes.instead && !wide;
        let menu = kit::icon_button("code-session", icons::MORE, "Session").probe("codeSessionMenu").menu(tabs::session_menu(view, session));
        // In a narrow window the title takes the room. The repositories are in the column.
        let line = session.worktrees.iter().filter(|_| wide).map(|tree| tree.name.as_str()).collect::<Vec<_>>().join(", ");
        let mut header = Header::new(icons::CODE, format!("#{} {}", ticket.number, ticket.title), line);
        if !wide {
            // There is no room for the column, so it takes turns with the terminal.
            let entity = cx.entity();
            let swap = kit::icon_button("code-changes", icons::FILE, if instead { "Show terminals" } else { "Show changes" }).on(instead).probe("codeShowChanges");
            header = header.tool(swap.on_click(move |_, _, cx| {
                entity.update(cx, |v, cx| {
                    v.code.changes.instead = !v.code.changes.instead;
                    cx.notify();
                })
            }));
        }
        let header = header.tool(menu);
        // The page is exactly as high as the room, less its padding and the line above it.
        let body = div().h(window.viewport_size().height - t::TITLE_BAR - t::HEADER - px(17.) - t::FLOAT);
        if instead {
            view.code.views.leave();
            return Frame::new(header, body.child(div().h_full().mx(-t::PAGE_PAD).child(changes::column(view, state, session, false, cx)))).full_width();
        }
        let people = wide.then(|| changes::column(view, state, session, true, cx));
        return Frame::new(header, body.child(tabs::session(view, state, session, window, cx))).people(people).full_width();
    }
    view.code.views.leave();
    match (ticket, &c.setup) {
        (Some(ticket), Some(plan)) => {
            let busy = matches!(plan.phase, Phase::Checking | Phase::Creating);
            let check = kit::icon_button("code-recheck", icons::REFRESH, "Check again").disabled(busy).probe("codeRecheck").on_click(view.act(code(CodeAction::Recheck)));
            Frame::new(header.tool(check), setup::setup(view, state, ticket, plan, cx)).foot(Some(setup::foot(view, c, plan))).full_width()
        }
        _ => {
            let board = kit::button("code-board", "Open Board").icon(icons::BOARD).primary().probe("codeOpenBoard").on_click(view.act(Action::OpenPage(Page::Board)));
            let text = "Choose an approved ticket on the Board to set up its repositories, AI tool and terminal.";
            let height = crate::ui::shell::body_height(window, state);
            Frame::new(header, kit::empty_page(icons::CODE, "Start from a ticket", text, vec![board]).min_h(height))
        }
    }
}
