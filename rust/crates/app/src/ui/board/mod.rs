//! The Board: four columns of tickets, who has them, the ticket that is open, and the dialog
//! that shares drafts. Ticket texts come from an AI over speech and from GitHub, so they are
//! only ever shown as plain text.
use commit_bird_core::workbench::{Ticket, TicketStatus, WorkspaceKind};
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::controller::{Action, Store};
use crate::github::{Spot, Work};
use crate::model::{AppState, Page};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::fields::{self, Opt, SelectBox};
use crate::ui::kit::{self, Tone, icons};
use crate::ui::probe::probe;
use crate::ui::shared::ago;
use crate::ui::shell::{Frame, Header, body_width, page_header};
use crate::ui::workspace::WorkspaceView;
use crate::workbench::{Filter, WorkbenchAction, WorkbenchState, now_ms, one_line};

mod card;
mod conflict;
mod near;
mod owners;
mod publish;
mod ticket;

pub use card::open_menu_for_still;
pub use ticket::open_ticket;

/// Narrower than this a column is not readable.
const COLUMN_MIN: Pixels = px(208.);
const COLUMN_GAP: Pixels = px(8.);
/// Above the first card of a column, and between two.
const CARDS_SPACING: (Pixels, Pixels) = (px(16.), px(8.));
/// The cards scroll in here even when messages take the room of a small window.
const COLUMNS_MIN: Pixels = px(240.);
const FILTER_ALL: &str = "*";
const NO_PROJECT: &str = "";

pub struct BoardView {
    filter: SelectBox,
    columns_scroll: ScrollHandle,
    /// The cards of each column scroll by themselves.
    cards_scroll: [ScrollHandle; 4],
    heights: near::Heights,
    /// The card that has the keyboard. It is brought into view once, when the keyboard comes to it.
    keyboard_at: Option<String>,
    /// Whether the column with the people shows; `None` until the person chose.
    people: Option<bool>,
    people_scroll: ScrollHandle,
    form: Option<ticket::TicketForm>,
    /// The words of the open ticket are fields now, not text to read.
    editing: bool,
    details_scroll: ScrollHandle,
    title: Entity<InputState>,
    description: Entity<TextareaState>,
    acceptance: Entity<TextareaState>,
    questions: Entity<TextareaState>,
    project: SelectBox,
    /// History: the project of the tickets to create.
    meeting_project: SelectBox,
}

#[derive(Clone)]
pub(crate) struct BoardPosition {
    columns: Point<Pixels>,
    cards: [Point<Pixels>; 4],
    details: Point<Pixels>,
    people: Point<Pixels>,
}

impl BoardView {
    pub(crate) fn position(&self) -> BoardPosition {
        BoardPosition {
            columns: self.columns_scroll.offset(),
            cards: self.cards_scroll.each_ref().map(|s| s.offset()),
            details: self.details_scroll.offset(),
            people: self.people_scroll.offset(),
        }
    }

    pub(crate) fn restore_position(&self, position: &BoardPosition) {
        self.columns_scroll.set_offset(position.columns);
        for (scroll, offset) in self.cards_scroll.iter().zip(position.cards) { scroll.set_offset(offset); }
        self.details_scroll.set_offset(position.details);
        self.people_scroll.set_offset(position.people);
    }

    pub(super) fn selected_ticket(&self) -> Option<String> {
        self.form.as_ref().map(|form| form.id.clone())
    }

    pub fn new(state: &AppState, window: &mut Window, cx: &mut App) -> Self {
        let w = &state.workbench;
        Self {
            filter: fields::new_select(filter_options(w), &filter_value(&w.filter), window, cx),
            columns_scroll: ScrollHandle::new(),
            cards_scroll: std::array::from_fn(|_| ScrollHandle::new()),
            heights: near::Heights::default(),
            keyboard_at: None,
            people: None,
            people_scroll: ScrollHandle::new(),
            form: None,
            editing: false,
            details_scroll: ScrollHandle::new(),
            title: fields::new_input("", "What has to be done", false, window, cx),
            description: fields::new_textarea("", "What it is about, and why", window, cx),
            acceptance: fields::new_textarea("", "One per line", window, cx),
            questions: fields::new_textarea("", "One per line", window, cx),
            project: fields::new_select(project_options(w), NO_PROJECT, window, cx),
            meeting_project: fields::new_select(project_options(w), &w.default_project().unwrap_or_default(), window, cx),
        }
    }

    pub fn subscriptions(&self, window: &mut Window, cx: &mut Context<WorkspaceView>) -> Vec<Subscription> {
        vec![
            cx.subscribe_in(&self.filter, window, |this, select, _: &fields::Picked, _, cx| {
                let filter = match fields::select_value(select, cx).as_str() {
                    FILTER_ALL => Filter::All,
                    NO_PROJECT => Filter::NoProject,
                    id => Filter::Project(id.to_string()),
                };
                if let Filter::Project(id) = &filter {
                    let Some(owner) = this.store.read(cx).state.workbench.all_projects.iter()
                        .find(|p| &p.id == id).map(|p| p.workspace.clone()) else { return };
                    if !super::desktop::select_owner(&this.store, &owner, cx) { return; }
                }
                send(&this.store, WorkbenchAction::SetFilter(filter), cx);
            }),
            // The repositories shown belong to the chosen project.
            cx.subscribe_in(&self.project, window, |_, _, _: &fields::Picked, _, cx| cx.notify()),
            fields::on_enter(&self.title, window, cx, |this, _, cx| ticket::save(this, cx)),
            // The bar with Save changes follows what was typed.
            cx.subscribe_in(&self.title, window, |_, _, event: &InputEvent, _, cx| redraw(event, cx)),
            cx.subscribe_in(&self.description, window, |_, _, event: &InputEvent, _, cx| redraw(event, cx)),
            cx.subscribe_in(&self.acceptance, window, |_, _, event: &InputEvent, _, cx| redraw(event, cx)),
            cx.subscribe_in(&self.questions, window, |_, _, event: &InputEvent, _, cx| redraw(event, cx)),
        ]
    }

    /// The people column of a still, as if its button had been pressed.
    pub fn show_people(&mut self) {
        self.people = Some(true);
    }

    /// Where the columns are, how far they and the cards in them scroll, and the open ticket, for
    /// the off-screen checks.
    pub fn layout(&self, cx: &App, w: &WorkbenchState) -> serde_json::Value {
        let columns: Vec<[f32; 4]> = (0..TicketStatus::ALL.len())
            .filter_map(|i| self.columns_scroll.bounds_for_item(i))
            .map(|b| [b.origin.x, b.origin.y, b.size.width, b.size.height].map(f32::from))
            .collect();
        serde_json::json!({
            "columns": columns,
            "overflow": f32::from(self.columns_scroll.max_offset().x),
            "scrolled": f32::from(-self.columns_scroll.offset().x),
            "cardsScrolled": self.cards_scroll.iter().map(|cards| f32::from(-cards.offset().y)).collect::<Vec<_>>(),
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

// ---------- the choices of the selects ----------

fn filter_value(filter: &Filter) -> String {
    match filter {
        Filter::All => FILTER_ALL.into(),
        Filter::NoProject => NO_PROJECT.into(),
        Filter::Project(id) => id.clone(),
    }
}

fn project_options(w: &WorkbenchState) -> Vec<Opt> {
    let mut options = vec![Opt::new(NO_PROJECT, "No project")];
    options.extend(w.projects.iter().map(|p| Opt::new(p.id.clone(), w.project_label(p))));
    options
}

fn filter_options(w: &WorkbenchState) -> Vec<Opt> {
    let all = if w.workspaces.len() > 1 { format!("All in {}", one_line(&w.active().name)) } else { "All projects".to_string() };
    let mut options = vec![Opt::new(FILTER_ALL, all), Opt::new(NO_PROJECT, "No project")];
    options.extend(w.all_projects.iter().map(|p| Opt::new(p.id.clone(), w.project_label(p))));
    options
}

/// "No project" and the projects of the workspace of the saved meeting that is open (the
/// active workspace without one), and the project chosen by default there.
fn meeting_project_options(v: &WorkspaceView, w: &WorkbenchState) -> (Vec<Opt>, String) {
    let workspace = v.page_state.selected_meeting.as_deref().map(|m| w.meeting_workspace(m)).unwrap_or_else(|| w.active().id);
    let mut options = vec![Opt::new(NO_PROJECT, "No project")];
    options.extend(w.projects_in(&workspace).into_iter().map(|p| Opt::new(p.id.clone(), w.project_label(p))));
    (options, w.default_project_in(&workspace).unwrap_or_default())
}

// ---------- events ----------

/// Follows a change of the stored tickets and projects.
pub fn reload(v: &mut WorkspaceView, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let w = v.store.read(cx).state.workbench.clone();
    fields::set_select(&v.board.filter, Some(filter_options(&w)), &filter_value(&w.filter), window, cx);
    let (options, default) = meeting_project_options(v, &w);
    let chosen = Some(fields::select_value(&v.board.meeting_project, cx)).filter(|c| options.iter().any(|o| o.value.as_ref() == c.as_str())).unwrap_or(default);
    fields::set_select(&v.board.meeting_project, Some(options), &chosen, window, cx);
    ticket::follow(v, &w, window, cx);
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
    if !ticket::is_dirty(&v.board, &w, cx) {
        v.board.form = None;
        let board = &v.board;
        board.cards_scroll.iter().chain([&board.columns_scroll]).for_each(|handle| handle.set_offset(Point::default()));
    }
}

pub(super) fn unsaved(v: &WorkspaceView, cx: &App) -> bool {
    ticket::is_dirty(&v.board, &v.store.read(cx).state.workbench, cx)
}

// ---------- page ----------

fn on_github(w: &WorkbenchState) -> bool {
    w.active().kind != WorkspaceKind::Personal
}

/// A draft that can be shared: it is in a workspace on GitHub and has no issue yet.
fn is_draft(ticket: &Ticket, w: &WorkbenchState) -> bool {
    !ticket.is_shared() && on_github(w)
}

/// Nothing can be sent to GitHub now.
fn held(state: &AppState) -> bool {
    state.focus_active() || state.workbench.github.work.is_some()
}

/// What a column is called on the page.
fn column_name(status: TicketStatus) -> &'static str {
    match status {
        TicketStatus::Todo => "To do",
        TicketStatus::InProgress => "In progress",
        TicketStatus::Review => "Review",
        TicketStatus::Done => "Done",
    }
}

/// The sign of a column, which also says how far a ticket is.
fn column_icon(status: TicketStatus) -> (IconName, Rgba) {
    match status {
        TicketStatus::Todo => (icons::NOT_CHOSEN, t::muted()),
        TicketStatus::InProgress => (icons::CHOSEN, t::brand()),
        TicketStatus::Review => (icons::PULL_REQUEST, t::link_button()),
        TicketStatus::Done => (icons::DONE, t::green_text()),
    }
}

/// What belongs in a column, for one that is empty.
fn column_hint(status: TicketStatus) -> &'static str {
    match status {
        TicketStatus::Todo => "Drafts wait here for your approval.",
        TicketStatus::InProgress => "Approved work that has started.",
        TicketStatus::Review => "Work that is ready to check.",
        TicketStatus::Done => "Finished work.",
    }
}

/// The four columns are always next to each other, equal and in whole pixels. They share the room;
/// with too little of it they keep the width that can be read, and the row scrolls sideways.
fn column_width(room: Pixels) -> Pixels {
    ((room - COLUMN_GAP * 3.) / 4.).floor().max(COLUMN_MIN)
}

fn row_fits(room: Pixels) -> bool {
    column_width(room) * 4. + COLUMN_GAP * 3. <= room
}

/// The frame has no details of a ticket at the right in a narrow window.
fn room_for_details(window: &Window) -> bool {
    window.viewport_size().width >= t::PEOPLE_FROM
}

/// The room for the columns. The frame's own number does not know the people column. At the right
/// they end with the filter above them, so the padding of the page is smaller there.
fn columns_room(people: bool, window: &Window) -> Pixels {
    let beside = window.viewport_size().width - crate::ui::desktop::nav() - crate::ui::desktop::details() - px(2.) - t::PAGE_PAD * 2.;
    (if people { body_width(window).min(beside) } else { body_width(window) }) + t::PAGE_PAD - t::FLOAT
}

/// The people are beside the Board from the start only where all four columns stay in view.
fn people_shown(chosen: Option<bool>, window: &Window) -> bool {
    chosen.unwrap_or_else(|| row_fits(columns_room(true, window)))
}

/// The scroll offset that shows an item with some room around it: the same one while it is in view.
/// All are places before scrolling, along one axis.
fn in_view(offset: Pixels, view: (Pixels, Pixels), item: (Pixels, Pixels), around: Pixels) -> Pixels {
    let (start, end) = (item.0 + offset - around, item.1 + offset + around);
    let moved = if start < view.0 || end - start > view.1 - view.0 {
        offset + view.0 - start
    } else if end > view.1 {
        offset + view.1 - end
    } else {
        offset
    };
    moved.min(px(0.))
}

/// The keyboard came to a card: its column and then the card itself come into view.
fn show_card(board: &BoardView, column: usize, card: usize) {
    let (row, cards) = (&board.columns_scroll, &board.cards_scroll[column]);
    if let Some(item) = row.bounds_for_item(column) {
        let (view, offset) = (row.bounds(), row.offset());
        row.set_offset(point(in_view(offset.x, (view.left(), view.right()), (item.left(), item.right()), t::PAGE_PAD), offset.y));
    }
    if let Some(item) = cards.bounds_for_item(card) {
        let (view, offset) = (cards.bounds(), cards.offset());
        cards.set_offset(point(offset.x, in_view(offset.y, (view.top(), view.bottom()), (item.top(), item.bottom()), px(16.))));
    }
}

/// Board, or the ticket that is open.
pub fn board(view: &mut WorkspaceView, state: &AppState, window: &mut Window, cx: &mut Context<WorkspaceView>) -> Frame {
    let w = &state.workbench;
    publish::dialog(view, state, window, cx);
    if let Some(ticket) = view.board.form.as_ref().and_then(|f| w.tickets.iter().find(|t| t.id == f.id)) {
        return ticket::page(view, ticket, state, window, cx);
    }
    let people = on_github(w) && people_shown(view.board.people, window);
    let header = header(view, state, people, cx);
    let entity = cx.entity();
    let column_of_people = people.then(|| owners::column(view, w, &entity).child(probe("boardOwners")));
    let selection = selection(view, state);
    // From the header to the bar at the foot, without the padding of the page.
    let foot = if selection.is_some() { t::UNSAVED + t::FLOAT } else { px(0.) };
    let height = crate::ui::shell::body_height(window, state) - foot;
    let body = div().min_h(height).flex().flex_col().children(messages(view, state));
    let tickets = TicketStatus::ALL.map(|status| w.column(status));
    if w.tickets.is_empty() || (matches!(w.filter, Filter::Project(_)) && tickets.iter().all(Vec::is_empty)) {
        return Frame::new(header, body.child(empty_board(view, state))).people(column_of_people);
    }
    let room = columns_room(people, window);
    let mut keyboard = None;
    for (at, tickets) in tickets.iter().enumerate() {
        if let Some(n) = tickets.iter().position(|ticket| card::has_keyboard(ticket, window, cx)) {
            keyboard = Some((at, n, tickets[n].id.clone()));
        }
    }
    // Before the cards are built: which ones are in view follows from it.
    match &keyboard {
        Some((at, n, id)) if view.board.keyboard_at.as_ref() != Some(id) => show_card(&view.board, *at, *n),
        _ => {}
    }
    view.board.keyboard_at = keyboard.map(|(.., id)| id);
    let board = &mut view.board;
    board.heights.read((column_width(room), window.scale_factor()), &board.cards_scroll);
    let mut columns = Vec::new();
    for (at, (status, tickets)) in TicketStatus::ALL.into_iter().zip(tickets).enumerate() {
        let in_use: Vec<bool> = tickets.iter().map(|ticket| card::in_use(ticket, window, cx)).collect();
        let shapes = tickets.iter().map(|ticket| card::shape(ticket, w)).collect();
        let scrolled = -view.board.cards_scroll[at].offset().y;
        let rooms = view.board.heights.rooms(at, shapes, &in_use, scrolled, height.max(COLUMNS_MIN), CARDS_SPACING);
        let cards = tickets.iter().zip(rooms).map(|(ticket, room)| match room {
            Some(height) => card::room(ticket, height).into_any_element(),
            None => card::card(ticket, w, &view.store, &entity, window, cx).into_any_element(),
        });
        let cards = cards.collect();
        columns.push(column(status, cards, &view.board.cards_scroll[at]).w(column_width(room)));
    }
    // What whole pixels leave over goes before the last column, so that the row ends where it should.
    let fits = row_fits(room);
    if let Some(last) = columns.pop() {
        columns.push(last.when(fits, |d| d.ml(room - column_width(room) * 4. - COLUMN_GAP * 3.)));
    }
    let scroll = &view.board.columns_scroll;
    let row = div().id("board-columns").size_full().pl(t::PAGE_PAD).pr(t::FLOAT).flex().gap(COLUMN_GAP).overflow_x_scroll().restrict_scroll_to_axis().track_scroll(scroll).children(columns);
    // A row that is longer than the page ends at its edge, and has its bar in the padding below.
    let sideways = (!fits).then(|| div().absolute().top_0().left_0().right_0().bottom(px(-14.)).child(kit::scrollbar_sideways("board-columns".into(), scroll)));
    // Otherwise the columns end with the bar of the person at the left.
    let below = if fits { -t::PAGE_PAD } else { px(0.) };
    let row = div().absolute().top_0().bottom(below).left(-t::PAGE_PAD).right(-t::PAGE_PAD).child(row).children(sideways);
    Frame::new(header, body.child(div().flex_1().min_h(COLUMNS_MIN).relative().child(row))).people(column_of_people).foot(selection)
}

/// Icon, title, where the tickets are, and the tools.
fn header(view: &WorkspaceView, state: &AppState, people: bool, cx: &mut Context<WorkspaceView>) -> Header {
    let w = &state.workbench;
    let mut header = page_header(Page::Board);
    if on_github(w) {
        let read = last_read(w);
        header.line = match w.github.work {
            Some(Work::Board) => "Reading the tickets from GitHub.".into(),
            Some(Work::Write) => "Writing to GitHub.".into(),
            _ => format!("Tickets of {}. {read}.", w.active().name).into(),
        };
        header = header.tool(
            kit::icon_button("board-refresh", icons::REFRESH, "Refresh")
                .line(read)
                .working(w.github.work == Some(Work::Board))
                .disabled(held(state))
                .probe("boardRefresh")
                .on_click(act(&view.store, WorkbenchAction::RefreshBoard)),
        );
        let entity = cx.entity();
        header = header.tool(kit::icon_button("board-people", icons::MEMBERS, if people { "Hide who has what" } else { "Show who has what" }).on(people).probe("boardPeople").on_click(move |_, _, cx| {
            entity.update(cx, |v, cx| {
                v.board.people = Some(!people);
                cx.notify();
            })
        }));
    }
    if let Filter::Project(id) = &w.filter {
        header = header.tool(crate::ui::projects::new_ticket_button(&cx.entity(), id));
    }
    if w.tickets.is_empty() && w.all_projects.is_empty() && !matches!(w.filter, Filter::Project(_)) { header } else { header.tool(div().w(px(200.)).child(kit::select(&view.board.filter).compact().probe("boardFilter"))) }
}

/// When the oldest of the board repositories was read.
fn last_read(w: &WorkbenchState) -> String {
    let oldest = w.projects.iter().filter_map(|p| p.board_repository.as_deref()).filter_map(|b| w.shared.last_read.get(&b.to_lowercase()).copied()).min();
    match oldest {
        Some(at) => format!("Last read {}", ago(now_ms(), at)),
        None => "Not read in this run".into(),
    }
}

/// What is wrong or worth knowing about the shared tickets, above the columns.
fn messages(view: &WorkspaceView, state: &AppState) -> Option<Div> {
    let w = &state.workbench;
    let shared = &w.shared;
    let error = w.github.errors.get(&Spot::Board);
    if !on_github(w) || (error.is_none() && shared.notes.is_empty() && shared.hidden == 0) {
        return None;
    }
    let hidden = (shared.hidden > 0).then(|| {
        let store = view.store.clone();
        let text = if shared.hidden == 1 {
            "1 shared ticket is hidden because your account cannot see its board any more.".to_string()
        } else {
            format!("{} shared tickets are hidden because your account cannot see their board any more.", shared.hidden)
        };
        let remove = kit::confirm("Remove these tickets from this PC? The issues stay on GitHub.", move |cx| send(&store, WorkbenchAction::RemoveHidden, cx));
        kit::banner(Tone::Warn, text).action(kit::button("board-remove-hidden", "Remove them here").raised().on_click(remove))
    });
    Some(
        div()
            .mb(px(16.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .children(error.map(|text| kit::banner(Tone::Bad, text.clone())))
            .children(shared.notes.values().map(|text| kit::banner(Tone::Plain, text.clone())))
            .children(hidden),
    )
}

/// One column from top to bottom, with its heading and count. Its cards scroll below the heading.
fn column(status: TicketStatus, cards: Vec<AnyElement>, scroll: &ScrollHandle) -> Div {
    let (icon, ink) = column_icon(status);
    let count = cards.len();
    let id = SharedString::from(format!("board-cards-{status:?}"));
    // The bar lies in the padding, so that it covers no card.
    let cards = div()
        .flex_1()
        .min_h_0()
        .relative()
        .child(div().id(id.clone()).size_full().px(px(10.)).pt(CARDS_SPACING.0).pb(px(10.)).flex().flex_col().gap(CARDS_SPACING.1).overflow_y_scroll().restrict_scroll_to_axis().track_scroll(scroll).children(cards))
        .child(kit::scrollbar(id.into(), scroll));
    div()
        .flex_none()
        .h_full()
        .flex()
        .flex_col()
        .pt(px(8.))
        .rounded(t::RADIUS_12)
        .bg(t::chrome())
        .child(
            div()
                .flex_none()
                .h(px(24.))
                .px(px(14.))
                .flex()
                .items_center()
                .gap(px(8.))
                .child(kit::icon(icon, 16.).flex_none().text_color(ink))
                .child(div().cut().type_label().font_weight(t::WEIGHT_NAME).text_color(t::strong()).child(column_name(status)))
                .child(div().flex_1())
                .child(kit::count(count).h(px(20.)).min_w(px(22.)).bg(t::wash(ink)).text_color(ink)),
        )
        .child(if count == 0 { kit::small(column_hint(status)).px(px(14.)).pt(px(8.)) } else { cards })
}

/// What to do first, in the middle of the page.
fn empty_board(view: &WorkspaceView, state: &AppState) -> Div {
    let w = &state.workbench;
    let go = |page: Page| {
        let store = view.store.clone();
        move |_: &ClickEvent, _: &mut Window, cx: &mut App| Store::dispatch(&store, Action::OpenPage(page), cx)
    };
    if let Filter::Project(id) = &w.filter && let Some(project) = w.project(id)
        && let Some(launch) = crate::ui::projects::board_launcher(view, project, w)
    {
        let meetings = kit::button("board-open-history", "Saved meetings").icon(icons::SAVED).raised().on_click(go(Page::History));
        return kit::empty_page(icons::BOARD, format!("{} board", one_line(&project.name)),
            "Start coding without a ticket. To track work here, choose New ticket or draft tickets from a saved meeting.", vec![launch, meetings]);
    }
    let (text, second) = if on_github(w) {
        (
            "Choose Create tickets in a saved meeting, or refresh to see tickets shared on GitHub.",
            kit::button("board-empty-refresh", "Refresh").icon(icons::REFRESH).working(w.github.work == Some(Work::Board)).disabled(held(state)).on_click(act(&view.store, WorkbenchAction::RefreshBoard)),
        )
    } else {
        (
            "Open Projects to start coding or create a ticket. You can also draft tickets from a saved meeting.",
            kit::button("board-open-projects", "Open Projects").icon(icons::PROJECTS).on_click(go(Page::Projects)),
        )
    };
    let open = kit::button("board-open-history", "Saved meetings").icon(icons::SAVED).primary().on_click(go(Page::History));
    if let Filter::Project(id) = &w.filter && let Some(project) = w.project(id) {
        return kit::empty_page(icons::BOARD, format!("{} board", one_line(&project.name)),
            "Use New ticket to track work here, or draft tickets from a saved meeting.", vec![open, second]);
    }
    kit::empty_page(icons::BOARD, "No tickets yet", text, vec![open, second])
}

/// The bar at the foot while drafts are selected: what Publish would take.
fn selection(view: &WorkspaceView, state: &AppState) -> Option<Div> {
    let ids: Vec<String> = state.workbench.shared.selected.iter().cloned().collect();
    if ids.is_empty() {
        return None;
    }
    let (store, clear) = (view.store.clone(), ids.clone());
    let text = if ids.len() == 1 { "1 ticket selected".to_string() } else { format!("{} tickets selected", ids.len()) };
    Some(
        kit::unsaved_bar(text)
            .child(kit::button("board-clear-selection", "Clear").link().on_click(move |_, _, cx| clear.iter().for_each(|id| send(&store, WorkbenchAction::ToggleSelect(id.clone()), cx))))
            .child(
                kit::button("board-publish", "Publish to GitHub")
                    .primary()
                    .icon(icons::PUBLISH)
                    .disabled(held(state) || state.workbench.shared.publish.is_some())
                    .probe("boardPublish")
                    .on_click(act(&view.store, WorkbenchAction::OpenPublish { ids })),
            ),
    )
}

#[cfg(test)]
mod tests {
    // GPUI has a `test` attribute of its own.
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn four_columns_share_the_room_and_never_get_too_narrow() {
        let at = |room: f32| (f32::from(column_width(px(room))), row_fits(px(room)));
        // 1280 wide, alone and with the people; 1920; the narrowest window; the first that fits.
        assert_eq!(at(929.), (226., true));
        assert_eq!(at(664.), (208., false));
        assert_eq!(at(1108.), (271., true));
        assert_eq!(at(589.), (208., false));
        assert_eq!((at(856.), at(855.)), ((208., true), (208., false)));
    }

    #[test]
    fn what_has_the_keyboard_comes_into_view_and_else_nothing_moves() {
        let at = |offset: f32, item: (f32, f32)| f32::from(in_view(px(offset), (px(100.), px(500.)), (px(item.0), px(item.1)), px(16.)));
        assert_eq!(at(0., (120., 300.)), 0.);
        // Below, above, the first one at the very start, and one that is longer than the view.
        assert_eq!(at(0., (600., 700.)), -216.);
        assert_eq!(at(-400., (300., 400.)), -184.);
        assert_eq!(at(-400., (108., 208.)), 0.);
        assert_eq!(at(0., (600., 1200.)), -484.);
    }

    #[test]
    fn ticket_texts_are_never_rendered_as_markdown_or_links() {
        let sources = [
            include_str!("mod.rs"),
            include_str!("card.rs"),
            include_str!("conflict.rs"),
            include_str!("near.rs"),
            include_str!("owners.rs"),
            include_str!("publish.rs"),
            include_str!("ticket.rs"),
        ];
        for source in sources {
            let code = source.split("#[cfg(test)]").next().unwrap();
            for needle in ["markdown", "open_url", "href", "Link::", "Command::"] {
                assert!(!code.contains(needle), "{needle}");
            }
        }
    }
}
