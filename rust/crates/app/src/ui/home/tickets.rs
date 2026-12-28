//! The tickets of a saved meeting: one line with what there is, and a dialog that asks where new
//! ones go.
use commit_bird_core::workbench::DraftTicket;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::act;
use crate::controller::{Action, Store};
use crate::model::{AppState, Page};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::fields::{self, Opt};
use crate::ui::kit::{self, icons};
use crate::ui::probe::probe;
use crate::ui::workspace::WorkspaceView;
use crate::workbench::{WorkbenchAction, WorkbenchState, one_line};

const NO_PROJECT: &str = "";
const DIALOG: &str = "create-tickets";

/// Keep the original destination as the default, and identify other owners explicitly.
fn projects(w: &WorkbenchState, meeting: &str) -> (Vec<Opt>, String) {
    let workspace = w.meeting_workspace(meeting);
    let mut options = vec![Opt::new(NO_PROJECT, "No project")];
    options.extend(w.all_projects.iter().map(|p| {
        let name = if w.workspaces.len() > 1 {
            format!("{} / {}", one_line(&w.workspace(&p.workspace).name), one_line(&p.name))
        } else { one_line(&p.name) };
        Opt::new(p.id.clone(), name)
    }));
    (options, w.default_project_in(&workspace).unwrap_or_default())
}

/// Another meeting is open, or the projects changed. What was chosen stays while it can.
pub fn follow_projects(v: &mut WorkspaceView, opened: bool, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let Some(meeting) = v.page_state.selected_meeting.clone() else { return };
    let (options, default) = projects(&v.store.read(cx).state.workbench, &meeting);
    let select = v.page_state.tickets_project.clone();
    let chosen = Some(fields::select_value(&select, cx)).filter(|id| !opened && options.iter().any(|o| o.value.as_ref() == id.as_str())).unwrap_or(default);
    fields::set_select(&select, Some(options), &chosen, window, cx);
}

fn count(tickets: usize) -> String {
    if tickets == 1 { "1 ticket".into() } else { format!("{tickets} tickets") }
}

pub fn row(view: &WorkspaceView, state: &AppState, meeting: &str, cx: &mut Context<WorkspaceView>) -> Div {
    let w = &state.workbench;
    let (existing, focus) = (w.meeting_count(meeting), state.focus_active());
    let here = w.working.as_ref().is_some_and(|working| working.meeting_id == meeting);
    let text = match &w.working {
        Some(_) if here => "Reading the transcript and notes. You can keep using the app.".into(),
        Some(working) => format!("Creating tickets from {}. One meeting at a time.", one_line(&working.meeting_title)),
        None if focus => "Meeting focus is on. Create tickets after it ends.".into(),
        None if existing > 0 => format!("{} on the Board", count(existing)),
        None => "No tickets from this meeting yet".into(),
    };
    let create = kit::button("create-tickets", if existing > 0 { "Create more tickets" } else { "Create tickets" }).raised().disabled(focus || w.working.is_some()).probe("createTickets").on_click(ask(view, w, meeting, None, cx));
    kit::card()
        .mt(px(20.))
        .px(px(12.))
        .py(px(7.))
        .flex()
        .items_center()
        .gap(px(8.))
        .child(div().flex_none().w(px(24.)).flex().justify_center().child(if here { kit::spinner(20.).into_any_element() } else { kit::icon(icons::BOARD, 20.).text_color(t::help()).into_any_element() }))
        .child(div().flex_1().min_w_0().cut().type_label().text_color(t::text()).child(text))
        .when(existing > 0 && !focus, |d| d.child(kit::button("open-board", "View on Board").link().probe("viewOnBoard").on_click(act(&view.store, Action::OpenPage(Page::Board)))))
        .map(|d| if here { d.child(kit::button("stop-tickets", "Stop").raised().probe("stopTickets").on_click(act(&view.store, Action::Workbench(WorkbenchAction::CancelTickets)))) } else { d.child(create) })
}

/// Creates them, after asking for what is not clear: a project, a workspace, or if a meeting that
/// has tickets gets more.
pub(super) fn ask(view: &WorkspaceView, w: &WorkbenchState, meeting: &str, drafts: Option<Vec<DraftTicket>>, cx: &Context<WorkspaceView>) -> kit::Click {
    let original=w.meeting_workspace(meeting);
    let opened=meeting.to_owned();
    let account=w.project_owner(&original);
    let projects=w.all_projects.clone();
    let review = drafts.as_ref().map(|items| items.iter().map(|d| d.description.clone()).collect::<Vec<_>>());
    let clear = w.workspaces.len() <= 1 && w.projects_in(&w.meeting_workspace(meeting)).is_empty() && w.meeting_count(meeting) == 0;
    let (store, select, entity, meeting) = (view.store.clone(), view.page_state.tickets_project.clone(), cx.entity(), meeting.to_string());
    let create = move |again: bool, cx: &mut App| {
        let project = Some(fields::select_value(&select, cx)).filter(|id| id != NO_PROJECT);
        if let Some(id) = &project {
            let w = &store.read(cx).state.workbench;
            let Some(owner) = w.all_projects.iter().find(|p| p.id == *id).map(|p| p.workspace.clone()) else { return };
            if w.meeting_workspace(&meeting) != owner {
                Store::dispatch(&store, Action::Workbench(WorkbenchAction::SetMeetingWorkspace {
                    meeting: meeting.clone(), workspace: owner.clone(), confirmed: again,
                }), cx);
                if store.read(cx).state.workbench.meeting_workspace(&meeting) != owner { return; }
            }
        }
        let action = match &drafts {
            Some(items) => WorkbenchAction::DraftActions { meeting: meeting.clone(), project, again, drafts: items.clone() },
            None => WorkbenchAction::CreateTickets { meeting: meeting.clone(), project, again },
        };
        Store::dispatch(&store, Action::Workbench(action), cx);
    };
    if clear && review.is_none() {
        return Box::new(move |_, _, cx| create(false, cx));
    }
    let create = std::rc::Rc::new(create);
    Box::new(move |_, window, cx| {
        let (entity, create) = (entity.clone(), create.clone());
        let review = review.clone();
        let original=original.clone();
        let account=account.clone();
        let opened=opened.clone();
        let projects=projects.clone();
        kit::open_dialog(DIALOG, window, cx, move |_, cx| {
            let view=entity.read(cx);
            let store=view.store.read(cx);
            let w=&store.state.workbench;
            if store.state.access.locked()||view.page_state.selected_meeting.as_ref()!=Some(&opened)
                ||w.meeting_workspace(&opened)!=original || w.project_owner(&original)!=account || w.all_projects!=projects{
                return kit::dialog("Review destination again").sentence("The meeting, account or available projects changed. Reopen this review.").done("Close")
            }
            dialog(&entity, review.as_deref(), create.clone(), cx)
        });
    })
}

/// Reads what there is in every frame: the workspace can be changed in it.
fn dialog(entity: &Entity<WorkspaceView>, review: Option<&[String]>, create: std::rc::Rc<impl Fn(bool, &mut App) + 'static>, cx: &mut App) -> kit::Dialog {
    let view = entity.read(cx);
    let w = &view.store.read(cx).state.workbench;
    let meeting = view.page_state.selected_meeting.clone().unwrap_or_default();
    let (existing, many) = (w.meeting_count(&meeting), w.workspaces.len() > 1);
    let has_projects = !w.all_projects.is_empty();
    let selected=fields::select_value(&view.page_state.tickets_project,cx);
    let project=w.all_projects.iter().find(|p|p.id==selected);
    let owner=project.map(|p|p.workspace.clone()).unwrap_or_else(||w.meeting_workspace(&meeting));
    let unavailable=w.project_owner(&owner).is_none()||(!selected.is_empty()&&project.is_none());
    let repos=project.into_iter().flat_map(|p|p.repositories.iter().map(|r|r.github.as_deref().unwrap_or(&r.name))).collect::<Vec<_>>();
    let destination=format!("{} · {} · Board {} · Repositories {}",
        w.project_owner_label(&owner),project.map_or("No project",|p|p.name.as_str()),
        project.and_then(|p|p.board_repository.as_deref()).unwrap_or("Local"),
        if repos.is_empty(){"None".to_string()}else{repos.join(", ")});
    let summary=&view.page_state.source_state;
    let stale=review.is_some_and(|items|items.iter().any(|text|summary.action(text)==Some(false)));
    let body = div()
        .flex()
        .flex_col()
        .gap(px(16.))
        .when_some(review, |d, items| {
            d.child(kit::help("These drafts stay on the local Board until you publish them."))
                .children(items.iter().map(|text|{
                    let source=match summary.action(text){Some(true)=>"Linked",Some(false)=>"Source changed · Review first",None=>"Unverified"};
                    div().type_label().text_color(t::text()).child(format!("• {text}  ·  {source}"))
                }))
        })
        .child(kit::help(destination))
        .when(many && has_projects, |d| d.child(kit::help(
            "Choosing a different owner changes which group can include this meeting in Ask AI. Existing tickets stay on their original board."
        )))
        .when(has_projects, |d| d.child(div().relative().child(kit::select(&view.page_state.tickets_project).label("Project")).child(probe("ticketsProject"))));
    let action = kit::button("confirm-tickets", if review.is_some() { "Add to Board" } else { "Create tickets" }).primary().disabled(stale||unavailable).probe("confirmTickets").on_click(move |_, window, cx| {
        kit::close_dialog(DIALOG, window, cx);
        create(existing > 0, cx);
    });
    let dialog = kit::dialog(if review.is_some() { "Review ticket drafts" } else if existing > 0 { "Create more tickets" } else { "Create tickets" }).action(action);
    let dialog = if existing > 0 { dialog.sentence(format!("This meeting already has {} on the Board.", count(existing))) } else { dialog };
    if review.is_some() || many || has_projects { dialog.body(body) } else { dialog }
}
