//! The building blocks of the main window. Pages put these together and add nothing of their own:
//! no colour, no size that is not in `theme.rs`, no hover state written by hand.
//!
//! ```ignore
//! use crate::ui::kit::{self, icons};
//!
//! kit::button("save", "Save settings").primary().large().shortcut("Ctrl+S").on_click(click)
//! kit::icon_button("refresh", icons::REFRESH, "Refresh").disabled(reading).on_click(click)
//! kit::text_field(&self.name).label("Project name").help("You can change it later.")
//! kit::settings_row("Screen context", "Adds what is on your screen.").control(kit::switch("screen", on).on_change(set))
//! ```
//!
//! Every control takes an id that is unique on its page, `.probe("name")` for the off-screen
//! checks, and `.look(Look::Hover)` to show one of its states without a pointer (the KIT shot).
//! The shot `KIT` (`--shot KIT --out kit.png`) shows everything here in every state.
#![allow(dead_code)] // The pages that use the rest are still to come.
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::theme::{self as t, TypeStyles as _};
use crate::ui::probe::probe;

mod bars;
mod button;
mod choice;
mod code;
mod compose;
mod diff;
mod display;
mod empty;
mod field;
pub mod gallery;
pub mod icons;
mod layer;
mod message;
mod pick;
mod posts;
mod rows;
mod scroll;
mod select;
mod settings;
mod shortcut;
mod signs;
mod tabs;

pub use bars::*;
pub use button::*;
pub use choice::*;
pub use code::*;
pub use compose::*;
pub use diff::*;
pub use display::*;
pub use empty::*;
pub use field::*;
pub use icons::icon;
pub use layer::*;
pub use message::*;
pub use pick::*;
pub use posts::*;
pub use rows::*;
pub use scroll::*;
pub use select::*;
pub use settings::*;
pub use shortcut::*;
pub use signs::*;
pub use tabs::*;

/// What a press does.
pub type Click = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// How a control is drawn when nothing points at it. Only the KIT shot uses anything but `Rest`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Look {
    #[default]
    Rest,
    Hover,
    Pressed,
    Focus,
}

/// What something says, next to its icon or word: the colour never stands alone.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Tone {
    #[default]
    Plain,
    Info,
    Good,
    Warn,
    Bad,
}

impl Tone {
    /// The colour of a fill or edge.
    pub fn accent(self) -> Rgba {
        match self {
            Tone::Plain => t::help(),
            Tone::Info => t::brand(),
            Tone::Good => t::green(),
            Tone::Warn => t::yellow(),
            Tone::Bad => t::red(),
        }
    }

    /// The colour of text and icons on a dark surface.
    pub fn ink(self) -> Rgba {
        match self {
            Tone::Plain => t::help(),
            Tone::Info => t::link_button(),
            Tone::Good => t::green_text(),
            Tone::Warn => t::yellow(),
            Tone::Bad => t::red_text(),
        }
    }

    pub fn icon(self) -> gpui_kit::assets::IconName {
        match self {
            Tone::Plain | Tone::Info => icons::INFO,
            Tone::Good => icons::DONE,
            Tone::Warn => icons::WARNING,
            Tone::Bad => icons::ERROR,
        }
    }
}

/// Native labels for a stored shortcut, with spaces: "Ctrl Shift K".
pub fn shortcut_label(value: &str) -> String {
    value
        .split('+')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|part| match part.to_ascii_lowercase().as_str() {
            "commandorcontrol" | "cmdorctrl" | "command" | "cmd" | "super" | "meta" if cfg!(target_os = "macos") => "Cmd".into(),
            "commandorcontrol" | "cmdorctrl" | "control" | "ctrl" => "Ctrl".to_string(),
            "command" | "cmd" | "super" | "meta" => "Win".to_string(),
            "option" | "alt" => "Alt".to_string(),
            "shift" => "Shift".to_string(),
            "return" => "Enter".to_string(),
            other if other.len() == 1 => other.to_uppercase(),
            _ => {
                let mut c = part.chars();
                c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The same with plus signs: "Ctrl+Shift+K".
pub fn shortcut_chip(value: &str) -> String {
    shortcut_label(value).replace(' ', "+")
}

/// Key caps for a shortcut, in any of the two forms: `kit::keys("Ctrl+K")`.
pub fn keys(shortcut: &str) -> Div {
    div().flex().flex_none().items_center().gap(px(4.)).children(shortcut_label(&shortcut.replace(' ', "+")).split(' ').filter(|k| !k.is_empty()).map(|key| {
        div()
            .h(px(18.))
            .min_w(px(18.))
            .px(px(5.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(t::RADIUS_4)
            .border_1()
            .border_color(t::border())
            .type_small()
            .line_height(px(14.))
            .font_weight(t::WEIGHT_TEXT)
            .text_color(t::help())
            .child(key.to_string())
    }))
}

// ---------- shared by the controls ----------

type Restyle = fn(StyleRefinement) -> StyleRefinement;

/// The states of a control that can be pressed. One function per state, used for the pointer
/// and for a forced [`Look`] alike, so the KIT shot shows what the pointer gives.
pub(crate) fn states(mut el: Stateful<Div>, enabled: bool, look: Look, hover: Restyle, pressed: Restyle) -> Stateful<Div> {
    use gpui_kit::Refineable as _;
    if !enabled {
        return el.cursor_default();
    }
    match look {
        Look::Hover => el.style().refine(&hover(StyleRefinement::default())),
        Look::Pressed => el.style().refine(&pressed(StyleRefinement::default())),
        Look::Rest | Look::Focus => {}
    }
    el.cursor_pointer().hover(hover).active(pressed)
}

/// Where the keyboard stands on a control: its own handle, kept as long as the control is shown.
pub(crate) fn focus_of(id: &ElementId, window: &mut Window, cx: &mut App) -> FocusHandle {
    let handle = window.use_keyed_state((id.clone(), "focus"), cx, |_, cx| cx.focus_handle().tab_stop(true).tab_index(0));
    handle.read(cx).clone()
}

/// Stands for a group of buttons: `contains_focused` says if the keyboard is on one of them. The
/// group tracks it, and is no stop of Tab itself.
pub(crate) fn group_focus(id: &ElementId, window: &mut Window, cx: &mut App) -> FocusHandle {
    let handle = window.use_keyed_state((id.clone(), "group"), cx, |_, cx| cx.focus_handle());
    handle.read(cx).clone()
}

/// The ring shows for the keyboard only, or when the KIT shot asks for it.
pub(crate) fn rings(focus: &FocusHandle, look: Look, window: &Window) -> bool {
    look == Look::Focus || (focus.is_focused(window) && window.last_input_was_keyboard())
}

/// The focus ring: 2 px around an element of this radius. The element must be `relative()`.
/// `inside` draws it on the element instead, for rows in a list that clips.
pub(crate) fn ring(radius: Pixels, inside: bool) -> Div {
    let out = if inside { px(0.) } else { px(-2.) };
    div().absolute().top(out).left(out).right(out).bottom(out).rounded(radius - out).border_2().border_color(t::focus_ring()).child(probe("focusRing"))
}

/// Notes where a control is for the off-screen checks, when it has a name.
pub(crate) fn probed(el: Stateful<Div>, name: Option<String>) -> Stateful<Div> {
    el.when_some(name, |el, name| el.child(probe(name)))
}

/// Turns while something runs.
pub fn spinner(size: f32) -> AnyElement {
    let turning = icon(icons::BUSY, size);
    if crate::shots::active() {
        return turning.into_any_element();
    }
    turning.with_animation("turning", Animation::new(std::time::Duration::from_millis(900)).repeat(), |icon, done| icon.rotate(percentage(done))).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{shortcut_chip, shortcut_label};

    #[test]
    fn shortcut_labels_ignore_spaces_around_plus() {
        assert_eq!(shortcut_label("Shift + Tab"), "Shift Tab");
        assert_eq!(shortcut_chip("Shift + Tab"), "Shift+Tab");
        assert_eq!(shortcut_chip("CommandOrControl+Shift+\\"), if cfg!(target_os = "macos") { "Cmd+Shift+\\" } else { "Ctrl+Shift+\\" });
    }
}
