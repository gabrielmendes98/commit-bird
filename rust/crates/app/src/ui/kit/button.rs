//! Buttons.
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{Click, Look, MenuEntry, Tip, focus_of, icon, probed, ring, rings, spinner, states, tip_by_key, with_menu, with_tip};
use crate::theme::{self as t, TypeStyles as _};

type Entries = std::rc::Rc<dyn Fn(&mut Window, &mut App) -> Vec<MenuEntry>>;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Secondary,
    Primary,
    Save,
    Danger,
    Link,
    Quiet,
    QuietDanger,
}

/// A button with a word on it. Secondary and 32 high until told otherwise.
///
/// `kit::button("invite", "Invite").primary().icon(icons::INVITE).on_click(click)`
pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    Button {
        id: id.into(),
        label: label.into(),
        kind: Kind::Secondary,
        large: false,
        full: false,
        raised: false,
        on: false,
        icon: None,
        shortcut: None,
        working: false,
        disabled: false,
        look: Look::Rest,
        tip: None,
        probe: None,
        menu: None,
        on_click: None,
    }
}

#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: SharedString,
    kind: Kind,
    large: bool,
    full: bool,
    raised: bool,
    on: bool,
    icon: Option<super::icons::Mark>,
    shortcut: Option<String>,
    working: bool,
    disabled: bool,
    look: Look,
    tip: Option<Tip>,
    probe: Option<String>,
    menu: Option<Entries>,
    on_click: Option<Click>,
}

impl Button {
    /// The one main action of a page or dialog.
    pub fn primary(mut self) -> Self {
        self.kind = Kind::Primary;
        self
    }
    /// Green: saves what was changed.
    pub fn save(mut self) -> Self {
        self.kind = Kind::Save;
        self
    }
    /// Red: deletes or removes something.
    pub fn danger(mut self) -> Self {
        self.kind = Kind::Danger;
        self
    }
    /// Looks like a link: Reset, Cancel, Copy command.
    pub fn link(mut self) -> Self {
        self.kind = Kind::Link;
        self
    }
    /// No surface until the pointer is on it: the least important action.
    pub fn quiet(mut self) -> Self {
        self.kind = Kind::Quiet;
        self
    }
    /// Quiet, and it deletes something: red words. With `raised` on the surface of a button.
    pub fn quiet_danger(mut self) -> Self {
        self.kind = Kind::QuietDanger;
        self
    }
    /// 40 high instead of 32.
    pub fn large(mut self) -> Self {
        self.large = true;
        self
    }
    /// As wide as what it lies in.
    pub fn full(mut self) -> Self {
        self.full = true;
        self
    }
    /// Lies on a dialog, a card or a bar, where a secondary button is lighter.
    pub fn raised(mut self) -> Self {
        self.raised = true;
        self
    }
    /// What it stands for is chosen: for a few quiet buttons in a row.
    pub fn on(mut self, on: bool) -> Self {
        self.on = on;
        self
    }
    pub fn icon(mut self, name: impl Into<super::icons::Mark>) -> Self {
        self.icon = Some(name.into());
        self
    }
    /// Written on the button, after the word. Takes the stored form ("CommandOrControl+K") too.
    pub fn shortcut(mut self, shortcut: impl Into<String>) -> Self {
        self.shortcut = Some(super::shortcut_label(&shortcut.into().replace(' ', "+"))).filter(|s| !s.is_empty());
        self
    }
    /// Runs: a turning mark, and no second press.
    pub fn working(mut self, working: bool) -> Self {
        self.working = working;
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    /// Disabled while there is a reason, which the tooltip then says.
    pub fn blocked(mut self, reason: Option<impl Into<SharedString>>) -> Self {
        if let Some(reason) = reason {
            self.disabled = true;
            self.tip = Some(Tip::new(reason));
        }
        self
    }
    pub fn tip(mut self, tip: impl Into<Tip>) -> Self {
        self.tip = Some(tip.into());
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
    /// Opens a menu under the button; the entries are read when it opens.
    pub fn menu(mut self, entries: impl Fn(&mut Window, &mut App) -> Vec<MenuEntry> + 'static) -> Self {
        self.menu = Some(std::rc::Rc::new(entries));
        self
    }
    pub fn on_click(mut self, click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(click));
        self
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let enabled = !self.disabled && !self.working;
        let focus = focus_of(&self.id, window, cx);
        let ringed = enabled && rings(&focus, self.look, window);
        if let Some(tip) = self.tip.as_ref().filter(|_| ringed && self.look == Look::Rest) {
            tip_by_key(self.id.clone(), tip.clone(), cx);
        }
        let filled = matches!(self.kind, Kind::Primary | Kind::Save | Kind::Danger);
        let (hover, pressed): (fn(StyleRefinement) -> StyleRefinement, fn(StyleRefinement) -> StyleRefinement) = match self.kind {
            Kind::Primary => (|s| s.bg(t::brand_hover()), |s| s.bg(t::brand_pressed())),
            Kind::Save => (|s| s.bg(t::save_hover()), |s| s.bg(t::save_pressed())),
            Kind::Danger => (|s| s.bg(t::red_hover()), |s| s.bg(t::red_pressed())),
            Kind::Secondary if self.raised => (|s| s.bg(t::secondary_raised_hover()), |s| s.bg(t::secondary_raised_pressed())),
            Kind::Secondary => (|s| s.bg(t::secondary_fill_hover()), |s| s.bg(t::secondary_fill_pressed())),
            Kind::Link => (|s| s.text_color(t::link_button_hover()).text_decoration_1(), |s| s.text_color(t::link_button_hover()).text_decoration_1()),
            Kind::Quiet => (|s| s.bg(t::hover()).text_color(t::strong()), |s| s.bg(t::hover_strong()).text_color(t::strong())),
            Kind::QuietDanger => (|s| s.bg(t::wash(t::red_text())), |s| s.bg(t::wash_border(t::red()))),
        };
        let el = div()
            .id(self.id.clone())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .whitespace_nowrap()
            .h(if self.large { t::BUTTON_LARGE } else { t::BUTTON })
            .gap(px(8.))
            .rounded(t::RADIUS_8)
            .type_label()
            .font_weight(t::WEIGHT_BUTTON)
            .px(match self.kind {
                Kind::Link => px(4.),
                Kind::Quiet => px(8.),
                Kind::QuietDanger if !self.raised => px(8.),
                _ if self.large => px(16.),
                _ => px(12.),
            })
            .when(self.full, |d| d.w_full())
            .when(filled, |d| d.border_1().border_color(t::button_edge()).text_color(t::on_fill()))
            .map(|d| match self.kind {
                // The contract's own disabled colour; every other button fades as a whole.
                Kind::Primary if self.disabled => d.bg(t::brand_disabled()).text_color(t::with_alpha(t::on_brand(), 0.5)),
                Kind::Primary => d.bg(t::brand()).text_color(t::on_brand()),
                Kind::Save => d.bg(t::save()),
                Kind::Danger => d.bg(t::red()),
                Kind::Secondary if self.raised => d.bg(t::secondary_raised()).text_color(t::text()),
                Kind::Secondary => d.bg(t::secondary()).text_color(t::text()),
                Kind::Link => d.text_color(t::link_button()),
                Kind::Quiet if self.on => d.bg(t::selected()).text_color(t::strong()),
                Kind::Quiet => d.text_color(t::help()),
                Kind::QuietDanger => d.when(self.raised, |d| d.bg(t::secondary_raised())).text_color(t::red_text()),
            })
            .when(self.disabled && self.kind != Kind::Primary, |d| d.opacity(0.5));
        let mut el = states(el, enabled, self.look, hover, pressed)
            .when(self.working, |d| d.child(spinner(16.)))
            .when_some(self.icon.filter(|_| !self.working), |d, mark| {
                let ink = if self.kind == Kind::Primary { t::on_brand() } else if filled { t::on_fill() } else { t::text() };
                d.child(mark.with_ink(16., ink))
            })
            .child(div().in_middle().child(self.label))
            .when_some(self.shortcut, |d, keys| d.child(div().type_small().when(!filled, |d| d.opacity(0.7)).child(keys)))
            .when(self.menu.is_some(), |d| d.child(icon(super::icons::DOWN, 16.)))
            .when(ringed, |d| d.child(ring(t::RADIUS_8, false)));
        if enabled {
            el = el.track_focus(&focus);
            if let Some(click) = self.on_click {
                el = el.on_click(click);
            }
            if let Some(entries) = self.menu {
                el = with_menu(el, self.id.clone(), move |window, cx| entries(window, cx));
            }
        }
        if let Some(tip) = self.tip {
            el = with_tip(el, self.id, tip);
        }
        probed(el, self.probe)
    }
}

/// A button with an icon only: 32 square, and a tooltip with its name and shortcut.
///
/// `kit::icon_button("pause", icons::PAUSE, "Pause").shortcut("Ctrl+P").on_click(click)`
pub fn icon_button(id: impl Into<ElementId>, name: IconName, label: impl Into<SharedString>) -> IconButton {
    IconButton { id: id.into(), icon: name, tip: Tip::new(label), size: 32., icon_size: 20., on: false, danger: false, filled: false, working: false, disabled: false, look: Look::Rest, probe: None, menu: None, on_click: None }
}

#[derive(IntoElement)]
pub struct IconButton {
    id: ElementId,
    icon: IconName,
    tip: Tip,
    size: f32,
    icon_size: f32,
    on: bool,
    danger: bool,
    filled: bool,
    working: bool,
    disabled: bool,
    look: Look,
    probe: Option<String>,
    menu: Option<Entries>,
    on_click: Option<Click>,
}

impl IconButton {
    /// The button and its icon, when 32 and 20 do not fit.
    pub fn size(mut self, size: f32, icon: f32) -> Self {
        (self.size, self.icon_size) = (size, icon);
        self
    }
    /// What it switches is on.
    pub fn on(mut self, on: bool) -> Self {
        self.on = on;
        self
    }
    /// Ends, removes or deletes something.
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
    /// With a surface of its own, for tools that lie on a card.
    pub fn filled(mut self) -> Self {
        self.filled = true;
        self
    }
    pub fn working(mut self, working: bool) -> Self {
        self.working = working;
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    /// Disabled while there is a reason, which the tooltip then says under the name.
    pub fn blocked(mut self, reason: Option<impl Into<SharedString>>) -> Self {
        if let Some(reason) = reason {
            self.disabled = true;
            self.tip = self.tip.line(reason);
        }
        self
    }
    pub fn shortcut(mut self, shortcut: impl Into<String>) -> Self {
        self.tip = self.tip.shortcut(shortcut);
        self
    }
    /// A second, muted line in the tooltip.
    pub fn line(mut self, text: impl Into<SharedString>) -> Self {
        self.tip = self.tip.line(text);
        self
    }
    /// On which side the tooltip shows; above by itself.
    pub fn tip_side(mut self, side: super::Side) -> Self {
        self.tip = self.tip.side(side);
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
    /// Opens a menu under the button; the entries are read when it opens.
    pub fn menu(mut self, entries: impl Fn(&mut Window, &mut App) -> Vec<MenuEntry> + 'static) -> Self {
        self.menu = Some(std::rc::Rc::new(entries));
        self
    }
    pub fn on_click(mut self, click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(click));
        self
    }
}

impl RenderOnce for IconButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let enabled = !self.disabled && !self.working;
        let focus = focus_of(&self.id, window, cx);
        let ringed = enabled && rings(&focus, self.look, window);
        if ringed && self.look == Look::Rest {
            tip_by_key(self.id.clone(), self.tip.clone(), cx);
        }
        let open = self.menu.is_some() && super::menu_is_open(&self.id, cx);
        let (hover, pressed): (fn(StyleRefinement) -> StyleRefinement, fn(StyleRefinement) -> StyleRefinement) = if self.danger {
            (|s| s.bg(t::wash(t::red_text())), |s| s.bg(t::wash_border(t::red())))
        } else {
            (|s| s.bg(t::hover()).text_color(t::strong()), |s| s.bg(t::hover_strong()).text_color(t::strong()))
        };
        let el = div()
            .id(self.id.clone())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(self.size))
            .rounded(t::RADIUS_8)
            .text_color(if self.danger { t::red_text() } else if self.on || open { t::strong() } else { t::help() })
            .when(self.filled, |d| d.bg(t::secondary_raised()))
            .when(self.on || open, |d| d.bg(t::selected()))
            .when(self.disabled, |d| d.opacity(0.4));
        let mut el = states(el, enabled, self.look, hover, pressed)
            .child(if self.working { spinner(self.icon_size) } else { icon(self.icon, self.icon_size).into_any_element() })
            .when(ringed, |d| d.child(ring(t::RADIUS_8, false)));
        if enabled {
            el = el.track_focus(&focus);
            if let Some(click) = self.on_click {
                el = el.on_click(click);
            }
            if let Some(entries) = self.menu {
                el = with_menu(el, self.id.clone(), move |window, cx| entries(window, cx));
            }
        }
        probed(with_tip(el, self.id, self.tip), self.probe)
    }
}
