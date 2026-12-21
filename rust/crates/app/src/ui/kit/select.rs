//! Choosing one of a list: a field that opens a menu.
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{Look, MenuEntry, field_box, focus_of, icon, icons, menu_row, ring, rings, states, with_menu_as_wide};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::probe::probe;

/// One choice: what it stands for and what it says.
#[derive(Clone, Debug, PartialEq)]
pub struct Opt {
    pub value: SharedString,
    pub label: SharedString,
    icon: Option<icons::Mark>,
}

impl Opt {
    pub fn new(value: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self { value: value.into(), label: label.into(), icon: None }
    }

    pub fn icon(mut self, mark: impl Into<icons::Mark>) -> Self {
        self.icon = Some(mark.into());
        self
    }
}

/// What a select holds. Views keep it in an entity and read it with `fields::select_value`.
pub struct SelectState {
    pub options: Vec<Opt>,
    pub value: Option<SharedString>,
}

/// The person chose something (not: the code set it).
pub struct Picked(pub SharedString);

impl EventEmitter<Picked> for SelectState {}

impl SelectState {
    pub fn new(options: Vec<Opt>, value: &str) -> Self {
        let value = options.iter().find(|o| o.value.as_ref() == value).map(|o| o.value.clone());
        Self { options, value }
    }

    pub fn set(&mut self, options: Option<Vec<Opt>>, value: &str, cx: &mut Context<Self>) {
        if let Some(options) = options {
            self.options = options;
        }
        self.value = self.options.iter().find(|o| o.value.as_ref() == value).map(|o| o.value.clone());
        cx.notify();
    }

    fn pick(&mut self, value: SharedString, cx: &mut Context<Self>) {
        self.value = Some(value.clone());
        cx.emit(Picked(value));
        cx.notify();
    }
}

/// A field that shows the choice and opens the list. Its rows have the probes
/// `selectOption0`, `selectOption1`, ... while the list is open.
///
/// `kit::select(&self.language).label("Language")`
pub fn select(state: &Entity<SelectState>) -> Select {
    Select { state: state.clone(), label: None, help: None, placeholder: "Choose".into(), compact: false, disabled: false, look: Look::Rest, probe: None }
}

#[derive(IntoElement)]
pub struct Select {
    state: Entity<SelectState>,
    label: Option<SharedString>,
    help: Option<SharedString>,
    placeholder: SharedString,
    compact: bool,
    disabled: bool,
    look: Look,
    probe: Option<String>,
}

impl Select {
    pub fn label(mut self, text: impl Into<SharedString>) -> Self {
        self.label = Some(text.into());
        self
    }
    pub fn help(mut self, text: impl Into<SharedString>) -> Self {
        self.help = Some(text.into());
        self
    }
    /// What it says while nothing is chosen.
    pub fn placeholder(mut self, text: impl Into<SharedString>) -> Self {
        self.placeholder = text.into();
        self
    }
    /// 32 high, for headers and toolbars.
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    pub fn look(mut self, look: Look) -> Self {
        self.look = look;
        self
    }
    pub fn probe(mut self, name: impl Into<String>) -> Self {
        self.probe = Some(name.into());
        self
    }
}

impl RenderOnce for Select {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = ElementId::from(("select", self.state.entity_id()));
        let focus = focus_of(&id, window, cx);
        // The state is not a view: the view that shows it has to hear when it changes.
        let shown = self.state.clone();
        window.use_keyed_state((id.clone(), "follow"), cx, |_, cx| cx.observe(&shown, |_, _, cx| cx.notify()));
        let ringed = !self.disabled && rings(&focus, self.look, window);
        let open = super::menu_is_open(&id, cx);
        let state = self.state.read(cx);
        let chosen = state.value.as_ref().and_then(|v| state.options.iter().find(|o| o.value == *v));
        let empty = chosen.is_none();
        let el = field_box(open, false, self.disabled)
            .id(id.clone())
            .h(if self.compact { t::BUTTON } else { t::INPUT })
            .pl(if self.compact { px(10.) } else { px(12.) })
            .pr(px(8.))
            .flex()
            .items_center()
            .gap(px(8.))
            .when(empty, |d| d.text_color(t::placeholder()));
        let mut el = states(el, !self.disabled, self.look, |s| s.bg(t::hover()), |s| s.bg(t::hover_strong()))
            .when_some(chosen.and_then(|o| o.icon), |d, mark| d.child(mark.element(16.)))
            .child(div().flex_1().min_w_0().cut().in_middle().child(chosen.map(|o| o.label.clone()).unwrap_or(self.placeholder)))
            .child(icon(icons::DOWN, 16.).flex_none().text_color(t::help()))
            .when(ringed, |d| d.child(ring(t::RADIUS_8, false)))
            .when_some(self.probe, |d, name| d.child(probe(name)));
        if !self.disabled {
            let state = self.state.clone();
            el = with_menu_as_wide(el.track_focus(&focus), id, move |_, cx| {
                let chosen = state.read(cx).value.clone();
                state
                    .read(cx)
                    .options
                    .iter()
                    .enumerate()
                    .map(|(n, option)| {
                        let (state, value) = (state.clone(), option.value.clone());
                        let row = menu_row(option.label.clone());
                        let row = if let Some(mark) = option.icon { row.icon(mark) } else { row };
                        MenuEntry::from(
                            row.checked(chosen.as_ref() == Some(&option.value))
                                .probe(format!("selectOption{n}"))
                                .on_pick(move |_, cx| state.update(cx, |s, cx| s.pick(value.clone(), cx))),
                        )
                    })
                    .collect()
            });
        }
        match self.label {
            Some(label) => {
                let field = super::labelled(label, el);
                match self.help {
                    Some(help) => field.help(help),
                    None => field,
                }
                .into_any_element()
            }
            None => el.into_any_element(),
        }
    }
}
