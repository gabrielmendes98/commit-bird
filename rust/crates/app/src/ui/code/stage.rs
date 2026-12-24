//! Where terminals are drawn: over the workspace, not in it.
//!
//! GPUI draws a view again together with every view it lies in. A terminal inside the workspace
//! would build the whole window anew with every piece of output. So the window's view is a
//! [`Stage`]: it holds the workspace and, next to it, the terminals. The page only puts a
//! [`slot`] where a terminal goes. While there is one, the workspace keeps what it drew until
//! something of its own changes.
//!
//! What a page with a slot shows must come from the store, from the workspace view or from an
//! entity that is drawn as a view (the text fields are). Any other entity has to notify the
//! workspace view when it changes, as the select of the kit does.
use std::collections::HashMap;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::ui::kit::{self, MenuEntry};
use crate::ui::workspace::WorkspaceView;

/// The view of the main window.
pub struct Stage {
    pub workspace: Entity<WorkspaceView>,
    /// Keeps the workspace on every page, so that the off-screen checks of the other pages also
    /// prove that nothing is missed (`COMMIT_BIRD_KEEP_WORKSPACE`, automated runs only).
    always: bool,
}

impl Stage {
    pub fn new(workspace: Entity<WorkspaceView>) -> Self {
        let set = |name: &str| commit_bird_core::config::env_os(name).is_some();
        Self { workspace, always: set("COMMIT_BIRD_AUTOMATION") && set("COMMIT_BIRD_KEEP_WORKSPACE") }
    }
}

impl Render for Stage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Without a terminal everything is drawn anew each time, as if there were no stage.
        let keep = self.always || !cx.default_global::<Slots>().places.is_empty();
        let workspace = self.workspace.clone();
        div()
            .size_full()
            .relative()
            .map(|d| if keep { d.child(workspace.cached(StyleRefinement::default().size_full())) } else { d.child(workspace) })
            .child(terminals())
    }
}

#[derive(Default)]
struct Slots {
    places: Vec<Place>,
    /// Where the menu of a terminal hangs, from the corner of its slot.
    menus: HashMap<EntityId, Point<Pixels>>,
}

impl Global for Slots {}

#[derive(Clone)]
struct Place {
    view: AnyView,
    bounds: Bounds<Pixels>,
    mask: ContentMask<Pixels>,
}

/// Called by the workspace before anything of a frame is built.
pub fn begin_frame(cx: &mut App) {
    cx.default_global::<Slots>().places.clear();
}

/// The place of a terminal on the page. It fills its parent, and the terminal is drawn there.
pub fn slot(view: AnyView, cx: &mut App) -> impl IntoElement + use<> {
    let id = view.entity_id();
    let menu = cx.default_global::<Slots>().menus.get(&id).copied();
    div()
        .relative()
        .size_full()
        .child(
            canvas(
                move |bounds, window, cx| {
                    let mask = window.content_mask();
                    cx.default_global::<Slots>().places.push(Place { view, bounds, mask });
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .when_some(menu, |d, at| d.child(div().absolute().left(at.x).top(at.y).size(px(1.)).child(kit::anchor(menu_of(id)))))
}

/// Whether this terminal is on the page now. One that is not draws nothing and needs no output.
pub fn is_shown(view: EntityId, cx: &App) -> bool {
    place_of(view, cx).is_some()
}

fn place_of(view: EntityId, cx: &App) -> Option<&Place> {
    cx.try_global::<Slots>()?.places.iter().find(|place| place.view.entity_id() == view)
}

fn menu_of(view: EntityId) -> ElementId {
    ("terminal-menu", view).into()
}

/// Opens a menu of the kit at a point of the window that lies in this terminal.
pub fn open_menu_at(view: EntityId, at: Point<Pixels>, entries: Vec<MenuEntry>, window: &mut Window, cx: &mut App) {
    let Some(corner) = place_of(view, cx).map(|place| place.bounds.origin) else { return };
    cx.default_global::<Slots>().menus.insert(view, at - corner);
    kit::open_menu(menu_of(view), Some(220.), entries, window, cx);
}

/// The terminals, each in its slot. Every one is a view that is drawn again only when it changed.
fn terminals() -> impl IntoElement {
    canvas(
        |_, window, cx| {
            let places = cx.default_global::<Slots>().places.clone();
            let draw = |Place { view, bounds, mask }: Place| {
                let mut terminal = view.cached(StyleRefinement::default().size_full()).into_any_element();
                window.with_content_mask(Some(mask), |window| terminal.prepaint_as_root(bounds.origin, bounds.size.into(), window, cx));
                (terminal, mask)
            };
            places.into_iter().map(draw).collect::<Vec<_>>()
        },
        |_, terminals, window, cx| {
            for (mut terminal, mask) in terminals {
                window.with_content_mask(Some(mask), |window| terminal.paint(window, cx));
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}
