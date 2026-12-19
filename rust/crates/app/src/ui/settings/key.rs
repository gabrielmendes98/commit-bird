//! The field of a key that is kept outside the settings file. The key itself is never shown: dots
//! stand for a saved one until something is typed, which then takes its place.
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::theme::{self as t, TypeStyles as _};
use crate::ui::kit::{self, Tone, icons};
use crate::ui::probe::probe;

/// Always as many, however long the key is.
const DOTS: &str = "••••••••••••••••";

pub(super) fn key_field(input: &Entity<InputState>, label: &'static str, saved: bool, probe: &'static str) -> KeyField {
    KeyField { input: input.clone(), label, saved, probe }
}

#[derive(IntoElement)]
pub(super) struct KeyField {
    input: Entity<InputState>,
    label: &'static str,
    saved: bool,
    probe: &'static str,
}

impl RenderOnce for KeyField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let input = self.input.read(cx);
        // The dots are drawn over the field and are never its text: an empty field keeps the key.
        let kept = self.saved && input.value().is_empty();
        let typing = input.focus_handle(cx).is_focused(window);
        let field = kit::text_field(&self.input).label(self.label).probe(self.probe).when(kept, |field| field.trailing(kit::icon_tag(icons::CHECK, "Saved", Tone::Good)));
        let dots = (kept && !typing).then(|| div().absolute().bottom_0().left(px(13.)).h(t::INPUT).flex().items_center().type_label().text_color(t::text()).child(DOTS).child(probe(format!("{}Saved", self.probe))));
        div().relative().w_full().child(field).children(dots)
    }
}
