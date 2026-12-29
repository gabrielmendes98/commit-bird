//! The open ticket: a post to read at the left, its details at the right, and a bar at the foot
//! with the one next step. A press on the words turns them into fields; what was changed is
//! saved as one edit, with only the fields that differ.
use std::collections::BTreeMap;
use std::rc::Rc;

use commit_bird_core::workbench::pulls::PullState;
use commit_bird_core::workbench::{Project, RepoPurpose, Ticket, TicketEdit, TicketRepository, TicketStatus};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::card::{approval_tag, move_rows, owner_of, suggested_owner};
use super::{BoardView, NO_PROJECT, act, held, column_name, conflict, is_draft, project_options, room_for_details, send};
use crate::controller::Store;
use crate::model::AppState;
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::fields;
use crate::ui::kit::{self, MenuEntry, Tone, icons};
use crate::ui::probe::probe;
use crate::ui::shell::{Frame, Header};
use crate::ui::workspace::WorkspaceView;
use crate::workbench::code::CodeAction;
use crate::workbench::pulls::PullAction;
use crate::workbench::shared::issue_url;
use crate::workbench::{WorkbenchAction, WorkbenchState, one_line};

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
pub(super) struct TicketForm {
    pub(super) id: String,
    revision: u64,
    loaded: Fields,
    loaded_purposes: Purposes,
    purposes: Purposes,
}

impl BoardView {
    fn fields(&self, cx: &App) -> Fields {
        Fields {
            title: fields::input_value(&self.title, cx),
            description: fields::textarea_value(&self.description, cx),
            acceptance: fields::textarea_value(&self.acceptance, cx),
            questions: fields::textarea_value(&self.questions, cx),
            project: fields::select_value(&self.project, cx),
        }
    }
}

fn known(w: &WorkbenchState, project: &str) -> String {
    if w.project(project).is_some() { project.to_string() } else { NO_PROJECT.into() }
}

// ---------- the form ----------

/// Opens a ticket, with what is stored.
pub fn open_ticket(v: &mut WorkspaceView, id: &str, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let w = v.store.read(cx).state.workbench.clone();
    let Some(ticket) = w.tickets.iter().find(|t| t.id == id) else { return };
    v.main_scroll.set_offset(point(px(0.), px(0.)));
    v.board.details_scroll.set_offset(point(px(0.), px(0.)));
    fill(v, ticket, &w, window, cx);
}

pub(super) fn open_for_edit(v: &mut WorkspaceView, id: &str, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    open_ticket(v, id, window, cx);
    if v.board.form.as_ref().is_some_and(|form| form.id == id) {
        edit(v, Part::Title, window, cx);
    }
}

/// Puts what is stored into the fields and shows it as text again.
fn fill(v: &mut WorkspaceView, ticket: &Ticket, w: &WorkbenchState, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let b = &mut v.board;
    b.title.update(cx, |i, cx| i.set_value(one_line(&ticket.title), window, cx));
    b.description.update(cx, |i, cx| i.set_value(ticket.description.clone(), window, cx));
    b.acceptance.update(cx, |i, cx| i.set_value(ticket.acceptance.join("\n"), window, cx));
    b.questions.update(cx, |i, cx| i.set_value(ticket.questions.join("\n"), window, cx));
    fields::set_select(&b.project, Some(project_options(w)), &known(w, ticket.project_id.as_deref().unwrap_or(NO_PROJECT)), window, cx);
    let purposes: Purposes = ticket.repositories.iter().map(|r| (r.repository_id.clone(), r.purpose)).collect();
    b.form = Some(TicketForm { id: ticket.id.clone(), revision: ticket.revision, loaded: b.fields(cx), loaded_purposes: purposes.clone(), purposes });
    b.editing = false;
    cx.notify();
}

/// Follows a change of the stored tickets and projects.
pub(super) fn follow(v: &mut WorkspaceView, w: &WorkbenchState, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let Some((id, revision)) = v.board.form.as_ref().map(|f| (f.id.clone(), f.revision)) else { return };
    match w.tickets.iter().find(|t| t.id == id) {
        None => v.board.form = None,
        // Saved: the page shows what was stored. A refused save keeps what was typed.
        Some(ticket) if ticket.revision != revision => fill(v, ticket, w, window, cx),
        Some(_) => {
            let chosen = known(w, &fields::select_value(&v.board.project, cx));
            fields::set_select(&v.board.project, Some(project_options(w)), &chosen, window, cx);
        }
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

pub(super) fn is_dirty(b: &BoardView, w: &WorkbenchState, cx: &App) -> bool {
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

pub(super) fn save(v: &mut WorkspaceView, cx: &mut Context<WorkspaceView>) {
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

/// Throws away what was typed and chosen.
fn reset(v: &mut WorkspaceView, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let w = v.store.read(cx).state.workbench.clone();
    let id = v.board.form.as_ref().map(|f| f.id.clone());
    if let Some(ticket) = id.and_then(|id| w.tickets.iter().find(|t| t.id == id)) {
        fill(v, ticket, &w, window, cx);
    }
}

fn close(v: &mut WorkspaceView, cx: &mut Context<WorkspaceView>) {
    v.board.form = None;
    v.main_scroll.set_offset(point(px(0.), px(0.)));
    cx.notify();
}

/// A part of the text that can be edited.
#[derive(Clone, Copy)]
enum Part {
    Title,
    Description,
    Acceptance,
    Questions,
}

/// Turns the words into fields, with the cursor in the one that was pressed.
fn edit(v: &mut WorkspaceView, part: Part, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let b = &mut v.board;
    b.editing = true;
    match part {
        Part::Title => b.title.update(cx, |i, cx| i.focus(window, cx)),
        Part::Description => b.description.update(cx, |i, cx| i.focus(window, cx)),
        Part::Acceptance => b.acceptance.update(cx, |i, cx| i.focus(window, cx)),
        Part::Questions => b.questions.update(cx, |i, cx| i.focus(window, cx)),
    }
    cx.notify();
}

// ---------- the next step ----------

/// The one thing to do next with a ticket.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Step {
    /// It was changed here and on GitHub.
    Settle,
    /// It cannot be approved yet, and what it needs first.
    Missing(Need),
    ApproveAndOpen,
    OpenInCode,
    CreatePull,
    /// `owner/name` and the number of its first open pull request.
    OpenPull(String, u64),
    Review,
    /// What its pull requests say: "Move to Review" or "Move to Done".
    Move(TicketStatus),
    Nothing,
}

/// What a ticket has to have before it can be approved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Need {
    Title,
    Repository,
}

impl Need {
    /// The button that leads to it, on a card and in the ticket.
    pub(super) fn button(self) -> &'static str {
        match self {
            Need::Title => "Write a title",
            Need::Repository => "Choose repository",
        }
    }
}

pub(super) fn need_of(ticket: &Ticket) -> Option<Need> {
    (!ticket.can_approve()).then(|| if ticket.has_change_repository() { Need::Title } else { Need::Repository })
}

/// Goes to what the open ticket needs: the cursor into the title, or the choices of the field that
/// names a repository open. Without a project that is the project.
pub(super) fn lead_to(v: &mut WorkspaceView, need: Need, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    if need == Need::Title {
        return edit(v, Part::Title, window, cx);
    }
    if !room_for_details(window) {
        v.main_scroll.scroll_to_bottom();
    }
    // A menu opens under its field, which has to be drawn first.
    let entity = cx.entity();
    window.on_next_frame(move |window, _| {
        window.on_next_frame(move |window, cx| {
            entity.update(cx, |v, cx| {
                let w = v.store.read(cx).state.workbench.clone();
                let project = fields::select_value(&v.board.project, cx);
                let Some(form) = v.board.form.as_ref() else { return };
                let (field, rows) = match repository_rows(form, &project, &w).first() {
                    Some((id, ..)) => (SharedString::from(format!("repo-purpose-{id}")), purpose_rows(id, form.purposes.get(id).copied(), &cx.entity())),
                    None => ("ticket-project".into(), project_rows(&v.board.project, cx)),
                };
                kit::open_menu(field.into(), Some(220.), rows, window, cx);
            })
        })
    });
    cx.notify();
}

/// The first pull request of a ticket that is still open.
fn open_pull(ticket: &Ticket, w: &WorkbenchState) -> Option<(String, u64)> {
    w.pulls.list.iter().find(|row| row.ticket == ticket.id && row.pull.state == PullState::Open).map(|row| (row.pull.repository.clone(), row.pull.number))
}

fn next_step(ticket: &Ticket, w: &WorkbenchState) -> Step {
    if ticket.remote.as_ref().is_some_and(|r| r.theirs.is_some()) {
        return Step::Settle;
    }
    if !ticket.approved() && ticket.status != TicketStatus::Done {
        return need_of(ticket).map_or(Step::ApproveAndOpen, Step::Missing);
    }
    if let Some(offer) = w.pulls.tickets.get(&ticket.id).and_then(|p| p.offer) {
        return Step::Move(offer);
    }
    let pull = open_pull(ticket, w).map(|(repository, number)| Step::OpenPull(repository, number));
    let session = w.code.session_of(&ticket.id);
    match ticket.status {
        TicketStatus::Todo => Step::OpenInCode,
        TicketStatus::InProgress => {
            let commits = session.and_then(|s| w.code.work.get(&s.id)).is_some_and(|work| work.trees.iter().any(|tree| tree.ahead > 0));
            pull.unwrap_or(if commits { Step::CreatePull } else { Step::OpenInCode })
        }
        TicketStatus::Review => {
            // A review of the commits that are there now; an older one does not count.
            let reviewed = w.pulls.reviews.iter().any(|r| r.ticket_id == ticket.id && !w.pulls.stale.contains(&r.id));
            match pull {
                Some(_) if !reviewed && session.is_some() => Step::Review,
                Some(pull) => pull,
                None => Step::OpenInCode,
            }
        }
        TicketStatus::Done => pull.unwrap_or(Step::Nothing),
    }
}

// ---------- the page ----------

pub(super) fn page(view: &WorkspaceView, ticket: &Ticket, state: &AppState, window: &Window, cx: &mut Context<WorkspaceView>) -> Frame {
    let w = &state.workbench;
    let Some(form) = view.board.form.as_ref() else { return Frame::new(Header::new(icons::BOARD, "Board", ""), div()) };
    let dirty = is_dirty(&view.board, w, cx);
    let wide = room_for_details(window);
    let details = details(view, ticket, form, state, cx);
    let step = next_step(ticket, w);
    let bar = foot(view, ticket, &step, state, dirty, cx);
    // Without the bar its menu is in the header.
    let more = bar.is_none().then(|| more_button(view, ticket, &step, state));
    let news: Vec<Div> = notices(view, ticket, state).into_iter().chain(conflict::panel(ticket, &view.store)).collect();
    let news = (!news.is_empty()).then(|| div().flex().flex_col().gap(px(8.)).children(news));
    let body = div().flex().flex_col().gap(px(20.));
    let body = if view.board.editing {
        body.children(news).child(editor(&view.board, ticket))
    } else {
        // What the ticket is about comes first, then what is wrong with it.
        let between = news.unwrap_or_else(kit::divider);
        div().child(title(ticket, &cx.entity())).child(body.mt(px(12.)).child(between).child(post(ticket, &cx.entity())))
    };
    let body = body
        // Without a column at the right the details follow the text.
        .when(!wide, |d| d.child(kit::divider().my(px(4.))));
    let (body, column) = if wide {
        (body, Some(kit::scroll_area("ticket-details", &view.board.details_scroll, details.px(px(16.)).pt(px(16.)).pb(px(24.)))))
    } else {
        (body.child(details), None)
    };
    Frame::new(header(view, ticket, dirty, more, cx), body).people(column).foot(bar.map(|bar| div().relative().child(fade()).child(bar)))
}

/// The text fades out all the way down to the bar. The fade is as high as the room below the last
/// line, so that this line is clear once it is scrolled to.
fn fade() -> Div {
    let (height, page) = (px(24.), t::page());
    kit::fade_above().top(-height).h(height).bg(linear_gradient(180., linear_color_stop(t::with_alpha(page, 0.), 0.), linear_color_stop(page, 1.)))
}

fn header(view: &WorkspaceView, ticket: &Ticket, dirty: bool, more: Option<kit::IconButton>, cx: &mut Context<WorkspaceView>) -> Header {
    let entity = cx.entity();
    let back: kit::Click = {
        let e = entity.clone();
        if dirty {
            kit::confirm("Discard your changes to this ticket?", move |cx| e.update(cx, close))
        } else {
            Box::new(move |_, _, cx| e.update(cx, close))
        }
    };
    let editing = view.board.editing;
    let toggle = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
        entity.update(cx, |v, cx| {
            if v.board.editing {
                v.board.editing = false;
                cx.notify();
            } else {
                edit(v, Part::Title, window, cx);
            }
        })
    };
    let header = Header::new(icons::BOARD, format!("Ticket #{}", ticket.number), "")
        .back(kit::icon_button("ticket-back", icons::BACK, "Back to the Board").probe("ticketBack").on_click(back))
        .tool(
            kit::icon_button("ticket-edit", icons::EDIT, if editing { "Show as text" } else { "Edit" })
                .on(editing)
                // As text the page shows what is stored, so what was typed would seem lost.
                .blocked((editing && dirty).then_some("Save or reset your changes first."))
                .probe("ticketEdit")
                .on_click(toggle),
        );
    match more {
        Some(more) => header.tool(more),
        None => header,
    }
}

/// What has to be known before anything else, above the text.
fn notices(view: &WorkspaceView, ticket: &Ticket, state: &AppState) -> Option<Div> {
    let w = &state.workbench;
    let store = &view.store;
    let remote = ticket.remote.as_ref()?;
    let held = held(state);
    let gone = remote.gone.then(|| kit::banner(Tone::Warn, "Your copy stays here; nothing was deleted.").title("This issue is no longer visible on GitHub"));
    let taken = w.shared.assigned_to.get(&ticket.id).map(|login| {
        let login = one_line(login);
        let (store, id) = (store.clone(), ticket.id.clone());
        let message = format!("Take over ticket #{} from {login}? Their assignment on GitHub will be replaced by yours.", ticket.number);
        let take = kit::confirm(message, move |cx| send(&store, WorkbenchAction::TakeOver(id.clone()), cx));
        kit::banner(Tone::Bad, "Take it over only if you agreed on that.")
            .title(format!("{login} already has this ticket"))
            .action(kit::button("ticket-take-over", "Take over").raised().disabled(held).probe("ticketTakeOver").on_click(take))
    });
    let unsaved = (ticket.changed_here() && remote.theirs.is_none()).then(|| {
        kit::banner(Tone::Plain, "Your team still sees the version before your changes.")
            .title("This version is not on GitHub yet")
            .action(kit::button("shared-save", "Save to GitHub").primary().disabled(held).probe("sharedSave").on_click(act(store, WorkbenchAction::SaveShared(ticket.id.clone()))))
    });
    let all: Vec<kit::Banner> = gone.into_iter().chain(taken).chain(unsaved).collect();
    (!all.is_empty()).then(|| div().flex().flex_col().gap(px(8.)).children(all))
}

// ---------- the text ----------

/// Words that turn into a field when they are pressed.
fn editable(id: &'static str, part: Part, entity: &Entity<WorkspaceView>, el: impl IntoElement) -> Stateful<Div> {
    let entity = entity.clone();
    div()
        .id(id)
        .relative()
        .mx(px(-8.))
        .px(px(8.))
        .py(px(4.))
        .rounded(t::RADIUS_4)
        .cursor(CursorStyle::IBeam)
        .hover(|s| s.bg(t::message_hover()))
        .on_click(move |_, window, cx| entity.update(cx, |v, cx| edit(v, part, window, cx)))
        .child(el)
}

/// What the ticket is called, over the whole page.
fn title(ticket: &Ticket, entity: &Entity<WorkspaceView>) -> Stateful<Div> {
    let title = one_line(&ticket.title);
    editable("ticket-title", Part::Title, entity, div().type_display().text_color(if title.is_empty() { t::muted() } else { t::strong() }).child(if title.is_empty() { "No title yet".to_string() } else { title }))
        .child(probe("ticketTitle"))
}

/// The ticket as a post: who wrote it, and the text.
fn post(ticket: &Ticket, entity: &Entity<WorkspaceView>) -> Div {
    // A ticket that was made on GitHub by somebody else has no meeting here.
    let (picture, name, from) = match ticket.remote.as_ref().filter(|_| ticket.meeting_id.is_none()) {
        Some(_) => (icons::GITHUB, "GitHub", "Read from an issue".to_string()),
        None => (icons::AGENT, "Commit Bird", "Drafted from a meeting".to_string()),
    };
    let from = match chrono::DateTime::from_timestamp_millis(ticket.created_at).filter(|_| ticket.created_at > 0) {
        Some(at) => format!("{from}, {}", at.with_timezone(&chrono::Local).format("%b %-d, %Y")),
        None => from,
    };
    let empty = ticket.description.trim().is_empty();
    let text = div().type_body().text_color(if empty { t::muted() } else { t::text() }).child(if empty { "No description yet. Press here to write one.".to_string() } else { ticket.description.trim().to_string() });
    let section = |title: &'static str, el: AnyElement| div().flex().flex_col().gap(px(8.)).child(kit::section_title(title)).child(el);
    let list = |sign: fn() -> Div, items: &[String]| {
        div().flex().flex_col().gap(px(6.)).children(items.iter().map(|text| {
            div().flex().items_start().gap(px(8.)).child(sign().mt(px(3.))).child(div().flex_1().min_w_0().type_body().text_color(t::text()).child(text.clone()))
        }))
    };
    let question = || div().flex_none().child(kit::icon(icons::INFO, 16.).text_color(t::yellow()));
    div().child(
        div()
            .flex()
            .gap(px(16.))
            .child(kit::avatar("", 40.).icon(picture))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .h(px(22.))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(div().flex_none().type_body().font_weight(t::WEIGHT_NAME).text_color(t::strong()).child(name))
                            .child(kit::small(from).cut()),
                    )
                    .child(editable("ticket-description", Part::Description, entity, text))
                    .when(ticket.meeting_id.is_some(),|d|d.child(crate::ui::home::review::evidence::button(entity.clone(),commit_bird_core::review::evidence::Kind::Draft,ticket.title.clone(),0,Some(ticket.clone()))))
                    .when(!ticket.acceptance.is_empty(), |d| {
                        d.child(editable("ticket-acceptance", Part::Acceptance, entity, section("Done when", list(kit::bullet, &ticket.acceptance).into_any_element())).mt(px(12.)))
                    })
                    .when(!ticket.questions.is_empty(), |d| {
                        d.child(editable("ticket-questions", Part::Questions, entity, section("Open questions", list(question, &ticket.questions).into_any_element())).mt(px(12.)))
                    })
                    .when(!ticket.excerpt.trim().is_empty(), |d| d.child(div().mt(px(16.)).child(section("What was said", quote(&ticket.excerpt).into_any_element())))),
            ),
    )
}

/// Words of somebody, with a bar at their left.
fn quote(text: &str) -> Div {
    div()
        .flex()
        .gap(px(12.))
        .child(div().flex_none().w(px(4.)).rounded(px(2.)).bg(t::border()))
        .child(div().flex_1().min_w_0().type_body().text_color(t::help()).child(text.trim().to_string()))
}

/// The same as fields.
fn editor(b: &BoardView, ticket: &Ticket) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(20.))
        .child(kit::text_field(&b.title).label("Title").probe("ticketTitle"))
        .child(kit::text_area(&b.description, 140.).label("Description").probe("ticketDescription"))
        .child(kit::text_area(&b.acceptance, 90.).label("Done when").help("What must be true at the end, one per line."))
        .child(kit::text_area(&b.questions, 70.).label("Open questions").help("One per line."))
        .when(!ticket.excerpt.trim().is_empty(), |d| d.child(kit::labelled("What was said", quote(&ticket.excerpt))))
}

// ---------- the details ----------

/// A name with something wide below it.
fn group(name: &'static str, el: impl IntoElement) -> Div {
    div().flex().flex_col().gap(px(8.)).child(div().type_label().font_weight(t::WEIGHT_NAME).text_color(t::text()).child(name)).child(el)
}

fn details(view: &WorkspaceView, ticket: &Ticket, form: &TicketForm, state: &AppState, cx: &mut Context<WorkspaceView>) -> Div {
    let w = &state.workbench;
    let b = &view.board;
    let store = &view.store;
    let (of_menu, menu_store) = (ticket.clone(), store.clone());
    let status = kit::pick("ticket-status", column_name(ticket.status)).probe("ticketStatus").menu(move |_, _| move_rows(&of_menu, &menu_store));
    let owner = owner_of(ticket, 20.).map(|(picture, name)| kit::side_fact("Owner", div().flex().items_center().gap(px(8.)).child(picture).child(div().cut().text_color(t::text()).child(name))));
    let project = fields::select_value(&b.project, cx);
    let rows = repository_rows(form, &project, w);
    let nothing = if project == NO_PROJECT { "Choose a project to name the repositories this ticket changes." } else { "This project has no repositories yet. Add them in Projects." };
    let repositories = rows.iter().map(|(id, name, about)| {
        // Two of the same name: only the address tells them apart.
        let twin = rows.iter().filter(|(_, other, _)| other == name).count() > 1;
        repository_row(id, name, if twin { about } else { name }, about, form.purposes.get(id).copied(), &cx.entity())
    });
    let place = match ticket.remote.as_ref() {
        Some(remote) => group(
            "On GitHub",
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(kit::icon(icons::GITHUB, 16.).flex_none().text_color(t::muted()))
                .child(div().flex_1().min_w_0().child(div().cut().type_label().text_color(t::text()).child(format!("Issue #{}", remote.number))).child(kit::small(remote.repository.clone()).cut()))
                .child(
                    kit::icon_button("shared-copy", icons::COPY, "Copy the link").line(issue_url(&remote.repository, remote.number)).tip_side(kit::Side::Left).on_click(act(store, WorkbenchAction::CopyIssueLink(ticket.id.clone()))),
                ),
        ),
        None if is_draft(ticket, w) => group(
            "Only on this PC",
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(kit::help("Publish it, so that your team can see it and take it."))
                .child(kit::button("ticket-publish", "Publish to GitHub").full().icon(icons::PUBLISH).disabled(held(state)).probe("ticketPublish").on_click(act(store, WorkbenchAction::OpenPublish { ids: vec![ticket.id.clone()] }))),
        ),
        None => kit::side_fact("Place", div().text_color(t::text()).child("Only on this PC")),
    };
    let meeting = (!ticket.meeting_title.is_empty()).then(|| {
        group(
            "Meeting",
            div()
                .flex()
                .items_start()
                .gap(px(8.))
                .child(kit::icon(icons::SAVED, 16.).flex_none().mt(px(1.)).text_color(t::muted()))
                .child(div().flex_1().min_w_0().type_label().text_color(t::text()).line_clamp(2).text_ellipsis().child(one_line(&ticket.meeting_title))),
        )
    });
    div()
        .flex()
        .flex_col()
        .gap(px(20.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(kit::side_row("Status", status))
                .child(kit::side_row("Project", project_field(&b.project, cx)))
                .child(kit::side_fact("Approval", approval_tag(ticket.approved())))
                .children(owner)
                .children(suggested_owner(ticket).map(|name| kit::side_fact("Suggested owner", div().cut().text_color(t::text()).child(name)))),
        )
        .child(group(
            "Repositories",
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .when(rows.is_empty(), |d| d.child(kit::help(nothing)))
                .children(repositories)
                .when(!rows.is_empty(), |d| d.child(kit::small("Change: its files are edited. Reference: it is only read."))),
        ))
        .child(place)
        .children(meeting)
}

/// The project, chosen like the status. What is chosen is stored with the other changes.
fn project_field(state: &fields::SelectBox, cx: &App) -> kit::Pick {
    let now = state.read(cx);
    let name = now.value.as_ref().and_then(|v| now.options.iter().find(|o| o.value == *v)).map(|o| o.label.clone()).unwrap_or_default();
    let state = state.clone();
    kit::pick("ticket-project", name.clone()).tip(name).probe("ticketProject").menu(move |_, cx| project_rows(&state, cx))
}

fn project_rows(state: &fields::SelectBox, cx: &App) -> Vec<MenuEntry> {
    let now = state.read(cx);
    let row = |(n, option): (usize, &fields::Opt)| {
        let (state, value) = (state.clone(), option.value.clone());
        kit::menu_row(option.label.clone())
            .checked(now.value.as_ref() == Some(&option.value))
            .probe(format!("selectOption{n}"))
            .on_pick(move |_, cx| {
                state.update(cx, |s, cx| {
                    s.set(None, &value, cx);
                    cx.emit(fields::Picked(value.clone()));
                })
            })
            .into()
    };
    now.options.iter().enumerate().map(row).collect()
}

/// What a ticket does with a repository.
fn purpose_name(purpose: Option<RepoPurpose>) -> &'static str {
    match purpose {
        None => "Not used",
        Some(RepoPurpose::Change) => "Change",
        Some(RepoPurpose::Reference) => "Reference",
    }
}

fn purpose_rows(id: &str, now: Option<RepoPurpose>, entity: &Entity<WorkspaceView>) -> Vec<MenuEntry> {
    let row = |purpose: Option<RepoPurpose>| {
        let (entity, id) = (entity.clone(), id.to_string());
        kit::menu_row(purpose_name(purpose))
            .checked(purpose == now)
            .probe(format!("purposeIs{}", purpose.map_or("None".into(), |p| format!("{p:?}"))))
            .on_pick(move |_, cx| {
                entity.update(cx, |v, cx| {
                    if let Some(form) = v.board.form.as_mut() {
                        match purpose {
                            Some(p) => drop(form.purposes.insert(id.clone(), p)),
                            None => drop(form.purposes.remove(&id)),
                        }
                    }
                    cx.notify();
                })
            })
            .into()
    };
    [None, Some(RepoPurpose::Change), Some(RepoPurpose::Reference)].into_iter().map(row).collect()
}

/// One line: what it is called, and what the ticket does with it. The tooltip has the address.
fn repository_row(id: &str, name: &str, shown: &str, about: &str, now: Option<RepoPurpose>, entity: &Entity<WorkspaceView>) -> Div {
    let (entity, repository) = (entity.clone(), id.to_string());
    let choices = move |_: &mut Window, _: &mut App| purpose_rows(&repository, now, &entity);
    let tip = SharedString::from(format!("repo-name-{id}"));
    let words = div().id(tip.clone()).child(div().cut().text_color(t::text()).child(shown.to_string()));
    let words = kit::with_tip(words, tip, kit::Tip::new(name.to_string()).line(about.to_string()).side(kit::Side::Left));
    kit::side_row(words, kit::pick(SharedString::from(format!("repo-purpose-{id}")), purpose_name(now)).probe(format!("purpose{name}")).menu(choices))
}

// ---------- the foot ----------

/// The menu with everything that is not the next step: in the bar, or in the header without one.
fn more_button(view: &WorkspaceView, ticket: &Ticket, step: &Step, state: &AppState) -> kit::IconButton {
    let (ticket, store, step, held) = (ticket.clone(), view.store.clone(), step.clone(), held(state));
    kit::icon_button("ticket-more", icons::MORE, "More").probe("ticketMore").menu(move |_, cx| {
        let w = store.read(cx).state.workbench.clone();
        more(&ticket, &step, &w, held, &store)
    })
}

/// The bar with what is not saved or with the next step. A conflict has none: its two versions, each
/// with a button, are the next step.
fn foot(view: &WorkspaceView, ticket: &Ticket, step: &Step, state: &AppState, dirty: bool, cx: &mut Context<WorkspaceView>) -> Option<Div> {
    let (e_save, e_reset) = (cx.entity(), cx.entity());
    if dirty {
        let text = if ticket.approved() { "Unsaved changes. Saving asks for approval again." } else { "You have unsaved changes." };
        let bar = kit::unsaved_bar(text)
            .child(kit::button("ticket-reset", "Reset").link().probe("ticketReset").on_click(move |_, window, cx| e_reset.update(cx, |v, cx| reset(v, window, cx))))
            .child(kit::button("ticket-save", "Save changes").save().probe("ticketSave").on_click(move |_, _, cx| e_save.update(cx, save)));
        return Some(bar);
    }
    let store = &view.store;
    let (hint, main) = main_button(step, ticket, &state.workbench, store, &cx.entity())?;
    let beside = matches!(step, Step::CreatePull | Step::OpenPull(..) | Step::Review | Step::Move(_)).then(|| kit::button("ticket-code", "Open in Code").raised().on_click(act(store, WorkbenchAction::Code(CodeAction::Choose(ticket.id.clone())))));
    Some(
        kit::composer()
            .child(more_button(view, ticket, step, state))
            .child(kit::help(hint).flex_1().line_clamp(2).text_ellipsis())
            .children(beside)
            .children(main.map(|button| button.probe("ticketNext"))),
    )
}

/// What the next step is for, and its button. `None`: the page itself asks for it.
fn main_button(step: &Step, ticket: &Ticket, w: &WorkbenchState, store: &Entity<Store>, entity: &Entity<WorkspaceView>) -> Option<(String, Option<kit::Button>)> {
    let id = || ticket.id.clone();
    let button = |key: &'static str, label: &str, action: WorkbenchAction| Some(kit::button(key, label.to_string()).primary().on_click(act(store, action)));
    Some(match step {
        Step::Settle => return None,
        Step::Missing(need) => {
            let (need, entity) = (*need, entity.clone());
            let hint = match need {
                Need::Title => "It can be approved when it has a title.",
                Need::Repository => "It can be approved when it has a repository to change.",
            };
            (hint.into(), Some(kit::button("ticket-need", need.button()).primary().on_click(move |_, window, cx| entity.update(cx, |v, cx| lead_to(v, need, window, cx)))))
        }
        Step::ApproveAndOpen => ("A change after the approval asks for it again.".into(), button("ticket-approve-open", "Approve and open in Code", WorkbenchAction::Code(CodeAction::ApproveAndOpen(id())))),
        Step::OpenInCode => {
            let hint = match ticket.status {
                _ if w.code.session_of(&ticket.id).is_some() => "Its work is open in Code.",
                TicketStatus::Todo => "Approved. The work can start.",
                _ => "Its work is not on this PC.",
            };
            (hint.into(), button("ticket-open-code", "Open in Code", WorkbenchAction::Code(CodeAction::Choose(id()))))
        }
        Step::CreatePull => ("The work has commits and no pull request yet.".into(), button("ticket-create-pull", "Create pull request", WorkbenchAction::Pull(PullAction::OpenCreate(id())))),
        Step::OpenPull(repository, number) => {
            let action = PullAction::Open { repository: repository.clone(), number: *number };
            (format!("Pull request #{number} of {} is open.", repository.rsplit('/').next().unwrap_or(repository)), button("ticket-open-pull", "Open pull request", WorkbenchAction::Pull(action)))
        }
        Step::Review => {
            let running = w.pulls.review_run.as_ref().is_some_and(|run| run.ticket == ticket.id);
            let review = button("ticket-review", if running { "Reviewing" } else { "Auto-review" }, WorkbenchAction::Pull(PullAction::StartReview(id()))).map(|b| b.working(running));
            match w.pulls.reviewer.get(&ticket.id) {
                Some(Err(reason)) => (reason.clone(), review.map(|b| b.blocked(Some(reason.clone())))),
                _ => ("Another agent reads the changes before you do.".into(), review),
            }
        }
        Step::Move(status) => {
            let moving = w.pulls.tickets.get(&ticket.id).is_some_and(|p| p.moving);
            let hint = if *status == TicketStatus::Done { "Every pull request is merged." } else { "Every repository has its pull request." };
            (hint.into(), button("ticket-move-on", &format!("Move to {}", column_name(*status)), WorkbenchAction::Pull(PullAction::AcceptDone(id()))).map(|b| b.working(moving)))
        }
        Step::Nothing => ("This ticket is finished.".into(), None),
    })
}

pub(super) fn current_ticket(store: &Entity<Store>, ticket: &Ticket, cx: &mut App) -> bool {
    let state = &store.read(cx).state;
    let w = &state.workbench;
    // The board can still be used during an unrelated meeting request.
    // A synchronization can change status or ownership without a text revision.
    let current = state.page == crate::model::Page::Board && !state.work_locked() && !held(state)
        && w.working.is_none() && w.active_workspace == ticket.workspace
        && w.visible_ticket(&ticket.workspace, &ticket.id) && w.tickets.contains(ticket);
    if !current {
        store.update(cx, |s, cx| s.notify_user("Ticket changed or unavailable. Check the board and try again.", true, cx));
    }
    current
}

pub(super) fn delete_ticket(ticket: &Ticket, store: &Entity<Store>) -> kit::Click {
    let effect = if ticket.is_shared() {
        "The issue stays on GitHub. Commit Bird will stop importing it."
    } else {
        "This cannot be undone."
    };
    let title: String = one_line(&ticket.title).chars().take(90).collect();
    let message = format!("Delete ticket #{}? “{title}”\n{effect}", ticket.number);
    let (store, ticket) = (store.clone(), ticket.clone());
    kit::confirm(message, move |cx| {
        if current_ticket(&store, &ticket, cx) {
            send(&store, WorkbenchAction::DeleteTicket(ticket.id.clone()), cx);
        }
    })
}

/// Everything else that can be done with the ticket.
fn more(ticket: &Ticket, step: &Step, w: &WorkbenchState, held: bool, store: &Entity<Store>) -> Vec<MenuEntry> {
    let send_on = |action: WorkbenchAction| {
        let store = store.clone();
        move |_: &mut Window, cx: &mut App| send(&store, action.clone(), cx)
    };
    let id = || ticket.id.clone();
    let session = w.code.session_of(&ticket.id).is_some();
    let no_session = (!session).then_some("Open the ticket in Code first.");
    let waits = held.then_some("GitHub is still working. Try again in a moment.");
    let mut entries: Vec<MenuEntry> = Vec::new();
    if !ticket.approved() {
        let reason = (!ticket.can_approve()).then_some("It needs a title and a repository to change.");
        entries.push(kit::menu_row("Approve").icon(icons::CHECK).blocked(reason).probe("ticketApprove").on_pick(send_on(WorkbenchAction::ApproveTicket(id()))).into());
    }
    if *step != Step::OpenInCode {
        entries.push(kit::menu_row("Open in Code").icon(icons::CODE).on_pick(send_on(WorkbenchAction::Code(CodeAction::Choose(id())))).into());
    }
    if *step != Step::CreatePull {
        entries.push(kit::menu_row("Create pull request").icon(icons::PULL_REQUEST).blocked(no_session).on_pick(send_on(WorkbenchAction::Pull(PullAction::OpenCreate(id())))).into());
    }
    if let Some((repository, number)) = open_pull(ticket, w).filter(|_| !matches!(step, Step::OpenPull(..))) {
        entries.push(kit::menu_row(format!("Open pull request #{number}")).icon(icons::PULL_REQUEST).on_pick(send_on(WorkbenchAction::Pull(PullAction::Open { repository, number }))).into());
    }
    if *step != Step::Review {
        let reason = no_session.map(str::to_string).or_else(|| w.pulls.reviewer.get(&ticket.id).and_then(|r| r.as_ref().err().cloned()));
        entries.push(kit::menu_row("Auto-review").icon(icons::AGENT).blocked(reason).on_pick(send_on(WorkbenchAction::Pull(PullAction::StartReview(id())))).into());
    }
    if is_draft(ticket, w) {
        entries.push(kit::menu_separator());
        entries.push(kit::menu_row("Publish to GitHub").icon(icons::PUBLISH).blocked(waits).on_pick(send_on(WorkbenchAction::OpenPublish { ids: vec![id()] })).into());
    }
    if ticket.is_shared() {
        let (store, stopped) = (store.clone(), id());
        let stop = Rc::new(kit::confirm("Stop sharing this ticket on this PC? The issue stays on GitHub and is not read in again.", move |cx| send(&store, WorkbenchAction::StopSharing(stopped.clone()), cx)));
        entries.push(kit::menu_separator());
        entries.push(kit::menu_row("Copy the link").icon(icons::COPY).on_pick(send_on(WorkbenchAction::CopyIssueLink(id()))).into());
        entries.push(kit::menu_row("Stop sharing").icon(icons::CLOSE).danger().probe("sharedStop").on_pick(move |window, cx| stop(&ClickEvent::default(), window, cx)).into());
    }
    let delete = delete_ticket(ticket, store);
    if !ticket.is_shared() {
        entries.push(kit::menu_separator());
    }
    entries.push(kit::menu_row("Delete ticket").icon(icons::DELETE).danger().probe("ticketDelete").on_pick(move |window, cx| delete(&ClickEvent::default(), window, cx)).into());
    entries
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
        use commit_bird_core::workbench::Repository;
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
    fn a_ticket_always_has_one_next_step() {
        use crate::workbench::pulls::TicketPulls;
        use commit_bird_core::workbench::pulls::Progress;
        let mut w = crate::shots::shot("S30").0.workbench;
        let ticket = |w: &WorkbenchState, n: u64| w.tickets.iter().find(|t| t.number == n).unwrap().clone();
        // Changed on both sides; nothing to approve yet; a draft; approved; in work; finished.
        assert_eq!(next_step(&ticket(&w, 3), &w), Step::Settle);
        assert_eq!(next_step(&ticket(&w, 8), &w), Step::Missing(Need::Repository));
        assert_eq!(next_step(&ticket(&w, 6), &w), Step::ApproveAndOpen);
        assert_eq!(next_step(&ticket(&w, 5), &w), Step::OpenInCode);
        assert_eq!(next_step(&ticket(&w, 7), &w), Step::OpenInCode);
        assert_eq!(next_step(&ticket(&w, 2), &w), Step::Nothing);
        let mut untitled = ticket(&w, 6);
        untitled.title = "  ".into();
        assert_eq!(next_step(&untitled, &w), Step::Missing(Need::Title));
        // What its pull requests offer goes before everything but a conflict and the approval.
        let offer = TicketPulls { progress: Progress::Review, notes: vec![], offer: Some(TicketStatus::Review), moving: false };
        for n in [5, 6] {
            w.pulls.tickets.insert(format!("t{n}"), offer.clone());
        }
        assert_eq!(next_step(&ticket(&w, 5), &w), Step::Move(TicketStatus::Review));
        assert_eq!(next_step(&ticket(&w, 6), &w), Step::ApproveAndOpen);
    }
}
