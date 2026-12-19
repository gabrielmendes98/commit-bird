//! "Create tickets" on a saved meeting: the row with its project, and what became of it.
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{NO_PROJECT, act, send};
use crate::controller::{Action, Store};
use crate::model::{AppState, Page};
use crate::theme as t;
use crate::ui::fields;
use crate::ui::kit::{self, Tone, icons};
use crate::ui::probe::probe;
use crate::ui::workspace::WorkspaceView;
use crate::workbench::{WorkbenchAction, one_line};


/// "Create tickets" and the project they go to, in a row of their own below the buttons of
/// the meeting.
pub fn create_tickets_row(view: &WorkspaceView, state: &AppState, meeting: &str) -> Div {
    let w = &state.workbench;
    let store = view.store.clone();
    let working_here = w.working.as_ref().is_some_and(|working| working.meeting_id == meeting);
    let blocked = state.focus_active() || w.working.is_some();
    let existing = w.meeting_count(meeting);
    let select = view.board.meeting_project.clone();
    let meeting_id = meeting.to_string();
    let meeting = meeting.to_string();
    let create = move |again: bool, cx: &mut App| {
        let project = Some(fields::select_value(&select, cx)).filter(|id| id != NO_PROJECT);
        send(&store, WorkbenchAction::CreateTickets { meeting: meeting.clone(), project, again }, cx);
    };
    let click: kit::Click = if existing > 0 {
        let count = if existing == 1 { "1 ticket".to_string() } else { format!("{existing} tickets") };
        kit::confirm(format!("Create more tickets from this meeting? It already has {count} on the board."), move |cx| create(true, cx))
    } else {
        Box::new(move |_, _, cx| create(false, cx))
    };
    let label = if working_here {
        "Creating tickets"
    } else if existing > 0 {
        "Create more tickets"
    } else {
        "Create tickets"
    };
    // The meeting's own workspace decides which projects it can use.
    let many = w.workspaces.len() > 1;
    let has_projects = !w.projects_in(&w.meeting_workspace(&meeting_id)).is_empty();
    div()
        .mt(px(20.))
        .pt(px(16.))
        .border_t_1()
        .border_color(t::divider())
        .child(
            div()
                .flex()
                .items_end()
                .gap(px(12.))
                .when(many && !working_here, |d| d.child(div().w(px(220.)).flex_none().relative().child(kit::select(&view.github.meeting_workspace).label("Workspace")).child(probe("meetingWorkspace"))))
                .when(!working_here && has_projects, |d| {
                    d.child(div().w(px(220.)).flex_none().relative().child(kit::select(&view.board.meeting_project).label("Project for tickets")).child(probe("ticketsProject")))
                })
                .child(kit::button("create-tickets", label).raised().large().icon(icons::BOARD).working(working_here).disabled(blocked).probe("createTickets").on_click(click))
                .when(working_here, |d| d.child(kit::button("stop-tickets", "Stop").link().large().on_click(act(&view.store, WorkbenchAction::CancelTickets)))),
        )
        .when(many, |d| d.child(kit::help("The workspace says where the tickets of this meeting go. The meeting itself stays on this PC.").mt(px(8.))))
}

/// What happened to the meeting's tickets, below the row.
pub fn tickets_line(view: &WorkspaceView, state: &AppState, meeting: &str) -> Option<Div> {
    let w = &state.workbench;
    let existing = w.meeting_count(meeting);
    let focus = state.focus_active();
    let text = match &w.working {
        Some(working) if working.meeting_id != meeting => format!("Creating tickets from {}. One meeting at a time.", one_line(&working.meeting_title)),
        Some(_) => "Reading the transcript and notes. You can keep using the app.".into(),
        None if focus => "Meeting focus is on. Create tickets after it ends.".into(),
        None if existing == 1 => "1 ticket from this meeting is on the board.".into(),
        None if existing > 1 => format!("{existing} tickets from this meeting are on the board."),
        None => return None,
    };
    let store = view.store.clone();
    let open = (existing > 0 && !focus).then(|| kit::button("open-board", "View on Board").raised().on_click(move |_, _, cx| Store::dispatch(&store, Action::OpenPage(Page::Board), cx)));
    let line = kit::banner(Tone::Plain, text);
    Some(div().mt(px(12.)).child(match open {
        Some(open) => line.action(open),
        None => line,
    }))
}

