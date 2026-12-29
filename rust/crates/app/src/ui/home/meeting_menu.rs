//! One set of actions for the card, open-actions row and keyboard menu.
use commit_bird_core::workbench::Workspace;
use gpui_kit::*;

use super::{filters, format_date, recap};
use crate::controller::{Action, Store};
use crate::model::{MeetingItem, Page};
use crate::ui::{
    desktop,
    kit::{self, MenuEntry, icons},
};

#[derive(Clone)]
pub(super) struct Target {
    store: Entity<Store>,
    id: String,
    account: String,
    owner: Option<Workspace>,
    started: Option<i64>,
    title: String,
}

#[derive(Clone, Copy)]
enum Open {
    Read,
    Title,
    Notes,
}

impl Target {
    pub fn new(store: &Entity<Store>, id: &str, title: &str, started: Option<i64>, cx: &App) -> Self {
        let w = &store.read(cx).state.workbench;
        let account = w.meeting_workspace(id);
        Self {
            store: store.clone(),
            id: id.into(),
            owner: w.project_owner(&account),
            account,
            started,
            title: title.into(),
        }
    }

    pub fn item(store: &Entity<Store>, m: &MeetingItem, cx: &App) -> Self {
        Self::new(store, &m.id, &m.title, Some(m.started_at), cx)
    }

    fn anchor(&self) -> ElementId {
        SharedString::from(format!("meeting-more-{}", self.id)).into()
    }

    fn current(&self, cx: &mut App) -> bool {
        let store = self.store.read(cx);
        let state = &store.state;
        let w = &state.workbench;
        let ok = state.page == Page::History
            && !state.work_locked()
            && !state.busy
            && !state.stealth
            && w.working.is_none()
            && w.meeting_workspace(&self.id) == self.account
            && w.project_owner(&self.account) == self.owner
            && store.services.as_ref().is_some_and(|s| {
                s.history.get(&self.id).is_ok_and(|m| {
                    m.id == self.id && self.started.is_none_or(|at| m.started_at == at) && m.title == self.title
                })
            });
        if !ok {
            self.store.update(cx, |s, cx| {
                s.notify_user("Meeting changed or unavailable. Refresh Saved meetings and try again.", true, cx)
            });
        }
        ok
    }

    pub fn delete(&self) -> kit::Click {
        let target = self.clone();
        let date = self.started.map(|at| format!(" · {}", format_date(at))).unwrap_or_default();
        let title: String = self.title.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(90).collect();
        kit::confirm(
            format!(
                "Delete meeting? “{title}”{date}\nThis removes the local transcript, notes and private meeting data. Linked tickets stay on the board."
            ),
            move |cx| {
                if target.current(cx) {
                    Store::dispatch(&target.store, Action::DeleteMeeting(target.id.clone()), cx);
                }
            },
        )
    }

    fn open(&self, edit: Open, window: &mut Window, cx: &mut App) {
        Store::dispatch(&self.store, Action::OpenMeeting(self.id.clone()), cx);
        if matches!(edit, Open::Read) {
            return;
        }
        let Some(view) = desktop::current(cx) else { return };
        let id = self.id.clone();
        // MeetingOpened loads the editor. Focus only once the requested item is there.
        window.defer(cx, move |window, cx| {
            view.update(cx, |v, cx| {
                let ps = &mut v.page_state;
                if ps.selected_meeting.as_ref() != Some(&id) {
                    return;
                }
                if matches!(edit, Open::Notes) {
                    recap::show_editor(ps);
                    ps.meeting_notes.update(cx, |i, cx| i.focus(window, cx));
                } else {
                    ps.meeting_title.update(cx, |i, cx| i.focus(window, cx));
                }
                cx.notify();
            })
        });
    }

    fn entries(&self, cx: &App) -> Vec<MenuEntry> {
        let edit = |part| {
            let target = self.clone();
            move |window: &mut Window, cx: &mut App| target.open(part, window, cx)
        };
        let change = self.clone();
        let allow_project = filters::can_link(self.store.read(cx), &self.id);
        let delete = self.delete();
        let entries = vec![
            kit::menu_row("Open").icon(icons::FORWARD).probe("archiveOpen").on_pick(edit(Open::Read)).into(),
            kit::menu_row("Rename").icon(icons::EDIT).probe("archiveRename").on_pick(edit(Open::Title)).into(),
            kit::menu_row("Edit notes").icon(icons::FILE_NOTES).probe("archiveNotes").on_pick(edit(Open::Notes)).into(),
            kit::menu_row("Change project")
                .icon(icons::PROJECTS)
                .probe("archiveProject")
                .blocked((!allow_project).then_some("No available project. Check your projects and access."))
                .on_pick(move |window, cx| {
                    let choices = filters::project_rows(&change.store, &change.id, cx);
                    let target = change.clone();
                    kit::open_menu(
                        change.anchor(),
                        Some(290.),
                        kit::guarded_menu(choices, move |cx| target.current(cx)),
                        window,
                        cx,
                    );
                })
                .into(),
            kit::menu_separator(),
            kit::menu_row("Delete meeting")
                .icon(icons::DELETE)
                .danger()
                .probe("archiveDelete")
                .on_pick(move |window, cx| delete(&ClickEvent::default(), window, cx))
                .into(),
        ];
        let target = self.clone();
        kit::guarded_menu(entries, move |cx| target.current(cx))
    }

    pub fn more(&self, index: usize) -> Div {
        let menu = self.clone();
        div().flex_none().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(
            kit::icon_button(self.anchor(), icons::MORE, "Meeting actions")
                .size(28., 16.)
                .probe(format!("archiveMore{index}"))
                .menu(move |_, cx| menu.entries(cx)),
        )
    }

    pub fn context(self, card: Stateful<Div>) -> Stateful<Div> {
        card.on_mouse_down(MouseButton::Right, move |_, window, cx| {
            cx.stop_propagation();
            kit::open_menu(self.anchor(), Some(224.), self.entries(cx), window, cx);
        })
    }
}
