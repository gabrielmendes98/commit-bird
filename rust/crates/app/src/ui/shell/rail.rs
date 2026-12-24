//! The rail: Home, a button per workspace, Add workspace.
use std::rc::Rc;

use commit_bird_core::workbench::{Workspace, WorkspaceKind};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{Place, places};
use crate::controller::{Action, Store};
use crate::model::AppState;
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::kit::{self, Side, Status, Tip, icons};
use crate::ui::probe::probe;
use crate::ui::workspace::WorkspaceView;
use crate::workbench::WorkbenchAction;

pub(super) fn rail(view: &WorkspaceView, state: &AppState, place: Place, window: &Window) -> Div {
    let focus = state.focus_active();
    let w = &state.workbench;
    let active = w.active();
    let home = {
        let (store, page) = (view.store.clone(), view.shell.home_page());
        let here = place == Place::Home;
        let mut tip = Tip::new("Home");
        if state.listening {
            tip = tip.line(if state.live { "Listening to your meeting" } else { "Recording your meeting" });
        } else if state.session_open() {
            tip = tip.line("The session is paused");
        }
        let face = img(crate::assets::app_tile(window.scale_factor())).size(t::RAIL_BUTTON).rounded(t::RADIUS_12);
        rail_button("rail-home", face, tip, move |_, cx| Store::dispatch(&store, Action::OpenPage(page), cx))
            .color(t::transparent())
            .pill(if here { Pill::Long } else { Pill::None })
            .probe("railHome")
            .when(state.session_open(), |b| b.mark(kit::status_dot(if state.listening { Status::Live } else { Status::Quiet }, 14., t::chrome())))
    };
    let workspaces = places::workspaces(w).into_iter().map(|workspace| {
        let here = place == Place::Workspace && workspace.id == active.id;
        let count = places::waiting(w, &workspace.id);
        let (store, id) = (view.store.clone(), workspace.id.clone());
        let name = name_of(&workspace);
        let face = WorkspaceFace { name: name.clone(), login: workspace.login.clone() };
        rail_button(SharedString::from(format!("rail-{}", workspace.id)), face, tip_of(&workspace, count), move |_, cx| places::go_to(&store, &id, cx))
            // Its own colour also while it is open: the mark at the left says which one that is.
            .color(t::picture(&name))
            .pill(if here { Pill::Long } else if count > 0 { Pill::Short } else { Pill::None })
            .probe(format!("rail:{}", workspace.id))
            .when(count > 0, |b| b.mark(kit::badge(count)))
    });
    let add = {
        let (store, account) = (view.store.clone(), active.account.clone());
        rail_button("rail-add", kit::icon(icons::ADD, 20.).text_color(t::help()), Tip::new("Add workspace"), move |_, cx| {
            Store::dispatch(&store, Action::Workbench(WorkbenchAction::OpenAddWorkspace { account: account.clone() }), cx)
        })
        .disabled(w.github.work.is_some())
        .probe("addWorkspace")
    };
    div().flex_none().w(t::RAIL).h_full().child(
        div()
            .id("rail")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&view.shell.rail_scroll)
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.))
            .pb(super::foot::height(state) + px(16.))
            .child(home)
            .when(!focus, |d| d.child(div().flex_none().w(px(44.)).h(px(1.)).bg(t::divider())).children(workspaces).child(add)),
    )
}

/// The word on the button and in its tooltip: the login, without the account.
pub(in crate::ui) fn name_of(workspace: &Workspace) -> String {
    match workspace.kind {
        WorkspaceKind::Personal => "Personal".into(),
        _ => workspace.login.clone().unwrap_or_else(|| crate::github::workspace_label(workspace)),
    }
}

#[derive(IntoElement)]
struct WorkspaceFace {
    name: String,
    login: Option<String>,
}

impl RenderOnce for WorkspaceFace {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        match self.login.as_deref().and_then(|login| crate::avatars::picture(login, cx)) {
            Some(logo) => img(logo).size(t::RAIL_BUTTON).rounded(t::RADIUS_12).into_any_element(),
            None => div().type_heading().text_color(t::on_fill()).child(kit::initials(&self.name)).into_any_element(),
        }
    }
}

fn tip_of(workspace: &Workspace, waiting: usize) -> Tip {
    let account = workspace.account.clone().unwrap_or_default();
    let mut line = match workspace.kind {
        WorkspaceKind::Personal => "Only on this PC".to_string(),
        WorkspaceKind::Organization => format!("Organization, as {account}"),
        WorkspaceKind::Owner => format!("Shared repositories, as {account}"),
    };
    match waiting {
        0 => {}
        1 => line.push_str(". 1 ticket needs approval."),
        n => line.push_str(&format!(". {n} tickets need approval.")),
    }
    Tip::new(name_of(workspace)).line(line)
}

/// The mark at the left edge of the window: long for the place that is shown, short for one where
/// something waits.
#[derive(Clone, Copy, PartialEq)]
enum Pill {
    Long,
    Short,
    None,
}

type Press = Rc<dyn Fn(&mut Window, &mut App)>;

/// A button of 44 in the middle of the rail.
fn rail_button(id: impl Into<ElementId>, face: impl IntoElement, tip: Tip, press: impl Fn(&mut Window, &mut App) + 'static) -> RailButton {
    RailButton { id: id.into(), face: face.into_any_element(), tip, press: Rc::new(press), color: t::rail_button(), pill: Pill::None, mark: None, disabled: false, probe: String::new() }
}

#[derive(IntoElement)]
struct RailButton {
    id: ElementId,
    face: AnyElement,
    tip: Tip,
    press: Press,
    color: Rgba,
    pill: Pill,
    mark: Option<AnyElement>,
    disabled: bool,
    probe: String,
}

impl RailButton {
    fn color(mut self, color: Rgba) -> Self {
        self.color = color;
        self
    }
    fn pill(mut self, pill: Pill) -> Self {
        self.pill = pill;
        self
    }
    /// A count or a live mark at the lower right, cut out of the button.
    fn mark(mut self, el: impl IntoElement) -> Self {
        self.mark = Some(el.into_any_element());
        self
    }
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    fn probe(mut self, name: impl Into<String>) -> Self {
        self.probe = name.into();
        self
    }
}

impl RenderOnce for RailButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = kit::focus_of(&self.id, window, cx);
        let ringed = kit::rings(&focus, kit::Look::Rest, window);
        let tip = self.tip.side(Side::Right);
        if ringed {
            kit::tip_by_key(self.id.clone(), tip.clone(), cx);
        }
        let group: SharedString = format!("slot-{}", self.id).into();
        let dark = self.color == t::rail_button();
        let mut tile = div()
            .id(self.id.clone())
            .relative()
            .size(t::RAIL_BUTTON)
            .flex()
            .items_center()
            .justify_center()
            .rounded(t::RADIUS_12)
            .bg(self.color)
            .child(self.face)
            .child(probe(self.probe))
            .when(ringed, |d| d.child(kit::ring(t::RADIUS_12, false)))
            .track_focus(&focus);
        if self.disabled {
            tile = tile.opacity(0.5);
        } else {
            let (press, by_key) = (self.press.clone(), self.press);
            tile = tile
                .cursor_pointer()
                .map(|d| if dark { d.hover(|s| s.bg(t::secondary_fill_hover())).active(|s| s.bg(t::secondary_fill_pressed())) } else { d.hover(|s| s.opacity(0.9)).active(|s| s.opacity(0.8)) })
                // On press, like every row that leads somewhere.
                .on_mouse_down(MouseButton::Left, move |_, window, cx| press(window, cx))
                .on_click(move |event, window, cx| {
                    if matches!(event, ClickEvent::Keyboard(_)) {
                        by_key(window, cx);
                    }
                });
        }
        let height = match self.pill {
            Pill::Long => 40.,
            Pill::Short => 8.,
            Pill::None => 0.,
        };
        let pill = div().absolute().left_0().w(px(4.)).h(px(height)).top(px((44. - height) / 2.)).rounded_r(px(4.)).bg(t::strong());
        div()
            .group(group.clone())
            .relative()
            .flex_none()
            .w_full()
            .h(t::RAIL_BUTTON)
            .flex()
            .justify_center()
            .child(if self.pill == Pill::Long || self.disabled { pill } else { pill.group_hover(group, |s| s.h(px(20.)).top(px(12.))) })
            .child(kit::with_tip(tile, self.id, tip))
            .when_some(self.mark, |d, mark| d.child(div().absolute().right(px(11.)).bottom(px(-5.)).p(px(3.)).rounded_full().bg(t::chrome()).child(mark)))
    }
}
