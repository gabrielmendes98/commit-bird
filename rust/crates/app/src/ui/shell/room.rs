//! The voice rooms around the pages: one row for each project in the sidebar, with the people of the
//! room this PC is in, and the panel of the call at the foot.
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::act;
use crate::controller::{Action, Store};
use crate::model::{AppState, Page};
use crate::rooms::{Member, RoomAction, RoomForm, RoomStatus, RoomView};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::home::room::{action, open};
use crate::ui::kit::{self, Side, Status, Tip, icons};
use crate::ui::probe::probe;
use crate::ui::workspace::WorkspaceView;
use crate::workbench::{one_line, quoted};

const CALL: Pixels = px(57.);
const TOOLS: Pixels = px(40.);

// ---------- sidebar ----------

/// "Rooms" of the workspace. Nothing without the program for the calls: Settings says why.
pub(super) fn rows(view: &WorkspaceView, state: &AppState) -> Vec<AnyElement> {
    let w = &state.workbench;
    if !w.room.helper {
        return vec![];
    }
    let call = w.room.active();
    let entity = view.view.clone();
    let pass = kit::icon_button("room-pass", icons::ADD, "Join with a pass").line("A guest pass of another team.").size(20., 16.).probe("roomJoinPass").on_click(move |_, window, cx| open(&entity, RoomForm::Pass, window, cx));
    let mut rows = vec![kit::category("Rooms").child(pass).into_any_element()];
    // A room of another workspace, or one that a pass opened.
    if let Some(call) = call.filter(|call| !w.projects.iter().any(|p| Some(&p.id) == call.project.as_ref())) {
        rows.push(kit::row("room-elsewhere", call.title.clone()).icon(icons::ROOM).trailing(kit::status_dot(Status::Live, 10., t::chrome())).tip(Tip::new(call.title.clone()).line("You are in this room.").side(Side::Right)).probe("roomElsewhere").into_any_element());
        rows.extend(people(call));
    }
    if w.projects.is_empty() && call.is_none() {
        rows.push(div().flex_none().px(px(8.)).py(px(4.)).type_small().text_color(t::muted()).child("Every project has a room. Add one in Projects.").into_any_element());
    }
    for (n, project) in w.projects.iter().enumerate() {
        let inside = call.filter(|call| call.project.as_ref() == Some(&project.id));
        let name = one_line(&project.name);
        let says = match (inside, &project.board_repository) {
            (Some(_), _) => "You are in this room.",
            (None, Some(_)) => "Join the voice room of this project.",
            // Nothing else is the same on two PCs.
            (None, None) => "Choose its board repository in Projects, so that your team gets the same room. Until then only guests can join you.",
        };
        let (entity, of) = (view.view.clone(), project.id.clone());
        let guest = kit::icon_button(SharedString::from(format!("room-guest-{}", project.id)), icons::INVITE, "Copy a guest pass").size(24., 16.).probe(format!("roomPass{n}")).on_click(move |_, window, cx| open(&entity, RoomForm::Guest(of.clone()), window, cx));
        let (store, join) = (view.store.clone(), action(RoomAction::Join(project.id.clone())));
        rows.push(
            kit::row(SharedString::from(format!("room-{}", project.id)), name.clone())
                .icon(icons::ROOM)
                .when(inside.is_some(), |row| row.trailing(kit::status_dot(Status::Live, 10., t::chrome())))
                .tools(guest)
                .tip(Tip::new(name).line(says).side(Side::Right))
                .probe(format!("room{n}"))
                .on_press(move |_, cx| Store::dispatch(&store, join.clone(), cx))
                .into_any_element(),
        );
        rows.extend(inside.into_iter().flat_map(people));
    }
    rows
}

fn people(call: &RoomView) -> impl Iterator<Item = AnyElement> {
    call.people.iter().enumerate().map(|(n, member)| person(n, member).into_any_element())
}

/// A person of the room, under its row. The ring is there while they speak.
fn person(n: usize, member: &Member) -> impl IntoElement {
    let speaks = member.speaking && !member.muted;
    let picture = kit::avatar(member.name.clone(), 24.);
    let picture = if member.is_login() { picture.github() } else { picture };
    let says = match member {
        Member { unreadable: true, .. } => "Their passphrase is another one, so nobody hears them here.",
        Member { muted: true, .. } => "The microphone is off.",
        _ if speaks => "Is speaking.",
        _ => "In the room.",
    };
    let id = SharedString::from(format!("room-person-{n}"));
    let row = div()
        .id(id.clone())
        .relative()
        .flex_none()
        .w_full()
        .h(t::ROW)
        .pl(px(32.))
        .pr(px(8.))
        .flex()
        .items_center()
        .gap(px(6.))
        .child(div().flex_none().rounded_full().border_2().border_color(if speaks { t::green() } else { t::chrome() }).child(picture))
        .child(div().flex_1().min_w_0().cut().type_label().text_color(if speaks { t::strong() } else { t::help() }).child(member.name.clone()))
        .when(member.unreadable, |d| d.child(kit::icon(icons::WARNING, 16.).flex_none().text_color(t::yellow())))
        .when(member.muted, |d| d.child(kit::icon(icons::MIC_OFF, 16.).flex_none().text_color(t::muted())))
        .child(probe(format!("roomPerson{n}")));
    kit::with_tip(row, id, Tip::new(member.name.clone()).line(says).side(Side::Right))
}

// ---------- foot ----------

fn has_tools(call: &RoomView) -> bool {
    !call.over() || call.notes.is_some()
}

/// How high the panel is.
pub(super) fn height(state: &AppState) -> Pixels {
    state.workbench.room.call.as_ref().map_or(px(0.), |call| if has_tools(call) { CALL + TOOLS } else { CALL })
}

/// The call: where, in which state, who takes the notes, and how to leave.
pub(super) fn panel(view: &WorkspaceView, state: &AppState) -> Option<Div> {
    let call = state.workbench.room.call.as_ref()?;
    let press = |what: RoomAction| act(view, action(what));
    let (color, sign) = match call.status {
        RoomStatus::In => (t::green_text(), icons::ROOM),
        RoomStatus::Joining | RoomStatus::Reconnecting => (t::yellow(), icons::ROOM),
        RoomStatus::Over(_) => (t::help(), icons::END),
    };
    let (word, line) = if call.over() { (call.title.clone(), call.words().to_string()) } else { (call.words().to_string(), call.trouble.clone().unwrap_or_else(|| call.host.clone().unwrap_or_else(|| call.title.clone()))) };
    let safety = match (call.over(), call.encrypted) {
        (true, _) => call.words().to_string(),
        (false, true) => "What is said is encrypted with the passphrase. The room server cannot hear it.".into(),
        (false, false) => "The room server could hear what is said. A passphrase in Settings, Rooms prevents that.".into(),
    };
    let store = view.store.clone();
    // A pass chose the title of its room, so the server is there too.
    let safety = call.host.as_ref().map_or(safety.clone(), |host| format!("On the server {host}. {safety}"));
    let words = kit::with_tip(div().id("room-open"), "room-open", Tip::new(call.trouble.clone().unwrap_or_else(|| quoted(&call.title))).line(safety))
        .relative()
        .flex_1()
        .min_w_0()
        .px(px(8.))
        .py(px(4.))
        .flex()
        .items_center()
        .gap(px(8.))
        .rounded(t::RADIUS_8)
        .cursor_pointer()
        .tab_index(0)
        .focus_visible(|s| s.bg(t::selected()))
        .hover(|s| s.bg(t::hover()))
        .active(|s| s.bg(t::hover_strong()))
        // Where the words of the room are.
        .on_click(move |_, _, cx| Store::dispatch(&store, Action::OpenPage(Page::Transcript), cx))
        .child(div().size(px(32.)).flex_none().flex().items_center().justify_center().rounded_full().bg(if call.status == RoomStatus::In { t::tag(t::green()) } else { t::secondary_raised() }).child(kit::icon(sign, 16.).text_color(color)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(div().cut().type_label().font_weight(t::WEIGHT_NAME).text_color(if call.over() { t::strong() } else { color }).child(word))
                .child(div().cut().type_small().text_color(if call.trouble.is_some() { t::yellow() } else { t::help() }).child(line)),
        )
        .child(probe("roomPanel"));
    let ends: Vec<kit::IconButton> = if call.over() {
        let saving = call.notes.is_some();
        vec![
            kit::icon_button("room-rejoin", icons::REFRESH, "Join again").disabled(saving).probe("roomRejoin").on_click(press(RoomAction::Rejoin)),
            kit::icon_button("room-dismiss", icons::CLOSE, "Dismiss").disabled(saving).probe("roomDismiss").on_click(press(RoomAction::Dismiss)),
        ]
    } else {
        vec![kit::icon_button("room-leave", icons::END, "Leave the room").danger().probe("roomLeave").on_click(press(RoomAction::Leave))]
    };
    let top = div().w_full().h(px(56.)).pl(px(3.)).pr(px(7.)).flex().items_center().gap(px(4.)).child(words).children(ends);
    Some(div().flex_none().w_full().h(height(state)).border_b_1().border_color(t::divider()).child(top).when(has_tools(call), |d| d.child(tools(view, call))))
}

fn tools(view: &WorkspaceView, call: &RoomView) -> Div {
    let press = |what: RoomAction| act(view, action(what));
    let (mic, mic_word) = if call.muted { (icons::MIC_OFF, "Unmute") } else { (icons::MIC, "Mute") };
    let (ears, ears_word) = if call.deafened { (icons::LISTEN_OFF, "Hear the room again") } else { (icons::LISTEN, "Deafen") };
    let mine = call.notes.as_ref().is_some_and(|n| n.mine && !n.ending);
    let entity = view.view.clone();
    let notes = match call.notes_words() {
        Some(words) => div()
            .relative()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(kit::icon(icons::RECORD, 16.).flex_none().text_color(t::red_text()))
            .child(div().flex_1().min_w_0().cut().type_small().text_color(t::strong()).child(words))
            .child(probe("roomNotes")),
        None if call.guest() => div().flex_1().min_w_0().flex().justify_end().child(kit::small("Notes are off").cut()),
        None => div().flex_1().min_w_0().flex().justify_end().child(kit::button("room-notes", "Take notes").quiet().icon(icons::FILE_NOTES).disabled(call.status != RoomStatus::In).probe("roomTakeNotes").on_click(move |_, window, cx| open(&entity, RoomForm::Notes, window, cx))),
    };
    div()
        .w_full()
        .h(TOOLS)
        .pl(px(11.))
        .pr(px(7.))
        .pb(px(8.))
        .flex()
        .items_center()
        .gap(px(4.))
        .when(!call.over(), |d| {
            d.child(kit::icon_button("room-mute", mic, mic_word).on(call.muted).probe("roomMute").on_click(press(RoomAction::Mute)))
                .child(kit::icon_button("room-deafen", ears, ears_word).on(call.deafened).line("It changes only what you hear.").probe("roomDeafen").on_click(press(RoomAction::Deafen)))
        })
        .child(notes)
        .when(mine, |d| d.child(kit::icon_button("room-stop-notes", icons::STOP, "Stop the notes").line("The meeting is saved on this PC.").danger().probe("roomStopNotes").on_click(press(RoomAction::StopNotes))))
}
