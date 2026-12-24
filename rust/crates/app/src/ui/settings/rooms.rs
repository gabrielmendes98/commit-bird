//! "Rooms": the team's own room server, its key, and the passphrase.
use commit_bird_core::workbench::keys::{ROOMS_KEY, ROOMS_PASSPHRASE, Secret};
use commit_bird_core::workbench::settings::RoomSettings;
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::controller::Action;
use crate::model::AppState;
use crate::rooms::{HEADPHONES, ROOM_PROGRAM, RoomAction};
use crate::ui::fields;
use crate::ui::kit::{self, Tone};
use crate::ui::workspace::WorkspaceView;
use crate::workbench::WorkbenchAction;

/// What the key can do, as it is. It is shown with the field of the key.
const KEY_WORDS: &str = "Whoever has this key can open every room of that LiveKit project, under any name. Give it only to your team, use a project that has only these rooms, and replace the key at LiveKit when somebody leaves the team. Guests never get it: their pass opens one room for one hour.";

pub struct RoomsForm {
    pub address: Entity<InputState>,
    pub key_id: Entity<InputState>,
    pub secret: Entity<InputState>,
    pub passphrase: Entity<InputState>,
    pub name: Entity<InputState>,
}

impl RoomsForm {
    pub fn new(state: &AppState, window: &mut Window, cx: &mut App) -> Self {
        let s = state.workbench.room_settings();
        Self {
            address: fields::new_input(s.address.as_deref().unwrap_or_default(), "wss://your-team.livekit.cloud", false, window, cx),
            key_id: fields::new_input(s.key_id.as_deref().unwrap_or_default(), "API…", false, window, cx),
            secret: fields::new_input("", "Paste the secret that belongs to the key", true, window, cx),
            passphrase: fields::new_input("", "The same on every PC of your team", true, window, cx),
            name: fields::new_input(s.name.as_deref().unwrap_or_default(), "Your name", false, window, cx),
        }
    }

    pub fn inputs(&self) -> [&Entity<InputState>; 5] {
        [&self.address, &self.key_id, &self.secret, &self.passphrase, &self.name]
    }

    /// The settings of the form, or none when nothing changed, which keeps the stored ones.
    pub fn changed(&self, stored: Option<&RoomSettings>, cx: &App) -> Option<RoomSettings> {
        let text = |input| Some(fields::input_value(input, cx).trim().to_string()).filter(|v| !v.is_empty());
        let form = RoomSettings { address: text(&self.address), key_id: text(&self.key_id), name: text(&self.name) };
        (form != stored.cloned().unwrap_or_default()).then_some(form)
    }

    /// The actions that store what was typed into the fields of the secrets.
    pub fn typed_keys(&self, cx: &App) -> Vec<Action> {
        [(ROOMS_KEY, &self.secret), (ROOMS_PASSPHRASE, &self.passphrase)]
            .into_iter()
            .map(|(key, input)| (key, fields::input_value(input, cx)))
            .filter(|(_, value)| !value.trim().is_empty())
            .map(|(key, value)| Action::Workbench(WorkbenchAction::SaveKey { key, value: Secret(value) }))
            .collect()
    }
}

pub(super) fn section(view: &WorkspaceView, state: &AppState) -> Div {
    let (f, room) = (&view.settings.rooms, &state.workbench.room);
    let passphrase = if room.has_passphrase { "It is saved. People whose app has another one or none are not heard." } else { "Optional. With it the server passes on what is said and cannot hear it. Everybody in the team enters the same one." };
    let computer = if cfg!(target_os = "macos") { "Mac" } else { "PC" };
    div()
        .when(!room.helper, |d| d.child(div().mb(px(24.)).child(kit::banner(Tone::Warn, format!("The program for rooms ({ROOM_PROGRAM}) is not beside this app, so there are no rooms on this {computer}.")))))
        .child(
            super::fields()
                .child(kit::text_field(&f.address).label("Address of your LiveKit server").help("A project of your team at LiveKit Cloud, or a server that you run. This app has none of its own. LiveKit charges your own account there.").probe("roomAddress"))
                .child(kit::text_field(&f.key_id).label("API key").probe("roomKeyId"))
                .child(super::field(super::key::key_field(&f.secret, "API secret", room.has_secret, "roomSecret"), super::key_help(room.has_secret)))
                .child(kit::banner(Tone::Info, KEY_WORDS)),
        )
        .child(
            super::part("Encryption").child(
                super::fields().child(super::field(super::key::key_field(&f.passphrase, "Passphrase", room.has_passphrase, "roomPassphrase"), passphrase)).when(room.has_passphrase, |d| {
                    d.child(div().flex().child(kit::button("room-remove-passphrase", "Remove the passphrase").probe("roomRemovePassphrase").on_click(view.act(Action::Workbench(WorkbenchAction::Room(RoomAction::RemovePassphrase))))))
                }),
            ),
        )
        .child(
            super::part("In a room").child(
                super::fields()
                    .child(kit::text_field(&f.name).label("Your name in rooms of the Personal workspace").help("In a workspace of GitHub the others see your login there.").probe("roomName"))
                    .child(kit::help(HEADPHONES)),
            ),
        )
        .when(room.active().is_some(), |d| d.child(kit::help("You are in a room. What you change here counts when you join the next time.").mt(px(16.))))
}
