//! The Board page, the open ticket, and "Create tickets" on a saved meeting. Ticket texts
//! come from an AI over speech, so they are only ever shown as plain text.
use std::collections::BTreeMap;

use copilot_core::workbench::{Project, RepoPurpose, Ticket, TicketEdit, TicketRepository, TicketStatus};
use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};
use gpui_kit::component::select::SelectEvent;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::controller::{Action, Store};
use crate::model::{AppState, Page};
use crate::theme as t;
use crate::ui::fields::{self, Opt, SelectBox};
use crate::ui::kit;
use crate::ui::probe::probe;
use crate::ui::workspace::WorkspaceView;
use crate::workbench::{Filter, WorkbenchAction, WorkbenchState, neighbours, one_line};

/// Narrower than this a column is not readable; the columns scroll sideways instead.
const COLUMN_MIN: f32 = 190.;
const FILTER_ALL: &str = "*";
const NO_PROJECT: &str = "";

/// The text fields of the open ticket.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Fields {
    title: String,
    description: String,
    acceptance: String,
    questions: String,
    project: String,
}

type Purposes = BTreeMap<String, RepoPurpose>;

/// The open ticket and what its form showed when it was filled.
struct TicketForm {
    id: String,
    revision: u64,
    loaded: Fields,
    loaded_purposes: Purposes,
    purposes: Purposes,
}

pub struct BoardView {
    filter: SelectBox,
    columns_scroll: ScrollHandle,
    form: Option<TicketForm>,
    title: Entity<InputState>,
    description: Entity<TextareaState>,
    acceptance: Entity<TextareaState>,
    questions: Entity<TextareaState>,
    project: SelectBox,
    /// History: the project of the tickets to create.
    meeting_project: SelectBox,
}

impl BoardView {
    pub fn new(state: &AppState, window: &mut Window, cx: &mut App) -> Self {
        let w = &state.workbench;
        Self {
            filter: fields::new_select(filter_options(w), &filter_value(&w.filter), window, cx),
            columns_scroll: ScrollHandle::new(),
            form: None,
            title: fields::new_input("", "", false, window, cx),
            description: fields::new_textarea("", "", window, cx),
            acceptance: fields::new_textarea("", "One per line", window, cx),
            questions: fields::new_textarea("", "One per line", window, cx),
            project: fields::new_select(project_options(w), NO_PROJECT, window, cx),
            meeting_project: fields::new_select(project_options(w), &w.default_project().unwrap_or_default(), window, cx),
        }
    }

    pub fn subscriptions(&self, window: &mut Window, cx: &mut Context<WorkspaceView>) -> Vec<Subscription> {
        vec![
            cx.subscribe_in(&self.filter, window, |this, select, _: &SelectEvent<Vec<Opt>>, _, cx| {
                let filter = match fields::select_value(select, cx).as_str() {
                    FILTER_ALL => Filter::All,
                    NO_PROJECT => Filter::NoProject,
                    id => Filter::Project(id.to_string()),
                };
                send(&this.store, WorkbenchAction::SetFilter(filter), cx);
            }),
            // The repositories shown belong to the chosen project.
            cx.subscribe_in(&self.project, window, |_, _, _: &SelectEvent<Vec<Opt>>, _, cx| cx.notify()),
            fields::on_enter(&self.title, window, cx, |this, _, cx| save_ticket(this, cx)),
            // Save changes follows what was typed.
            cx.subscribe_in(&self.title, window, |_, _, event: &InputEvent, _, cx| redraw(event, cx)),
            cx.subscribe_in(&self.description, window, |_, _, event: &InputEvent, _, cx| redraw(event, cx)),
            cx.subscribe_in(&self.acceptance, window, |_, _, event: &InputEvent, _, cx| redraw(event, cx)),
            cx.subscribe_in(&self.questions, window, |_, _, event: &InputEvent, _, cx| redraw(event, cx)),
        ]
    }

    fn fields(&self, cx: &App) -> Fields {
        Fields {
            title: fields::input_value(&self.title, cx),
            description: fields::textarea_value(&self.description, cx),
            acceptance: fields::textarea_value(&self.acceptance, cx),
            questions: fields::textarea_value(&self.questions, cx),
            project: fields::select_value(&self.project, cx),
        }
    }

    /// Where the columns are, the sideways overflow, and the open ticket, for the off-screen
    /// checks.
    pub fn layout(&self, cx: &App, w: &WorkbenchState) -> serde_json::Value {
        let columns: Vec<[f32; 4]> = (0..TicketStatus::ALL.len())
            .filter_map(|i| self.columns_scroll.bounds_for_item(i))
            .map(|b| [b.origin.x, b.origin.y, b.size.width, b.size.height].map(f32::from))
            .collect();
        serde_json::json!({
            "columns": columns,
            "overflow": f32::from(self.columns_scroll.max_offset().x),
            "openTicket": self.form.as_ref().map(|f| f.id.clone()),
            "openTicketNumber": self.form.as_ref().and_then(|f| w.tickets.iter().find(|t| t.id == f.id)).map(|t| t.number),
            "meetingProject": fields::select_value(&self.meeting_project, cx),
        })
    }
}

fn redraw<V: 'static>(event: &InputEvent, cx: &mut Context<V>) {
    if matches!(event, InputEvent::Change) {
        cx.notify();
    }
}

pub(crate) fn send(store: &Entity<Store>, action: WorkbenchAction, cx: &mut App) {
    Store::dispatch(store, Action::Workbench(action), cx);
}

pub(crate) fn act(store: &Entity<Store>, action: WorkbenchAction) -> kit::Click {
    let store = store.clone();
    Box::new(move |_, _, cx| send(&store, action.clone(), cx))
}

fn filter_value(filter: &Filter) -> String {
    match filter {
        Filter::All => FILTER_ALL.into(),
        Filter::NoProject => NO_PROJECT.into(),
        Filter::Project(id) => id.clone(),
    }
}

fn project_options(w: &WorkbenchState) -> Vec<Opt> {
    let mut options = vec![Opt::new(NO_PROJECT, "No project")];
    options.extend(w.projects.iter().map(|p| Opt::new(p.id.clone(), one_line(&p.name))));
    options
}

fn filter_options(w: &WorkbenchState) -> Vec<Opt> {
    let mut options = vec![Opt::new(FILTER_ALL, "All projects")];
    options.extend(project_options(w));
    options
}

/// "No project" and the projects of the workspace of the saved meeting that is open (the
/// active workspace without one), and the project chosen by default there.
fn meeting_project_options(v: &WorkspaceView, w: &WorkbenchState) -> (Vec<Opt>, String) {
    let workspace = v.page_state.selected_meeting.as_deref().map(|m| w.meeting_workspace(m)).unwrap_or_else(|| w.active().id);
    let mut options = vec![Opt::new(NO_PROJECT, "No project")];
    options.extend(w.projects_in(&workspace).into_iter().map(|p| Opt::new(p.id.clone(), one_line(&p.name))));
    (options, w.default_project_in(&workspace).unwrap_or_default())
}

fn known(w: &WorkbenchState, project: &str) -> String {
    if w.project(project).is_some() { project.to_string() } else { NO_PROJECT.into() }
}

// ---------- the open ticket ----------

/// Opens a ticket in the form, with what is stored.
pub fn open_ticket(v: &mut WorkspaceView, id: &str, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let w = v.store.read(cx).state.workbench.clone();
    let Some(ticket) = w.tickets.iter().find(|t| t.id == id) else { return };
    v.main_scroll.set_offset(point(px(0.), px(0.)));
    fill(v, ticket, &w, window, cx);
}

fn fill(v: &mut WorkspaceView, ticket: &Ticket, w: &WorkbenchState, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let b = &mut v.board;
    b.title.update(cx, |i, cx| i.set_value(one_line(&ticket.title), window, cx));
    b.description.update(cx, |i, cx| i.set_value(ticket.description.clone(), window, cx));
    b.acceptance.update(cx, |i, cx| i.set_value(ticket.acceptance.join("\n"), window, cx));
    b.questions.update(cx, |i, cx| i.set_value(ticket.questions.join("\n"), window, cx));
    fields::set_select(&b.project, Some(project_options(w)), &known(w, ticket.project_id.as_deref().unwrap_or(NO_PROJECT)), window, cx);
    let purposes: Purposes = ticket.repositories.iter().map(|r| (r.repository_id.clone(), r.purpose)).collect();
    b.form = Some(TicketForm { id: ticket.id.clone(), revision: ticket.revision, loaded: b.fields(cx), loaded_purposes: purposes.clone(), purposes });
    cx.notify();
}

/// Follows a change of the stored tickets and projects.
pub fn reload(v: &mut WorkspaceView, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let w = v.store.read(cx).state.workbench.clone();
    fields::set_select(&v.board.filter, Some(filter_options(&w)), &filter_value(&w.filter), window, cx);
    let (options, default) = meeting_project_options(v, &w);
    let chosen = Some(fields::select_value(&v.board.meeting_project, cx)).filter(|c| options.iter().any(|o| o.value.as_ref() == c.as_str())).unwrap_or(default);
    fields::set_select(&v.board.meeting_project, Some(options), &chosen, window, cx);
    let Some((id, revision)) = v.board.form.as_ref().map(|f| (f.id.clone(), f.revision)) else { return cx.notify() };
    match w.tickets.iter().find(|t| t.id == id) {
        None => v.board.form = None,
        // Saved: the form shows what was stored. A refused save keeps what was typed.
        Some(ticket) if ticket.revision != revision => fill(v, ticket, &w, window, cx),
        Some(_) => {
            let chosen = known(&w, &fields::select_value(&v.board.project, cx));
            fields::set_select(&v.board.project, Some(project_options(&w)), &chosen, window, cx);
        }
    }
    cx.notify();
}

/// The default project for the meeting that was just opened.
pub fn meeting_opened(v: &mut WorkspaceView, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let w = v.store.read(cx).state.workbench.clone();
    let (options, default) = meeting_project_options(v, &w);
    fields::set_select(&v.board.meeting_project, Some(options), &default, window, cx);
}

/// Opening Board shows the columns, unless the open ticket has unsaved changes.
pub fn page_opened(v: &mut WorkspaceView, cx: &mut Context<WorkspaceView>) {
    let w = v.store.read(cx).state.workbench.clone();
    if !is_dirty(&v.board, &w, cx) {
        v.board.form = None;
    }
}

/// One repository in the open ticket: id, name, and a short description.
type Row = (String, String, String);

/// The repositories of the chosen project, then the ones the ticket has that are not (or no
/// longer) in it, while the project is not being changed.
fn repository_rows(form: &TicketForm, project: &str, w: &WorkbenchState) -> Vec<Row> {
    let mut rows: Vec<Row> = w.project(project).into_iter().flat_map(|p: &Project| p.repositories.iter()).map(|r| (r.id.clone(), one_line(&r.name), r.github.clone().unwrap_or_else(|| "Folder on this PC".into()))).collect();
    if project == form.loaded.project {
        for id in form.loaded_purposes.keys() {
            if !rows.iter().any(|(row, _, _)| row == id) {
                let name = w.repository_name(id).map(one_line).unwrap_or_else(|| "Removed repository".into());
                rows.push((id.clone(), name, "Not in this project".into()));
            }
        }
    }
    rows
}

/// What the form would store for the repositories.
fn chosen(form: &TicketForm, rows: &[Row]) -> Purposes {
    rows.iter().filter_map(|(id, _, _)| form.purposes.get(id).map(|p| (id.clone(), *p))).collect()
}

fn is_dirty(b: &BoardView, w: &WorkbenchState, cx: &App) -> bool {
    let Some(form) = b.form.as_ref() else { return false };
    let now = b.fields(cx);
    now != form.loaded || chosen(form, &repository_rows(form, &now.project, w)) != form.loaded_purposes
}

fn lines(text: &str) -> Vec<String> {
    text.lines().map(str::trim).filter(|line| !line.is_empty()).map(str::to_string).collect()
}

/// Only what the person changed, so saving an untouched field never asks for approval again.
fn edit_of(loaded: &Fields, now: &Fields, before: &Purposes, after: &Purposes) -> TicketEdit {
    TicketEdit {
        title: (now.title != loaded.title).then(|| now.title.clone()),
        description: (now.description != loaded.description).then(|| now.description.clone()),
        acceptance: (now.acceptance != loaded.acceptance).then(|| lines(&now.acceptance)),
        questions: (now.questions != loaded.questions).then(|| lines(&now.questions)),
        excerpt: None,
        project_id: (now.project != loaded.project).then(|| Some(now.project.clone()).filter(|id| id != NO_PROJECT)),
        repositories: (after != before).then(|| after.iter().map(|(id, purpose)| TicketRepository { repository_id: id.clone(), purpose: *purpose }).collect()),
    }
}

fn save_ticket(v: &mut WorkspaceView, cx: &mut Context<WorkspaceView>) {
    let w = v.store.read(cx).state.workbench.clone();
    if !is_dirty(&v.board, &w, cx) {
        return;
    }
    let Some(form) = v.board.form.as_ref() else { return };
    let now = v.board.fields(cx);
    let after = chosen(form, &repository_rows(form, &now.project, &w));
    let edit = edit_of(&form.loaded, &now, &form.loaded_purposes, &after);
    let id = form.id.clone();
    send(&v.store, WorkbenchAction::EditTicket { id, edit }, cx);
}

fn close_ticket(v: &mut WorkspaceView, cx: &mut Context<WorkspaceView>) {
    v.board.form = None;
    v.main_scroll.set_offset(point(px(0.), px(0.)));
    cx.notify();
}

// ---------- page ----------

/// The frame of one column, with its heading and count.
fn column_shell(status: TicketStatus, count: usize) -> Div {
    div()
        .flex_1()
        .min_w(px(COLUMN_MIN))
        .min_h(px(320.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .p(px(10.))
        .border_1()
        .border_color(rgb(0x3b3734))
        .rounded(px(13.))
        .bg(rgb(0x211f1e))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .px(px(4.))
                .pt(px(2.))
                .pb(px(4.))
                .child(div().text_size(px(11.)).font_weight(FontWeight::MEDIUM).text_color(t::label_small()).child(status.label()))
                .child(div().bg(t::count_bg()).text_color(t::count_text()).rounded(px(5.)).px(px(6.)).py(px(2.)).text_size(px(11.)).child(count.to_string())),
        )
}

pub fn board_page(view: &mut WorkspaceView, state: &AppState, cx: &mut Context<WorkspaceView>) -> Div {
    let w = &state.workbench;
    if let Some(ticket) = view.board.form.as_ref().and_then(|f| w.tickets.iter().find(|t| t.id == f.id)) {
        return ticket_page(view, ticket, w, cx);
    }
    let header = div()
        .mb(px(30.))
        .flex()
        .items_start()
        .justify_between()
        .gap(px(20.))
        .child(div().flex_1().min_w_0().child(kit::h1("Board")).child(kit::subtitle("Draft tickets from your meetings. Approve a ticket before its work starts.")))
        .when(!w.tickets.is_empty(), |d| d.child(div().w(px(200.)).flex_none().child(fields::select_el(&view.board.filter))));
    let header = header.mb(px(18.));
    let header = div().child(header).child(crate::ui::github::switcher_bar(view, state, cx)).children(crate::ui::shared::toolbar(view, state)).children(crate::ui::shared::publish_panel(view, state));
    if w.tickets.is_empty() {
        return div().child(header).child(empty_board(&view.store));
    }
    let entity = cx.entity();
    let columns = TicketStatus::ALL.map(|status| {
        let tickets = w.column(status);
        column_shell(status, tickets.len())
            .when(tickets.is_empty(), |d| d.child(div().py(px(22.)).text_size(px(12.)).text_color(t::muted()).text_center().child("No tickets")))
            .children(tickets.into_iter().map(|ticket| card(ticket, w, &view.store, &entity)))
    });
    div().child(header).child(
        div()
            .relative()
            .child(
                div()
                    .id("board-columns")
                    .flex()
                    .gap(px(12.))
                    .pb(px(12.))
                    .overflow_x_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(&view.board.columns_scroll)
                    .children(columns),
            )
            .child(div().absolute().inset_0().child(Scrollbar::horizontal(&view.board.columns_scroll).id("board-scrollbar").mode(ScrollbarMode::Always).viewport_from_layout())),
    )
}

/// What to do first, above the four columns tickets will move through.
fn empty_board(store: &Entity<Store>) -> Div {
    let store = store.clone();
    let hint = |status: TicketStatus| match status {
        TicketStatus::Todo => "Drafts wait here for your approval.",
        TicketStatus::InProgress => "Approved work that has started.",
        TicketStatus::Review => "Work that is ready to check.",
        TicketStatus::Done => "Finished work.",
    };
    div()
        .child(
            empty_box(
                "▥",
                "No tickets yet",
                "Tickets are drafted from a saved meeting. Open History, pick a meeting and choose Create tickets.",
                Some(kit::primary_button("board-open-history", "Open History", None, false, Box::new(move |_, _, cx| Store::dispatch(&store, Action::OpenPage(Page::History), cx)))),
            )
            .mb(px(18.)),
        )
        .child(
            div().flex().gap(px(12.)).children(
                TicketStatus::ALL.map(|status| column_shell(status, 0).min_h(px(0.)).child(div().py(px(14.)).px(px(4.)).text_size(px(12.)).line_height(relative(1.45)).text_color(t::muted()).child(hint(status)))),
            ),
        )
}

/// A small label with a leading mark.
fn mark_badge(mark: &'static str, label: &'static str, colors: (Rgba, Rgba, Rgba)) -> Div {
    let (border, bg, text) = colors;
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(4.))
        .text_size(px(11.))
        .border_1()
        .border_color(border)
        .bg(bg)
        .text_color(text)
        .rounded(px(6.))
        .px(px(7.))
        .py(px(3.))
        .child(div().font_family("Segoe UI Symbol").child(mark))
        .child(label)
}

fn approval_badge(approved: bool) -> Div {
    if approved {
        mark_badge("✓", "Approved", (t::badge_border(), t::badge_bg(), t::badge_text()))
    } else {
        mark_badge("!", "Needs approval", (t::warning_border(), t::warning_bg(), t::warning_text()))
    }
}

fn status_badge(status: TicketStatus) -> Div {
    div().flex_none().text_size(px(11.)).border_1().border_color(t::secondary_border()).bg(t::count_bg()).text_color(t::count_text()).rounded(px(6.)).px(px(7.)).py(px(3.)).child(status.label())
}

/// The button that moves a card on.
fn next_label(status: TicketStatus) -> &'static str {
    match status {
        TicketStatus::Todo => "To do →",
        TicketStatus::InProgress => "Start →",
        TicketStatus::Review => "Review →",
        TicketStatus::Done => "Done →",
    }
}

/// "Change: api, web" for a card, or nothing when there is none.
fn repositories_line(ticket: &Ticket, purpose: RepoPurpose, label: &str, w: &WorkbenchState) -> Option<String> {
    let names: Vec<String> =
        ticket.repositories.iter().filter(|r| r.purpose == purpose).map(|r| w.repository_name(&r.repository_id).map(one_line).unwrap_or_else(|| "removed repository".into())).collect();
    (!names.is_empty()).then(|| format!("{label}: {}", names.join(", ")))
}

fn card(ticket: &Ticket, w: &WorkbenchState, store: &Entity<Store>, entity: &Entity<WorkspaceView>) -> Div {
    let small = |text: String| div().mt(px(4.)).text_size(px(12.)).line_height(relative(1.35)).text_color(t::muted()).child(text);
    let project = w.project_of(ticket).map(|p| one_line(&p.name)).unwrap_or_else(|| "No project".into());
    let mut repositories: Vec<String> =
        [(RepoPurpose::Change, "Change"), (RepoPurpose::Reference, "Reference")].into_iter().filter_map(|(purpose, label)| repositories_line(ticket, purpose, label, w)).collect();
    if repositories.is_empty() {
        repositories.push("No repositories".into());
    }
    let (left, right) = neighbours(ticket.status);
    // A ticket that still needs approval offers only that.
    let right = right.filter(|_| ticket.approved() || ticket.status != TicketStatus::Todo);
    let move_to = |side: &str, text: String, status: TicketStatus| {
        kit::small_button(SharedString::from(format!("move-{side}-{}", ticket.id)), text, false, act(store, WorkbenchAction::MoveTicket { id: ticket.id.clone(), status }))
    };
    let approve = (!ticket.approved()).then(|| {
        if ticket.can_approve() {
            kit::small_button(SharedString::from(format!("approve-{}", ticket.id)), "Approve", false, act(store, WorkbenchAction::ApproveTicket(ticket.id.clone()))).relative().child(probe(format!("approve{}", ticket.number)))
        } else {
            // Nothing to approve yet: the ticket opens, to name a repository to change.
            let (e, id) = (entity.clone(), ticket.id.clone());
            kit::small_button(SharedString::from(format!("review-{}", ticket.id)), "Open", false, Box::new(move |_, window, cx| e.update(cx, |v, cx| open_ticket(v, &id, window, cx))))
        }
    });
    let draft = !ticket.is_shared() && w.active().kind != copilot_core::workbench::WorkspaceKind::Personal;
    let selected = w.shared.selected.contains(&ticket.id);
    let select = draft.then(|| kit::small_button(SharedString::from(format!("select-{}", ticket.id)), if selected { "Selected ✓" } else { "Select" }, false, act(store, WorkbenchAction::ToggleSelect(ticket.id.clone()))));
    let publish = draft.then(|| kit::small_button(SharedString::from(format!("publish-{}", ticket.id)), "Publish", false, act(store, WorkbenchAction::OpenPublish { ids: vec![ticket.id.clone()] })));
    let e = entity.clone();
    let id = ticket.id.clone();
    div()
        .flex_none()
        .flex()
        .flex_col()
        .overflow_hidden()
        .bg(t::file_row())
        .border_1()
        .border_color(t::line())
        .rounded(px(10.))
        .child(
            div()
                .id(SharedString::from(format!("ticket-{}", ticket.id)))
                .relative()
                .p(px(11.))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(0x383330)))
                .on_click(move |_, window, cx| e.update(cx, |v, cx| open_ticket(v, &id, window, cx)))
                .child(probe(format!("card{}", ticket.number)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(6.))
                        .child(div().text_size(px(12.)).text_color(t::muted()).child(format!("#{}", ticket.number)))
                        .child(approval_badge(ticket.approved())),
                )
                .child(div().id(SharedString::from(format!("where-{}", ticket.id))).mt(px(5.)).text_size(px(11.)).text_color(t::secondary_text()).truncate().child(crate::ui::shared::where_text(ticket)))
                .children(crate::ui::shared::state_marks(ticket).into_iter().map(|mark| div().mt(px(3.)).text_size(px(11.)).text_color(t::warning_text()).child(mark)))
                .child(div().mt(px(7.)).mb(px(6.)).text_size(px(13.)).line_height(relative(1.35)).font_weight(FontWeight(550.)).line_clamp(3).child(one_line(&ticket.title)))
                .child(small(project).text_color(t::secondary_text()).truncate())
                .children(repositories.into_iter().map(|text| small(text).line_clamp(2)))
                .when(!ticket.meeting_title.is_empty(), |d| d.child(small(format!("From {}", one_line(&ticket.meeting_title))).line_clamp(2))),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(6.))
                .px(px(10.))
                .py(px(9.))
                .border_t_1()
                .border_color(t::line())
                .children(left.map(|s| move_to("left", "← Back".to_string(), s)))
                .children(approve)
                .children(select)
                .children(publish)
                .children(right.map(|s| move_to("right", next_label(s).to_string(), s))),
        )
}

/// The dashed box of an empty page.
pub fn empty_box(icon: &'static str, title: &'static str, text: &'static str, button: Option<Stateful<Div>>) -> Div {
    div()
        .border_1()
        .border_dashed()
        .border_color(rgb(0x5b534d))
        .rounded(px(12.))
        .px(px(20.))
        .py(px(32.))
        .bg(rgb(0x2d2a28))
        .flex()
        .flex_col()
        .items_center()
        .child(div().mb(px(14.)).text_size(px(30.)).font_family("Segoe UI Symbol").text_color(rgb(0xa79c93)).child(icon))
        .child(kit::h2(title))
        .child(div().my(px(12.)).text_size(px(12.)).line_height(relative(1.7)).text_color(t::muted()).text_center().child(text))
        .children(button)
}

fn ticket_page(view: &WorkspaceView, ticket: &Ticket, w: &WorkbenchState, cx: &mut Context<WorkspaceView>) -> Div {
    let b = &view.board;
    let entity = cx.entity();
    let dirty = is_dirty(b, w, cx);
    let back: kit::Click = {
        let e = entity.clone();
        if dirty {
            kit::confirm("Discard your changes to this ticket?", move |cx| e.update(cx, close_ticket))
        } else {
            Box::new(move |_, _, cx| e.update(cx, close_ticket))
        }
    };
    let Some(form) = b.form.as_ref() else { return div() };
    let project = fields::select_value(&b.project, cx);
    let rows = repository_rows(form, &project, w);
    let empty_repositories = if project == NO_PROJECT { "Choose a project to name the repositories this ticket changes." } else { "This project has no repositories yet. Add them in Projects." };
    let repositories = rows.iter().map(|(id, name, about)| {
        let now = form.purposes.get(id).copied();
        let choice = |key: &str, label: &'static str, purpose: Option<RepoPurpose>| {
            let on = now == purpose;
            let e = entity.clone();
            let id = id.clone();
            div()
                .id(SharedString::from(format!("repo-{key}-{id}")))
                .flex()
                .items_center()
                .gap(px(5.))
                .px(px(9.))
                .py(px(6.))
                .rounded(px(7.))
                .border_1()
                .border_color(if on { t::input_border().into() } else { transparent_black() })
                .when(on, |d| d.bg(rgb(0x3b3530)).text_color(white()))
                .when(!on, |d| d.text_color(t::text_button()).hover(|s| s.text_color(white()).bg(rgba(0xffffff09))))
                .text_size(px(11.))
                .cursor_pointer()
                .on_click(move |_, _, cx| {
                    e.update(cx, |v, cx| {
                        if let Some(form) = v.board.form.as_mut() {
                            match purpose {
                                Some(p) => drop(form.purposes.insert(id.clone(), p)),
                                None => drop(form.purposes.remove(&id)),
                            }
                        }
                        cx.notify();
                    })
                })
                .child(div().font_family("Segoe UI Symbol").child(if on { "◉" } else { "○" }))
                .child(label)
        };
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .py(px(6.))
            .border_t_1()
            .border_color(t::line())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_size(px(12.)).font_weight(FontWeight(550.)).truncate().child(name.clone()))
                    .child(div().mt(px(2.)).text_size(px(11.)).text_color(t::muted()).truncate().child(about.clone())),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(px(4.))
                    .child(choice("none", "Not used", None))
                    .child(choice("change", "Change", Some(RepoPurpose::Change)))
                    .child(choice("reference", "Reference", Some(RepoPurpose::Reference))),
            )
    });
    let from = if ticket.meeting_title.is_empty() { "From a meeting".to_string() } else { format!("From {}", one_line(&ticket.meeting_title)) };
    div()
        .child(
            div()
                .mb(px(20.))
                .flex()
                .items_center()
                .gap(px(14.))
                .child(
                    div()
                        .id("ticket-back")
                        .size(px(36.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(10.))
                        .bg(rgb(0x393431))
                        .text_color(rgb(0xd2c7be))
                        .text_size(px(21.))
                        .cursor_pointer()
                        .on_click(back)
                        .child("←"),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().text_size(px(20.)).line_height(relative(1.2)).font_weight(FontWeight::SEMIBOLD).truncate().child(format!("#{}  {}", ticket.number, one_line(&ticket.title))))
                        .child(div().mt(px(5.)).text_size(px(12.)).text_color(t::muted()).truncate().child(from))
                        .child(div().id("ticket-where").mt(px(3.)).text_size(px(12.)).text_color(t::secondary_text()).truncate().child(crate::ui::shared::where_text(ticket))),
                )
                .child(div().flex().flex_none().items_center().gap(px(8.)).child(status_badge(ticket.status)).child(approval_badge(ticket.approved()))),
        )
        .child(
            kit::settings_card()
                .child(
                    div()
                        .mb(px(17.))
                        .flex()
                        .gap(px(18.))
                        .child(kit::field("Title", fields::input_el(&b.title).relative().child(probe("ticketTitle"))).flex_1().min_w_0())
                        .child(kit::field("Project", fields::select_el(&b.project)).w(px(200.)).flex_none()),
                )
                .child(kit::field("Description", fields::textarea_el(&b.description, 100.)).mb(px(17.)))
                .child(
                    div()
                        .mb(px(17.))
                        .grid()
                        .grid_cols(2)
                        .gap(px(18.))
                        .child(kit::field("Acceptance, one per line", fields::textarea_el(&b.acceptance, 90.)))
                        .child(kit::field("Open questions, one per line", fields::textarea_el(&b.questions, 90.))),
                )
                .child(kit::field(
                    "Repositories",
                    div()
                        .flex()
                        .flex_col()
                        .child(kit::small_hint("Change: the work edits it. Reference: the work only reads it.").mb(px(6.)))
                        .when(rows.is_empty(), |d| d.child(kit::small_hint(empty_repositories)))
                        .children(repositories),
                ))
                .when(!ticket.excerpt.is_empty(), |d| {
                    d.child(
                        kit::field(
                            "What was said",
                            div()
                                .p(px(14.))
                                .border_1()
                                .border_color(t::line())
                                .rounded(px(8.))
                                .bg(rgb(0x302a26))
                                .text_size(px(12.))
                                .font_weight(FontWeight::NORMAL)
                                .line_height(relative(1.7))
                                .text_color(t::inline_check())
                                .child(ticket.excerpt.clone()),
                        )
                        .mt(px(17.)),
                    )
                }),
        )
        .child(crate::ui::shared::ticket_section(view, ticket, w, view.store.read(cx).state.focus_active() || w.github.work.is_some()))
}

/// The open ticket's action row, pinned to the bottom of the page. The frame around it
/// (a top border and a background of its own) is drawn by the workspace.
pub fn ticket_actions(view: &WorkspaceView, state: &AppState, cx: &mut Context<WorkspaceView>) -> Option<Div> {
    let w = &state.workbench;
    let form = view.board.form.as_ref()?;
    let ticket = w.tickets.iter().find(|t| t.id == form.id)?;
    let dirty = is_dirty(&view.board, w, cx);
    let approved = ticket.approved();
    let store = view.store.clone();
    let hint = if dirty {
        if approved { "Saving asks for approval again." } else { "Save your changes before approving." }
    } else if approved {
        "Any change asks for approval again."
    } else {
        "Approving needs a title and one repository to change."
    };
    let e_save = cx.entity();
    let delete = {
        let id = ticket.id.clone();
        let store = store.clone();
        kit::confirm(if ticket.is_shared() { format!("Delete ticket #{} here? The issue stays on GitHub and is not read in again.", ticket.number) } else { format!("Delete ticket #{}? This cannot be undone.", ticket.number) }, move |cx| send(&store, WorkbenchAction::DeleteTicket(id.clone()), cx))
    };
    Some(
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .py(px(14.))
            .child(kit::primary_button("ticket-save", "Save changes", None, !dirty, Box::new(move |_, _, cx| e_save.update(cx, save_ticket))).relative().child(probe("ticketSave")))
            .when(!approved, |d| d.child(kit::primary_button("ticket-approve", "Approve", None, dirty, act(&store, WorkbenchAction::ApproveTicket(ticket.id.clone())))))
            .child(div().flex_1().min_w_0().text_size(px(12.)).text_color(t::muted()).truncate().child(hint))
            .child(div().flex_none().ml(px(8.)).pl(px(12.)).border_l_1().border_color(t::line()).child(kit::danger_button("ticket-delete", "Delete", true, false, delete))),
    )
}

// ---------- Create tickets on a saved meeting ----------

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
        kit::confirm(format!("This meeting already has {count} on the board. Create more from it?"), move |cx| create(true, cx))
    } else {
        Box::new(move |_, _, cx| create(false, cx))
    };
    let label = if working_here {
        "Creating tickets…"
    } else if existing > 0 {
        "Create more tickets"
    } else {
        "Create tickets"
    };
    // The meeting's own workspace decides which projects it can use.
    let many = w.workspaces.len() > 1;
    let has_projects = !w.projects_in(&w.meeting_workspace(&meeting_id)).is_empty();
    div()
        .mt(px(18.))
        .pt(px(18.))
        .border_t_1()
        .border_color(t::line())
        .child(
            div()
                .flex()
                .items_end()
                .gap(px(14.))
                .when(many && !working_here, |d| d.child(kit::field("Workspace", fields::select_el(&view.github.meeting_workspace)).w(px(240.)).flex_none().relative().child(probe("meetingWorkspace"))))
                .when(!working_here && has_projects, |d| {
                    d.child(kit::field("Project for tickets", fields::select_el(&view.board.meeting_project)).w(px(240.)).flex_none().relative().child(probe("ticketsProject")))
                })
                .child(kit::secondary_button("create-tickets", label, None, blocked, click).relative().child(probe("createTickets")))
                .when(working_here, |d| d.child(kit::text_button("stop-tickets", "Stop", None, false, act(&view.store, WorkbenchAction::CancelTickets)))),
        )
        .when(many, |d| d.child(kit::small_hint("The workspace says where the tickets of this meeting go. The meeting itself stays on this PC.").mt(px(9.))))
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
    Some(
        div()
            .mt(px(14.))
            .px(px(14.))
            .py(px(10.))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .bg(t::file_row())
            .border_1()
            .border_color(t::line())
            .rounded(px(9.))
            .text_size(px(12.))
            .text_color(t::secondary_text())
            .child(div().flex_1().min_w_0().child(text))
            .when(existing > 0 && !focus, |d| {
                d.child(kit::secondary_button("open-board", "View on Board", None, false, Box::new(move |_, _, cx| Store::dispatch(&store, Action::OpenPage(Page::Board), cx))).px(px(11.)).py(px(6.)))
            }),
    )
}

#[cfg(test)]
mod tests {
    // GPUI has a `test` attribute of its own.
    use super::*;
    use core::prelude::v1::test;

    fn fields(title: &str, acceptance: &str, project: &str) -> Fields {
        Fields { title: title.into(), description: "Text".into(), acceptance: acceptance.into(), questions: String::new(), project: project.into() }
    }

    #[test]
    fn only_changed_fields_are_saved() {
        let loaded = fields("Title", "a\nb", "p1");
        let repos = Purposes::from([("r1".to_string(), RepoPurpose::Change)]);
        assert_eq!(edit_of(&loaded, &loaded, &repos, &repos), TicketEdit::default());
        let edit = edit_of(&loaded, &fields("New", " a \n\n c\r\n", "p1"), &repos, &repos);
        assert_eq!(edit, TicketEdit { title: Some("New".into()), acceptance: Some(vec!["a".into(), "c".into()]), ..Default::default() });
        // Out of the project, into another one, and other repositories.
        assert_eq!(edit_of(&loaded, &fields("Title", "a\nb", ""), &repos, &repos).project_id, Some(None));
        assert_eq!(edit_of(&loaded, &fields("Title", "a\nb", "p2"), &repos, &repos).project_id, Some(Some("p2".into())));
        let after = Purposes::from([("r1".to_string(), RepoPurpose::Reference), ("r2".to_string(), RepoPurpose::Change)]);
        let edit = edit_of(&loaded, &loaded, &repos, &after);
        assert_eq!(edit.repositories.unwrap().len(), 2);
        assert!(edit.title.is_none() && edit.project_id.is_none());
    }

    #[test]
    fn the_open_ticket_lists_the_projects_repositories_and_keeps_removed_ones_visible() {
        use copilot_core::workbench::Repository;
        use std::sync::Arc;
        let mut project = Project::new("Checkout");
        let mut api = Repository::new("api");
        api.github = Some("acme/api".into());
        project.repositories = vec![api.clone(), Repository::new("web")];
        let mut other = Project::new("Other");
        other.repositories = vec![Repository::new("tools")];
        let w = WorkbenchState { projects: Arc::new(vec![project.clone(), other.clone()]), ..Default::default() };
        let gone = "gone".to_string();
        let purposes = Purposes::from([(api.id.clone(), RepoPurpose::Change), (gone.clone(), RepoPurpose::Reference)]);
        let form = TicketForm { id: "t".into(), revision: 1, loaded: fields("T", "", &project.id), loaded_purposes: purposes.clone(), purposes };
        let rows = repository_rows(&form, &project.id, &w);
        assert_eq!(rows.iter().map(|r| r.1.as_str()).collect::<Vec<_>>(), ["api", "web", "Removed repository"]);
        // Nothing changed: what would be stored is what is stored.
        assert_eq!(chosen(&form, &rows), form.loaded_purposes);
        // Another project: only its repositories, none of them chosen yet.
        let rows = repository_rows(&form, &other.id, &w);
        assert_eq!(rows.iter().map(|r| r.1.as_str()).collect::<Vec<_>>(), ["tools"]);
        assert!(chosen(&form, &rows).is_empty());
        assert!(repository_rows(&form, NO_PROJECT, &w).is_empty());
    }

    #[test]
    fn ticket_texts_are_never_rendered_as_markdown_or_links() {
        let source = include_str!("board.rs");
        let code = source.split("#[cfg(test)]").next().unwrap();
        for needle in ["markdown", "open_url", "href", "Link::", "Command::"] {
            assert!(!code.contains(needle), "{needle}");
        }
    }
}
