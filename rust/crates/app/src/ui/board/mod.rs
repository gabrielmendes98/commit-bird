//! The Board: four columns of tickets, who has them, the ticket that is open, and the dialog
//! that shares drafts. Ticket texts come from an AI over speech and from GitHub, so they are
//! only ever shown as plain text.
use copilot_core::workbench::{Ticket, TicketStatus, WorkspaceKind};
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
use crate::ui::shared::ago;
use crate::ui::shell::{Frame, Header, body_width, page_header};
use crate::ui::workspace::WorkspaceView;
use crate::workbench::{Filter, WorkbenchAction, WorkbenchState, now_ms, one_line};

mod card;
mod conflict;
mod meeting;
mod owners;
mod publish;
mod ticket;

pub use meeting::{create_tickets_row, tickets_line};
pub use ticket::open_ticket;

/// Narrower than this a column is not readable.
const COLUMN_MIN: Pixels = px(190.);
const FILTER_ALL: &str = "*";
const NO_PROJECT: &str = "";

pub struct BoardView {
    filter: SelectBox,
    columns_scroll: ScrollHandle,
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

impl BoardView {
    pub fn new(state: &AppState, window: &mut Window, cx: &mut App) -> Self {
        let w = &state.workbench;
        Self {
            filter: fields::new_select(filter_options(w), &filter_value(&w.filter), window, cx),
            columns_scroll: ScrollHandle::new(),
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
    }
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
        TicketStatus::InProgress => (icons::CHOSEN, t::yellow()),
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

/// How the columns lie on the page.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Grid {
    /// How many of them are next to each other.
    across: usize,
    gap: Pixels,
    /// The width of one, in whole pixels, so that all are equal.
    column: Pixels,
}

/// Four next to each other while they can be read. With less room the finished work goes below
/// the other three, and then the columns lie two and two: they wrap like the cards of a forum,
/// and nothing ever scrolls sideways.
fn grid(width: Pixels) -> Grid {
    let fit = |across: usize, gap: f32| Grid { across, gap: px(gap), column: ((width - px(gap) * (across - 1) as f32) / across as f32).floor() };
    [(4, 8.), (4, 4.), (3, 8.), (3, 4.)].into_iter().map(|(across, gap)| fit(across, gap)).find(|g| g.column >= COLUMN_MIN).unwrap_or(fit(2, 8.))
}

/// The frame has no people column in a narrow window, whatever was chosen.
fn room_for_people(window: &Window) -> bool {
    window.viewport_size().width >= t::PEOPLE_FROM
}

/// The room for the columns. The frame's own number does not know the people column.
fn columns_width(people: bool, window: &Window) -> Pixels {
    let beside = window.viewport_size().width - t::RAIL - t::SIDEBAR - t::PEOPLE - px(2.) - t::PAGE_PAD * 2.;
    if people { body_width(window).min(beside) } else { body_width(window) }
}

/// Board, or the ticket that is open.
pub fn board(view: &mut WorkspaceView, state: &AppState, window: &mut Window, cx: &mut Context<WorkspaceView>) -> Frame {
    let w = &state.workbench;
    publish::dialog(view, state, window, cx);
    if let Some(ticket) = view.board.form.as_ref().and_then(|f| w.tickets.iter().find(|t| t.id == f.id)) {
        return ticket::page(view, ticket, state, window, cx);
    }
    let people = on_github(w) && room_for_people(window) && view.board.people.unwrap_or(true);
    let header = header(view, state, people, window, cx);
    let entity = cx.entity();
    let column_of_people = people.then(|| owners::column(view, w, &entity));
    if w.tickets.is_empty() {
        let height = window.viewport_size().height - t::TITLE_BAR - t::HEADER - px(48.);
        let body = div().min_h(height).flex().flex_col().children(messages(view, state)).child(empty_board(view, state));
        return Frame::new(header, body).people(column_of_people);
    }
    let grid = grid(columns_width(people, window));
    let mut columns = Vec::new();
    for status in TicketStatus::ALL {
        // Below the others, and as wide as all of them: its cards lie next to each other.
        let wide = grid.across == 3 && status == TicketStatus::Done;
        let cards = w.column(status).into_iter().map(|ticket| card::card(ticket, w, &view.store, &entity, window, cx).when(wide, |d| d.w(grid.column - px(16.)))).collect();
        columns.push(column(status, cards, wide, grid));
    }
    let body = div().children(messages(view, state)).child(
        div().id("board-columns").flex().flex_wrap().gap(grid.gap).overflow_x_scroll().restrict_scroll_to_axis().track_scroll(&view.board.columns_scroll).children(columns),
    );
    Frame::new(header, body).people(column_of_people).foot(selection(view, state))
}

/// Icon, title, where the tickets are, and the tools.
fn header(view: &WorkspaceView, state: &AppState, people: bool, window: &Window, cx: &mut Context<WorkspaceView>) -> Header {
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
        if room_for_people(window) {
            let entity = cx.entity();
            header = header.tool(kit::icon_button("board-people", icons::MEMBERS, if people { "Hide who has what" } else { "Show who has what" }).on(people).probe("boardPeople").on_click(move |_, _, cx| {
                entity.update(cx, |v, cx| {
                    v.board.people = Some(!people);
                    cx.notify();
                })
            }));
        }
    }
    if w.tickets.is_empty() { header } else { header.tool(div().w(px(200.)).child(kit::select(&view.board.filter).compact().probe("boardFilter"))) }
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

/// One column, with its heading and count. A wide one has its cards next to each other, in line
/// with the ones above.
fn column(status: TicketStatus, cards: Vec<Stateful<Div>>, wide: bool, grid: Grid) -> Div {
    let (icon, ink) = column_icon(status);
    let count = cards.len();
    let cards = div().flex().gap(px(8.)).map(|d| if wide { d.flex_wrap().gap_x(px(16.) + grid.gap) } else { d.flex_col() }).children(cards);
    div()
        .flex_none()
        .map(|d| if wide { d.w(grid.column * 3. + grid.gap * 2.) } else { d.w(grid.column) })
        .when(grid.across == 4, |d| d.min_h(px(320.)))
        .flex()
        .flex_col()
        .gap(px(8.))
        .p(px(8.))
        .rounded(t::RADIUS_12)
        .bg(t::chrome())
        .child(
            div()
                .h(px(24.))
                .px(px(4.))
                .flex()
                .items_center()
                .gap(px(8.))
                .child(kit::icon(icon, 16.).flex_none().text_color(ink))
                .child(div().cut().type_label().font_weight(t::WEIGHT_NAME).text_color(t::strong()).child(column_name(status)))
                .child(kit::small(count.to_string())),
        )
        .child(if count == 0 { kit::small(column_hint(status)).px(px(4.)).pb(px(8.)) } else { cards })
}

/// What to do first, in the middle of the page.
fn empty_board(view: &WorkspaceView, state: &AppState) -> Div {
    let w = &state.workbench;
    let go = |page: Page| {
        let store = view.store.clone();
        move |_: &ClickEvent, _: &mut Window, cx: &mut App| Store::dispatch(&store, Action::OpenPage(page), cx)
    };
    let (text, second) = if on_github(w) {
        (
            "Draft tickets from a saved meeting with Create tickets, or refresh to read what your team shared on GitHub.",
            kit::button("board-empty-refresh", "Refresh").working(w.github.work == Some(Work::Board)).disabled(held(state)).on_click(act(&view.store, WorkbenchAction::RefreshBoard)),
        )
    } else {
        (
            "Open a saved meeting and choose Create tickets. The drafts wait here until you approve them.",
            kit::button("board-open-projects", "Open Projects").on_click(go(Page::Projects)),
        )
    };
    div()
        .flex_1()
        .pb(px(40.))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .child(div().mb(px(16.)).size(px(64.)).rounded_full().bg(t::hover()).flex().items_center().justify_center().child(kit::icon(icons::BOARD, 32.).text_color(t::help())))
        .child(div().type_display().text_color(t::strong()).text_center().child("No tickets yet"))
        .child(div().mt(px(8.)).max_w(px(440.)).type_body().text_color(t::help()).text_center().child(text))
        .child(div().mt(px(20.)).flex().gap(px(16.)).child(second.large()).child(kit::button("board-open-history", "Open Saved meetings").primary().large().on_click(go(Page::History))))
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
    fn the_columns_wrap_before_they_get_too_narrow() {
        let at = |width: f32| {
            let g = grid(px(width));
            (g.across, f32::from(g.gap), f32::from(g.column))
        };
        // 1280 wide, alone and with the people column; 1920; the narrowest window; 1100 with people.
        assert_eq!(at(921.), (4, 8., 224.));
        assert_eq!(at(656.), (3, 8., 213.));
        assert_eq!(at(1100.), (4, 8., 269.));
        assert_eq!(at(581.), (3, 4., 191.));
        assert_eq!(at(476.), (2, 8., 234.));
        for width in 400..1200 {
            let g = grid(px(width as f32));
            assert!(g.column >= COLUMN_MIN && g.column * g.across as f32 + g.gap * (g.across - 1) as f32 <= px(width as f32), "{width}: {g:?}");
        }
    }

    #[test]
    fn ticket_texts_are_never_rendered_as_markdown_or_links() {
        let sources = [
            include_str!("mod.rs"),
            include_str!("card.rs"),
            include_str!("conflict.rs"),
            include_str!("meeting.rs"),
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
