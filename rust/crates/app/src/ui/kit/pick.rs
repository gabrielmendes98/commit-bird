//! What the side panel of a page is made of: a name at the left and what it is set to at the
//! right, every field equally wide, so that their arrows are in one line.
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{Look, MenuEntry, Tip, field_box, focus_of, icon, icons, ring, rings, states, with_menu, with_tip};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::probe::probe;

type Entries = Box<dyn Fn(&mut Window, &mut App) -> Vec<MenuEntry>>;

/// The fields of a side panel are this wide: "Support tools" and the arrow.
const SIDE_FIELD: Pixels = px(130.);

/// One row of a side panel: `kit::side_row("Status", kit::pick("status", "Review").menu(rows))`
pub fn side_row(name: impl IntoElement, field: Pick) -> Div {
    div().h(t::BUTTON).flex().items_center().gap(px(8.)).type_label().text_color(t::help()).child(div().flex_1().min_w_0().child(name)).child(div().flex_none().w(SIDE_FIELD).child(field))
}

/// A field like [`super::select`], 32 high, whose choices are the rows of a menu. For a choice
/// that acts at once or that can be refused.
pub fn pick(id: impl Into<ElementId>, value: impl Into<SharedString>) -> Pick {
    Pick { id: id.into(), value: value.into(), tip: None, probe: None, menu: None }
}

#[derive(IntoElement)]
pub struct Pick {
    id: ElementId,
    value: SharedString,
    tip: Option<Tip>,
    probe: Option<String>,
    menu: Option<Entries>,
}

impl Pick {
    /// The whole value, where it can be too long for the field.
    pub fn tip(mut self, tip: impl Into<Tip>) -> Self {
        self.tip = Some(tip.into());
        self
    }
    pub fn probe(mut self, name: impl Into<String>) -> Self {
        self.probe = Some(name.into());
        self
    }
    pub fn menu(mut self, entries: impl Fn(&mut Window, &mut App) -> Vec<MenuEntry> + 'static) -> Self {
        self.menu = Some(Box::new(entries));
        self
    }
}

impl RenderOnce for Pick {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = focus_of(&self.id, window, cx);
        let ringed = rings(&focus, Look::Rest, window);
        let el = field_box(super::menu_is_open(&self.id, cx), false, false).id(self.id.clone()).h(t::BUTTON).pl(px(10.)).pr(px(8.)).flex().items_center().gap(px(8.));
        let mut el = states(el, true, Look::Rest, |s| s.bg(t::hover()), |s| s.bg(t::hover_strong()))
            .child(div().flex_1().min_w_0().cut().child(self.value))
            .child(icon(icons::DOWN, 16.).flex_none().text_color(t::help()))
            .when(ringed, |d| d.child(ring(t::RADIUS_8, false)))
            .when_some(self.probe, |d, name| d.child(probe(name)))
            .track_focus(&focus);
        if let Some(entries) = self.menu {
            el = with_menu(el, self.id.clone(), entries);
        }
        match self.tip {
            Some(tip) => with_tip(el, self.id, tip),
            None => el,
        }
    }
}
