//! The dialogs of the voice rooms: the notes, a pass for a guest, joining with a pass, and what is
//! missing before the first room.
use commit_bird_core::workbench::keys::Secret;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::agents;
use crate::controller::{Action, Store};
use crate::model::{AppState, Page};
use crate::rooms::{HEADPHONES, Offer, RoomAction, RoomForm};
use crate::ui::fields::{self, Opt, SelectBox};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::kit::{self, Tone};
use crate::ui::probe::probe;
use crate::ui::workspace::WorkspaceView;
use crate::workbench::{WorkbenchAction, one_line, quoted};

const NO_PROJECT: &str = "";
const PEOPLE_KNOW: &str = "The people in this room know that it is being transcribed";

/// What is typed into the dialogs. They start empty every time.
pub struct RoomFields {
    guest: Entity<InputState>,
    pass: Entity<InputState>,
    project: SelectBox,
    consent: bool,
}

impl RoomFields {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            guest: fields::new_input("", "Sam from Acme", false, window, cx),
            pass: fields::new_input("", "commit-bird-pass-…", true, window, cx),
            project: fields::new_select(vec![], "", window, cx),
            consent: false,
        }
    }

    pub fn subscriptions(&self, window: &mut Window, cx: &mut Context<WorkspaceView>) -> Vec<Subscription> {
        vec![
            fields::on_enter(&self.guest, window, cx, |this, _, cx| submit(this, cx)),
            // Enter does not join with a pass: where it leads has to be read first.
            cx.subscribe(&self.pass, |this, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = Secret(fields::input_value(&input, cx));
                    Store::dispatch(&this.store, action(RoomAction::ReadPass(text)), cx);
                }
            }),
        ]
    }
}

pub fn action(action: RoomAction) -> Action {
    Action::Workbench(WorkbenchAction::Room(action))
}

pub fn open(view: &WeakEntity<WorkspaceView>, form: RoomForm, window: &mut Window, cx: &mut App) {
    let _ = view.update(cx, |v, cx| {
        let w = &v.store.read(cx).state.workbench;
        let workspace = w.room.call.as_ref().and_then(|call| call.workspace.clone()).unwrap_or_else(|| w.active().id);
        let mut projects = vec![Opt::new(NO_PROJECT, "No tickets")];
        projects.extend(w.projects_in(&workspace).into_iter().map(|p| Opt::new(p.id.clone(), one_line(&p.name))));
        let chosen = w.auto_project_in(&workspace).map(|p| p.id.clone()).unwrap_or_default();
        // A pass is made with the key of the room server.
        let form = if matches!(form, RoomForm::Guest(_)) && !w.has_room_server() { RoomForm::Setup } else { form };
        let typed = &mut v.page_state.room;
        typed.consent = false;
        typed.guest.update(cx, |i, cx| i.set_value("", window, cx));
        typed.pass.update(cx, |i, cx| i.set_value("", window, cx));
        fields::set_select(&typed.project, Some(projects), &chosen, window, cx);
        Store::dispatch(&v.store, action(RoomAction::OpenForm(form)), cx);
    });
}

/// The main button of the dialog that is open, and Enter in its field.
fn submit(v: &mut WorkspaceView, cx: &mut Context<WorkspaceView>) {
    let typed = &v.page_state.room;
    let what = match v.store.read(cx).state.workbench.room.form.clone() {
        None => return,
        Some(RoomForm::Setup) => {
            Store::dispatch(&v.store, action(RoomAction::CloseForm), cx);
            Store::dispatch(&v.store, Action::OpenPage(Page::Settings), cx);
            return v.show_section(crate::ui::settings::Section::Rooms, cx);
        }
        Some(RoomForm::Notes) => RoomAction::StartNotes { consent: typed.consent, project: Some(fields::select_value(&typed.project, cx)).filter(|id| id != NO_PROJECT) },
        Some(RoomForm::Guest(project)) => RoomAction::CopyPass { project, guest: fields::input_value(&typed.guest, cx) },
        Some(RoomForm::Pass) => RoomAction::JoinPass,
    };
    Store::dispatch(&v.store, action(what), cx);
}

/// Stands for the state of the app: call it in every frame, whatever page is open.
pub fn dialog(state: &AppState, window: &mut Window, cx: &mut Context<WorkspaceView>) {
    let key = match &state.workbench.room.form {
        None => return,
        Some(RoomForm::Setup) => "room-setup",
        Some(RoomForm::Notes) => "room-notes",
        Some(RoomForm::Guest(_)) => "room-guest",
        Some(RoomForm::Pass) => "room-pass",
    };
    let entity = cx.entity();
    kit::dialog_when(true, key, window, cx, move |_, cx| build(&entity, cx));
}

fn build(entity: &Entity<WorkspaceView>, cx: &mut App) -> kit::Dialog {
    let view = entity.read(cx);
    let w = &view.store.read(cx).state.workbench;
    let (typed, room) = (&view.page_state.room, &w.room);
    let body = || div().flex().flex_col().gap(px(16.)).when_some(room.problem.clone(), |d, problem| d.child(kit::banner(Tone::Bad, problem)));
    let press = |id: &'static str, label: &'static str, ready: bool| {
        let entity = entity.clone();
        kit::button(id, label).primary().disabled(!ready).probe("roomDo").on_click(move |_, _, cx| entity.update(cx, submit))
    };
    let filled = |input| !fields::input_value(input, cx).trim().is_empty();
    let dialog = match room.form.as_ref().unwrap_or(&RoomForm::Setup) {
        RoomForm::Setup => kit::dialog("Set up rooms first")
            .body(body().child(kit::banner(Tone::Info, "Rooms run on a LiveKit server of your team: a project at LiveKit Cloud, or a server that you run. This app has none of its own. Add its address and its key first.")))
            .action(press("room-settings", "Open settings", true)),
        RoomForm::Notes => {
            let consent = entity.clone();
            kit::dialog("Take notes in this room")
                .body(
                    body()
                        .child(kit::help("Your app turns what everybody in the room says into text, with your transcription key. All of them see the words, and that the notes are on, by you. When you stop, the meeting is saved on this PC."))
                        .when(typed.project.read(cx).options.len() > 1, |d| d.child(kit::select(&typed.project).label("When the notes end, create tickets for").probe("roomProject")))
                        .child(div().flex().flex_col().gap(px(8.)).child(kit::help(agents::CONSENT)).child(kit::checkbox("room-consent", typed.consent, PEOPLE_KNOW).probe("roomConsent").on_change(move |on, _, cx| {
                            consent.update(cx, |v, cx| {
                                v.page_state.room.consent = on;
                                cx.notify();
                            })
                        }))),
                )
                .action(press("room-start-notes", "Take notes", typed.consent))
        }
        RoomForm::Guest(project) => {
            let name = w.all_projects.iter().find(|p| &p.id == project).map(|p| quoted(&p.name)).unwrap_or_default();
            let inside = if room.has_passphrase { " Your passphrase is in it, so the guest can hear and be heard." } else { "" };
            kit::dialog("Copy a guest pass")
                .sentence(format!("For somebody who is not in your team and has this app. It opens only the room of {name}, for 1 hour."))
                .body(
                    body()
                        .child(kit::text_field(&typed.guest).label("Name of the guest").help("The others see it in the room, after the word Guest.").probe("roomGuest"))
                        .child(kit::banner(Tone::Warn, format!("A pass is a secret: whoever has it can join as this guest. Send it only to them, not into a public chat.{inside}"))),
                )
                .focus_first(typed.guest.read(cx).focus_handle(cx))
                .action(press("room-copy-pass", "Copy the pass", filled(&typed.guest)))
        }
        RoomForm::Pass => kit::dialog("Join with a pass")
            .body(
                body()
                    .child(kit::text_field(&typed.pass).label("Guest pass").help("Somebody in the team makes it for you with Copy a guest pass. You need no account.").probe("roomPass"))
                    .children(room.offer.as_ref().map(leads_to))
                    .child(kit::help(HEADPHONES)),
            )
            .focus_first(typed.pass.read(cx).focus_handle(cx))
            .action(press("room-join-pass", "Join", room.offer.is_some())),
    };
    let store = view.store.clone();
    dialog.on_close(move |_, cx| Store::dispatch(&store, action(RoomAction::CloseForm), cx))
}

/// Where a pass leads. Its title is what somebody else wrote, so the server stands above it, alone.
fn leads_to(offer: &Offer) -> Div {
    div()
        .relative()
        .p(px(12.))
        .flex()
        .flex_col()
        .gap(px(4.))
        .rounded(t::RADIUS_8)
        .bg(t::secondary_raised())
        .child(kit::help("This pass leads to the server"))
        .child(div().min_w_0().type_label().font_weight(t::WEIGHT_NAME).text_color(t::strong()).child(offer.host.clone()))
        .child(kit::help(format!("It calls the room {}. When you join, your microphone goes to this server. Join only if you expected this pass.", quoted(&offer.title))))
        .child(probe("roomLeadsTo"))
}
