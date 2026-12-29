//! What lies over the window: tooltips, menus and dialogs.
//!
//! The controls only note where they are and what they want to show. The shell puts
//! [`layers`] at the end of the window, which draws it all over the page once every
//! control has its place. Only the main window has layers; the overlay does not use them.
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::base::FocusTrapElement as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{Button, floating, icon, icons, keys};
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::probe::probe;

type Act = Rc<dyn Fn(&mut Window, &mut App)>;
type Entries = Rc<dyn Fn(&mut Window, &mut App) -> Vec<MenuEntry>>;

/// How long the pointer rests on a control before its tooltip shows, and how long after one
/// tooltip the next shows at once.
const TIP_AFTER: Duration = Duration::from_millis(350);
const TIP_WARM: Duration = Duration::from_millis(400);
/// Nothing that floats comes closer to the edge of the window.
const MARGIN: f32 = 8.;

#[derive(Default)]
struct Layers {
    /// Where the controls that own something are, in this frame.
    owners: HashMap<ElementId, Bounds<Pixels>>,
    tip: Option<OpenTip>,
    tip_left: Option<Instant>,
    /// The tooltip of the control the keyboard is on.
    tip_by_key: Option<(ElementId, Tip)>,
    /// Whose tooltip that was in the frame before.
    tip_by_key_before: Option<ElementId>,
    /// A still shows this one without a pointer.
    forced_tip: Option<ElementId>,
    turn: u64,
    menu: Option<OpenMenu>,
    dialogs: Vec<OpenDialog>,
    suspended: Option<Vec<OpenDialog>>,
}

impl Global for Layers {}

fn quit_dialog(key: &str) -> bool {
    matches!(key, "close-app" | "code-quit")
}

fn restrict_dialogs<T>(
    shown: &mut Vec<T>,
    suspended: &mut Option<Vec<T>>,
    locked: bool,
    key: impl Fn(&T) -> &str,
) -> bool {
    if locked == suspended.is_some() { return false; }
    if locked {
        let (kept, held) = std::mem::take(shown).into_iter()
            .partition(|dialog| quit_dialog(key(dialog)));
        *shown = kept;
        *suspended = Some(held);
    } else if let Some(mut held) = suspended.take() {
        held.append(shown);
        *shown = held;
    }
    true
}

#[cfg(test)]
mod permission_tests {
    use super::restrict_dialogs;

    #[test]
    fn keep_quit_available_and_restore_drafts_under_it_once() {
        let mut open = vec!["edit", "code-file", "close-app"];
        let mut held = None;
        assert!(restrict_dialogs(&mut open, &mut held, true, |key| *key));
        assert_eq!(open, ["close-app"]);
        assert!(!restrict_dialogs(&mut open, &mut held, true, |key| *key));
        open.pop();
        open.push("code-quit");
        assert!(restrict_dialogs(&mut open, &mut held, false, |key| *key));
        assert_eq!(open, ["edit", "code-file", "code-quit"]);
        assert!(!restrict_dialogs(&mut open, &mut held, false, |key| *key));
        assert!(held.is_none());
    }
}

/// Hide drafts without invoking their close handlers. The permission page
/// keeps the ordinary quit confirmations for a paused session or terminals.
pub(crate) fn restrict_to_quit(locked: bool, cx: &mut App) -> bool {
    let layers = cx.default_global::<Layers>();
    if !restrict_dialogs(&mut layers.dialogs, &mut layers.suspended, locked, |d| &d.key) {
        return false;
    }
    layers.menu = None;
    layers.tip = None;
    layers.tip_by_key = None;
    layers.dialogs.is_empty()
}

/// Called by the shell before anything of a frame is built.
pub fn begin_frame(cx: &mut App) {
    let layers = cx.default_global::<Layers>();
    layers.owners.clear();
    layers.tip_by_key_before = layers.tip_by_key.take().map(|(id, _)| id);
    for dialog in &mut layers.dialogs {
        dialog.wanted = !dialog.by_state;
    }
}

fn note_owner(id: ElementId, bounds: Bounds<Pixels>, cx: &mut App) {
    cx.default_global::<Layers>().owners.insert(id, bounds);
}

// ---------- placing ----------

/// On which side of its owner something shows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Side {
    #[default]
    Above,
    Below,
    Right,
    Left,
}

/// Where something of `size` goes: on the wished side of `owner`, on the other one when there is
/// no room, centred on it, and never over the edge of the window.
fn place(owner: Bounds<Pixels>, size: Size<Pixels>, window: Size<Pixels>, side: Side, gap: f32) -> (Point<Pixels>, Side) {
    let (gap, margin) = (px(gap), px(MARGIN));
    let side = match side {
        Side::Above if owner.top() - gap - size.height < margin => Side::Below,
        Side::Below if owner.bottom() + gap + size.height > window.height - margin => Side::Above,
        Side::Right if owner.right() + gap + size.width > window.width - margin => Side::Left,
        Side::Left if owner.left() - gap - size.width < margin => Side::Right,
        side => side,
    };
    let at = match side {
        Side::Above => point(owner.center().x - size.width / 2., owner.top() - gap - size.height),
        Side::Below => point(owner.center().x - size.width / 2., owner.bottom() + gap),
        Side::Right => point(owner.right() + gap, owner.center().y - size.height / 2.),
        Side::Left => point(owner.left() - gap - size.width, owner.center().y - size.height / 2.),
    };
    let inside = |at: Pixels, size: Pixels, window: Pixels| at.min(window - margin - size).max(margin).round();
    (point(inside(at.x, size.width, window.width), inside(at.y, size.height, window.height)), side)
}

/// A menu hangs under its owner at the left edge, or stands on it when there is more room above.
/// Also says how high it may be.
fn place_menu(owner: Bounds<Pixels>, size: Size<Pixels>, window: Size<Pixels>, gap: f32) -> (Point<Pixels>, Pixels) {
    let (gap, margin) = (px(gap), px(MARGIN));
    let below = window.height - margin - owner.bottom() - gap;
    let above = owner.top() - gap - margin;
    let x = owner.left().min(window.width - margin - size.width).max(margin).round();
    if size.height <= below || below >= above {
        (point(x, (owner.bottom() + gap).round()), below)
    } else {
        let height = size.height.min(above);
        (point(x, (owner.top() - gap - height).round()), above)
    }
}

// ---------- tooltip ----------

/// What a tooltip says: a name, its shortcut, a second line. Any text can be used where one is
/// asked for. `Tip::new("Pause").shortcut("Ctrl+P").line("Listening stops.").side(Side::Right)`
#[derive(Clone)]
pub struct Tip {
    name: SharedString,
    shortcut: Option<String>,
    line: Option<SharedString>,
    side: Side,
}

impl Tip {
    pub fn new(name: impl Into<SharedString>) -> Self {
        Self { name: name.into(), shortcut: None, line: None, side: Side::Above }
    }
    pub fn shortcut(mut self, shortcut: impl Into<String>) -> Self {
        self.shortcut = Some(shortcut.into()).filter(|s| !s.trim().is_empty());
        self
    }
    pub fn line(mut self, text: impl Into<SharedString>) -> Self {
        self.line = Some(text.into());
        self
    }
    pub fn side(mut self, side: Side) -> Self {
        self.side = side;
        self
    }
}

impl From<&str> for Tip {
    fn from(text: &str) -> Self {
        Self::new(text.to_string())
    }
}
impl From<String> for Tip {
    fn from(text: String) -> Self {
        Self::new(text)
    }
}
impl From<SharedString> for Tip {
    fn from(text: SharedString) -> Self {
        Self::new(text)
    }
}

struct OpenTip {
    owner: ElementId,
    tip: Tip,
    shown: bool,
}

/// Gives an element a tooltip. The kit's controls have `.tip(..)` for this.
pub fn with_tip(el: Stateful<Div>, id: impl Into<ElementId>, tip: impl Into<Tip>) -> Stateful<Div> {
    let (id, tip): (ElementId, Tip) = (id.into(), tip.into());
    let (owner, forced) = (id.clone(), tip.clone());
    let pressed = id.clone();
    el.relative()
        .on_hover(move |inside, window, cx| if *inside { tip_wait(id.clone(), tip.clone(), window, cx) } else { tip_hide(&id, window, cx) })
        .capture_any_mouse_down(move |_, window, cx| tip_hide(&pressed, window, cx))
        .child(
            canvas(
                move |bounds, _, cx| {
                    note_owner(owner.clone(), bounds, cx);
                    let layers = cx.global_mut::<Layers>();
                    if layers.forced_tip.as_ref() == Some(&owner) {
                        layers.tip = Some(OpenTip { owner, tip: forced, shown: true });
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
}

/// If the tooltip that shows, or is about to, belongs to a control whose name begins like this. A
/// view that is kept between frames must be built while it does: a tooltip asks in every frame
/// where its control is.
pub(crate) fn tip_is_of(name: &str, cx: &App) -> bool {
    let Some(layers) = cx.try_global::<Layers>() else { return false };
    let owners = [layers.tip.as_ref().map(|tip| &tip.owner), layers.tip_by_key.as_ref().map(|(id, _)| id), layers.tip_by_key_before.as_ref()];
    owners.into_iter().flatten().any(|owner| owner.to_string().starts_with(name))
}

/// Shows the tooltip of the control the keyboard is on. Called while that control is drawn.
pub(crate) fn tip_by_key(id: ElementId, tip: Tip, cx: &mut App) {
    cx.default_global::<Layers>().tip_by_key = Some((id, tip));
}

/// Shows the tooltip of this control without a pointer, for a still.
pub fn force_tip(id: impl Into<ElementId>, cx: &mut App) {
    cx.default_global::<Layers>().forced_tip = Some(id.into());
}

fn tip_wait(owner: ElementId, tip: Tip, window: &mut Window, cx: &mut App) {
    let layers = cx.default_global::<Layers>();
    let warm = layers.tip_left.is_some_and(|at| at.elapsed() < TIP_WARM);
    layers.turn += 1;
    let turn = layers.turn;
    layers.tip = Some(OpenTip { owner, tip, shown: warm });
    if warm {
        window.refresh();
        return;
    }
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(TIP_AFTER).await;
        let _ = handle.update(cx, |_, window, cx| {
            let layers = cx.default_global::<Layers>();
            if layers.turn == turn {
                if let Some(tip) = layers.tip.as_mut() {
                    tip.shown = true;
                    window.refresh();
                }
            }
        });
    })
    .detach();
}

fn tip_hide(owner: &ElementId, window: &mut Window, cx: &mut App) {
    let layers = cx.default_global::<Layers>();
    if layers.tip.as_ref().is_some_and(|tip| tip.owner == *owner) {
        if layers.tip.take().is_some_and(|tip| tip.shown) {
            layers.tip_left = Some(Instant::now());
        }
        window.refresh();
    }
}

fn tip_box(tip: &Tip) -> Div {
    div()
        .max_w(px(220.))
        .px(px(12.))
        .py(px(8.))
        .flex()
        .flex_col()
        .gap(px(2.))
        .rounded(t::RADIUS_8)
        .bg(t::menu())
        .border_1()
        .border_color(t::divider())
        .shadow(floating())
        .font_family(t::FONT)
        .type_label()
        .text_color(t::text())
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(div().min_w_0().child(tip.name.clone()))
                .when_some(tip.shortcut.clone(), |d, shortcut| d.child(keys(&shortcut))),
        )
        .when_some(tip.line.clone(), |d, line| d.child(div().type_small().text_color(t::help()).child(line)))
}

/// The little triangle between a tooltip and its owner.
fn arrow(owner: Bounds<Pixels>, tip: Bounds<Pixels>, side: Side, window: &mut Window) {
    const HALF: f32 = 6.;
    const OUT: f32 = 5.;
    let x = owner.center().x.max(tip.left() + px(14.)).min(tip.right() - px(14.));
    let y = owner.center().y.max(tip.top() + px(14.)).min(tip.bottom() - px(14.));
    // One pixel inside the box, so that its edge does not cut the triangle off.
    let (a, b, c) = match side {
        Side::Above => (point(x - px(HALF), tip.bottom() - px(1.)), point(x + px(HALF), tip.bottom() - px(1.)), point(x, tip.bottom() + px(OUT))),
        Side::Below => (point(x - px(HALF), tip.top() + px(1.)), point(x + px(HALF), tip.top() + px(1.)), point(x, tip.top() - px(OUT))),
        Side::Right => (point(tip.left() + px(1.), y - px(HALF)), point(tip.left() + px(1.), y + px(HALF)), point(tip.left() - px(OUT), y)),
        Side::Left => (point(tip.right() - px(1.), y - px(HALF)), point(tip.right() - px(1.), y + px(HALF)), point(tip.right() + px(OUT), y)),
    };
    let mut path = PathBuilder::fill();
    path.move_to(a);
    path.line_to(b);
    path.line_to(c);
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, t::menu());
    }
}

// ---------- menu ----------

/// A part of a menu: a row, a line between groups, or a muted heading.
#[derive(Clone)]
pub enum MenuEntry {
    Row(MenuRow),
    Separator,
    Heading(SharedString),
}

/// A menu can outlive the data it was built from. Check the original target
/// again after the menu closes, before dispatching any of its commands.
pub fn guarded_menu(mut entries: Vec<MenuEntry>, valid: impl Fn(&mut App) -> bool + 'static) -> Vec<MenuEntry> {
    let valid = Rc::new(valid);
    for entry in &mut entries {
        if let MenuEntry::Row(row) = entry && let Some(run) = row.pick.take() {
            let valid = valid.clone();
            row.pick = Some(Rc::new(move |window, cx| {
                if valid(cx) { run(window, cx); }
            }));
        }
    }
    entries
}

impl From<MenuRow> for MenuEntry {
    fn from(row: MenuRow) -> Self {
        Self::Row(row)
    }
}

/// `kit::menu_row("Remove workspace").icon(icons::DELETE).danger().on_pick(|window, cx| ..)`
pub fn menu_row(label: impl Into<SharedString>) -> MenuRow {
    MenuRow { label: label.into(), icon: None, hint: None, danger: false, checked: false, reason: None, disabled: false, probe: None, pick: None }
}

/// The line between two groups of a menu.
pub fn menu_separator() -> MenuEntry {
    MenuEntry::Separator
}

#[derive(Clone)]
pub struct MenuRow {
    label: SharedString,
    icon: Option<icons::Mark>,
    hint: Option<SharedString>,
    danger: bool,
    checked: bool,
    reason: Option<SharedString>,
    disabled: bool,
    probe: Option<String>,
    pick: Option<Act>,
}

impl MenuRow {
    /// At the right end.
    pub fn icon(mut self, name: impl Into<icons::Mark>) -> Self {
        self.icon = Some(name.into());
        self
    }
    /// Muted, at the right end: a shortcut or a value.
    pub fn hint(mut self, text: impl Into<SharedString>) -> Self {
        self.hint = Some(text.into());
        self
    }
    /// Red. The last row of its menu, behind a separator.
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
    /// The one that is chosen now.
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    /// Disabled while there is a reason, which its tooltip says.
    pub fn blocked(mut self, reason: Option<impl Into<SharedString>>) -> Self {
        self.reason = reason.map(Into::into);
        self.disabled = self.disabled || self.reason.is_some();
        self
    }
    pub fn probe(mut self, name: impl Into<String>) -> Self {
        self.probe = Some(name.into());
        self
    }
    pub fn on_pick(mut self, pick: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.pick = Some(Rc::new(pick));
        self
    }
}

struct OpenMenu {
    owner: ElementId,
    entries: Vec<MenuEntry>,
    /// `None`: as wide as its owner.
    width: Option<f32>,
    /// The row the pointer or the keyboard is on.
    at: Option<usize>,
    typed: String,
    typed_at: Instant,
    focus: FocusHandle,
    back: Option<FocusHandle>,
    scroll: ScrollHandle,
    /// It had the focus; a menu that lost it closes.
    held: bool,
}

/// Gives an element a menu that a click (or Enter) opens under it, 220 wide.
pub fn with_menu(el: Stateful<Div>, id: ElementId, entries: impl Fn(&mut Window, &mut App) -> Vec<MenuEntry> + 'static) -> Stateful<Div> {
    menu_on(el, id, Some(220.), Rc::new(entries))
}

/// The same, as wide as the element: for selects.
pub fn with_menu_as_wide(el: Stateful<Div>, id: ElementId, entries: impl Fn(&mut Window, &mut App) -> Vec<MenuEntry> + 'static) -> Stateful<Div> {
    menu_on(el, id, None, Rc::new(entries))
}

fn menu_on(el: Stateful<Div>, id: ElementId, width: Option<f32>, entries: Entries) -> Stateful<Div> {
    let owner = id.clone();
    el.relative()
        .on_click(move |_, window, cx| {
            if menu_is_open(&id, cx) {
                close_menu(window, cx);
            } else {
                let entries = entries(window, cx);
                open_menu(id.clone(), width, entries, window, cx);
            }
        })
        .child(canvas(move |bounds, _, cx| note_owner(owner, bounds, cx), |_, _, _, _| {}).absolute().top_0().left_0().size_full())
}

/// Opens a menu under the element with this id, which must have been drawn with [`with_menu`],
/// [`with_tip`] or [`anchor`].
pub fn open_menu(owner: ElementId, width: Option<f32>, entries: Vec<MenuEntry>, window: &mut Window, cx: &mut App) {
    if cx.default_global::<Layers>().suspended.is_some() { return; }
    close_menu(window, cx);
    let by_key = window.last_input_was_keyboard();
    let chosen = entries.iter().position(|e| matches!(e, MenuEntry::Row(row) if row.checked));
    let at = chosen.or_else(|| by_key.then(|| step(&entries, None, 1)).flatten());
    let focus = cx.focus_handle();
    let back = window.focused(cx);
    window.focus(&focus, cx);
    let scroll = ScrollHandle::new();
    if let Some(at) = at {
        scroll.scroll_to_item(at);
    }
    let layers = cx.default_global::<Layers>();
    layers.tip = None;
    layers.menu = Some(OpenMenu { owner, entries, width, at, typed: String::new(), typed_at: Instant::now(), focus, back, scroll, held: false });
    window.refresh();
}

/// Notes where an element is, so that a menu can open under it.
pub fn anchor(id: impl Into<ElementId>) -> impl IntoElement {
    let id = id.into();
    canvas(move |bounds, _, cx| note_owner(id, bounds, cx), |_, _, _, _| {}).absolute().top_0().left_0().size_full()
}

pub fn has_menu(cx: &App) -> bool {
    cx.try_global::<Layers>().is_some_and(|layers| layers.menu.is_some())
}

pub fn menu_is_open(owner: &ElementId, cx: &App) -> bool {
    cx.try_global::<Layers>().and_then(|l| l.menu.as_ref()).is_some_and(|menu| menu.owner == *owner)
}

/// Closes the open menu, if any, and gives the focus back.
pub fn close_menu(window: &mut Window, cx: &mut App) {
    if let Some(menu) = cx.default_global::<Layers>().menu.take() {
        if let Some(back) = menu.back {
            window.focus(&back, cx);
        }
        window.refresh();
    }
}

/// The next row that can be picked, in one direction, round the end.
fn step(entries: &[MenuEntry], from: Option<usize>, by: isize) -> Option<usize> {
    let count = entries.len() as isize;
    let mut at = from.map(|n| n as isize).unwrap_or(if by > 0 { -1 } else { count });
    for _ in 0..count {
        at = (at + by).rem_euclid(count);
        if matches!(&entries[at as usize], MenuEntry::Row(row) if !row.disabled) {
            return Some(at as usize);
        }
    }
    None
}

/// The row that starts with what was typed, from the one after `from` on.
fn typed_row(entries: &[MenuEntry], from: Option<usize>, typed: &str) -> Option<usize> {
    let start = from.map(|n| if typed.chars().count() > 1 { n } else { n + 1 }).unwrap_or(0);
    (0..entries.len())
        .map(|n| (start + n) % entries.len())
        .find(|n| matches!(&entries[*n], MenuEntry::Row(row) if !row.disabled && row.label.to_lowercase().starts_with(typed)))
}

fn menu_key(event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
    let key = &event.keystroke;
    if key.modifiers.control || key.modifiers.alt || key.modifiers.platform {
        return;
    }
    let Some(menu) = cx.default_global::<Layers>().menu.as_mut() else { return };
    match key.key.as_str() {
        "down" => menu.at = step(&menu.entries, menu.at, 1),
        "up" => menu.at = step(&menu.entries, menu.at, -1),
        "home" => menu.at = step(&menu.entries, None, 1),
        "end" => menu.at = step(&menu.entries, None, -1),
        "enter" | "space" => {
            if let Some(at) = menu.at {
                pick(at, window, cx);
            }
            cx.stop_propagation();
            return;
        }
        "escape" => {
            close_menu(window, cx);
            cx.stop_propagation();
            return;
        }
        letter if letter.chars().count() == 1 => {
            if menu.typed_at.elapsed() > Duration::from_millis(800) {
                menu.typed.clear();
            }
            menu.typed.push_str(&key.key_char.clone().unwrap_or_else(|| letter.to_string()).to_lowercase());
            menu.typed_at = Instant::now();
            menu.at = typed_row(&menu.entries, menu.at, &menu.typed).or(menu.at);
        }
        _ => return,
    }
    if let Some(at) = menu.at {
        menu.scroll.scroll_to_item(at);
    }
    cx.stop_propagation();
    window.refresh();
}

fn pick(at: usize, window: &mut Window, cx: &mut App) {
    let picked = cx.default_global::<Layers>().menu.as_ref().and_then(|menu| match menu.entries.get(at) {
        Some(MenuEntry::Row(row)) if !row.disabled => Some(row.pick.clone()),
        _ => None,
    });
    let Some(act) = picked else { return };
    close_menu(window, cx);
    if let Some(act) = act {
        act(window, cx);
    }
}

fn menu_box(menu: &OpenMenu, width: Pixels, highest: Pixels) -> impl IntoElement + use<> {
    menu_panel(&menu.entries, menu.at)
        .w(width)
        .max_h(highest)
        .overflow_y_scroll()
        .track_scroll(&menu.scroll)
        .track_focus(&menu.focus)
        .on_key_down(menu_key)
        .occlude()
        .on_mouse_down_out(|event, window, cx| {
            // A press on the owner is its own click, which closes the menu on release. The focus has
            // to stay in the menu until then: one that lost it is gone, and the click opens it again.
            let on_owner = cx.try_global::<Layers>().is_some_and(|l| l.menu.as_ref().and_then(|m| l.owners.get(&m.owner)).is_some_and(|b| b.contains(&event.position)));
            if on_owner && event.button == MouseButton::Left {
                window.prevent_default();
            } else {
                close_menu(window, cx);
            }
        })
}

fn menu_panel(entries: &[MenuEntry], at: Option<usize>) -> Stateful<Div> {
    div()
        .id("menu")
        .flex()
        .flex_col()
        .p(px(7.))
        .rounded(t::RADIUS_8)
        .bg(t::menu())
        .border_1()
        .border_color(t::divider())
        .shadow(floating())
        .font_family(t::FONT)
        .type_label()
        .children(entries.iter().cloned().enumerate().map(|(n, entry)| match entry {
            MenuEntry::Separator => div().flex_none().mx(px(8.)).my(px(8.)).h(px(1.)).bg(t::divider()).into_any_element(),
            MenuEntry::Heading(text) => div().flex_none().px(px(8.)).pt(px(8.)).pb(px(4.)).type_small().text_color(t::muted()).child(text).into_any_element(),
            MenuEntry::Row(row) => menu_row_el(n, row, at == Some(n)),
        }))
}

fn menu_row_el(n: usize, row: MenuRow, here: bool) -> AnyElement {
    let enabled = !row.disabled;
    let ink = if row.danger { t::red_text() } else { t::text() };
    let el = div()
        .id(("menu-row", n))
        .relative()
        .flex_none()
        .w_full()
        .h(t::MENU_ROW)
        .px(px(8.))
        .flex()
        .items_center()
        .gap(px(8.))
        .rounded(t::RADIUS_4)
        .font_weight(t::WEIGHT_ROW)
        .text_color(ink)
        .when(here && enabled, |d| if row.danger { d.bg(t::wash(t::red_text())) } else { d.bg(t::hover_strong()).text_color(t::strong()) })
        .when(enabled, |d| d.cursor_pointer())
        .when(!enabled, |d| d.text_color(t::with_alpha(ink, 0.4)))
        .on_mouse_move(move |_, window, cx| {
            if let Some(menu) = cx.default_global::<Layers>().menu.as_mut() {
                if menu.at != Some(n) {
                    menu.at = Some(n);
                    window.refresh();
                }
            }
        })
        .when(enabled, |d| d.on_click(move |_, window, cx| pick(n, window, cx)))
        .child(div().flex_1().min_w_0().cut().in_middle().child(row.label))
        .when_some(row.hint, |d, hint| d.child(super::small(hint)))
        .when(row.checked, |d| d.child(icon(icons::CHECK, 16.).flex_none()))
        .when_some(row.icon.filter(|_| !row.checked), |d, mark| d.child(mark.element(16.)))
        .when_some(row.probe, |d, name| d.child(probe(name)));
    match row.reason {
        Some(reason) => with_tip(el, ("menu-row", n), Tip::new(reason).side(Side::Right)).into_any_element(),
        None => el.into_any_element(),
    }
}

// ---------- dialog ----------

/// A dialog: title, one sentence, content, and a footer with two equal buttons.
///
/// ```ignore
/// kit::open_dialog("remove", window, cx, move |_, _| {
///     kit::dialog("Remove acme-tools?")
///         .sentence("The workspace leaves this PC. Nothing changes on GitHub.")
///         .cancel("Keep it")
///         .action(kit::button("remove", "Remove").danger().on_click(remove()))
/// });
/// ```
pub fn dialog(title: impl Into<SharedString>) -> Dialog {
    Dialog { title: title.into(), sentence: None, body: None, cancel: Some("Cancel".into()), action: None, width: f32::from(t::DIALOG), room: None, done: false, first: None, on_close: None }
}

pub struct Dialog {
    title: SharedString,
    sentence: Option<SharedString>,
    body: Option<AnyElement>,
    cancel: Option<SharedString>,
    action: Option<Button>,
    width: f32,
    room: Option<Pixels>,
    /// One button alone, at the right.
    done: bool,
    first: Option<FocusHandle>,
    on_close: Option<Act>,
}

impl Dialog {
    pub fn sentence(mut self, text: impl Into<SharedString>) -> Self {
        self.sentence = Some(text.into());
        self
    }
    /// What lies between the sentence and the footer. It scrolls when the window is too low.
    pub fn body(mut self, el: impl IntoElement) -> Self {
        self.body = Some(el.into_any_element());
        self
    }
    /// The word on the harmless button, "Cancel" by itself.
    pub fn cancel(mut self, label: impl Into<SharedString>) -> Self {
        self.cancel = Some(label.into());
        self
    }
    /// A dialog whose rows do their work at once: one button at the right that closes it.
    pub fn done(mut self, label: impl Into<SharedString>) -> Self {
        self.done = true;
        self.cancel(label)
    }
    /// The main action. Its click closes nothing by itself: call [`close_dialog`], or change the
    /// state the dialog stands for.
    pub fn action(mut self, button: Button) -> Self {
        self.action = Some(button);
        self
    }
    /// Wider than 480, for lists.
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }
    /// As much room for the body as it gets, whatever it holds. For a body that is read while the
    /// dialog is open: its buttons do not move away from under the pointer when the list arrives.
    pub fn room(mut self, height: Pixels) -> Self {
        self.room = Some(height);
        self
    }
    /// What has the focus at first: the handle of a field. Otherwise the dialog itself, so that
    /// Tab goes to its first control.
    pub fn focus_first(mut self, handle: FocusHandle) -> Self {
        self.first = Some(handle);
        self
    }
    /// Also runs on Esc, the scrim, the close button and Cancel.
    pub fn on_close(mut self, close: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(close));
        self
    }
}

type BuildDialog = Rc<dyn Fn(&mut Window, &mut App) -> Dialog>;

struct OpenDialog {
    key: SharedString,
    build: BuildDialog,
    focus: FocusHandle,
    back: Option<FocusHandle>,
    scroll: ScrollHandle,
    on_close: Option<Act>,
    /// It stands for a state of the page and goes when the page stops asking for it.
    by_state: bool,
    wanted: bool,
}

/// Opens a dialog over everything, until [`close_dialog`] or the person closes it. `build` runs
/// for every frame, after the page is drawn, so it can read the view.
pub fn open_dialog(key: impl Into<SharedString>, window: &mut Window, cx: &mut App, build: impl Fn(&mut Window, &mut App) -> Dialog + 'static) {
    add_dialog(key.into(), Rc::new(build), false, window, cx);
}

/// A dialog that stands for a state: call it in every frame of the page with whether it is open.
/// Give it an `on_close` that changes the state.
pub fn dialog_when(open: bool, key: impl Into<SharedString>, window: &mut Window, cx: &mut App, build: impl Fn(&mut Window, &mut App) -> Dialog + 'static) {
    if open {
        add_dialog(key.into(), Rc::new(build), true, window, cx);
    }
}

fn add_dialog(key: SharedString, build: BuildDialog, by_state: bool, window: &mut Window, cx: &mut App) {
    let layers = cx.default_global::<Layers>();
    if layers.suspended.is_some() && !quit_dialog(&key) { return; }
    if let Some(open) = layers.dialogs.iter_mut().find(|d| d.key == key) {
        open.build = build;
        open.wanted = true;
        return;
    }
    let focus = cx.focus_handle();
    let back = window.focused(cx);
    let layers = cx.default_global::<Layers>();
    layers.tip = None;
    layers.menu = None;
    layers.dialogs.push(OpenDialog { key: key.clone(), build: build.clone(), focus: focus.clone(), back, scroll: ScrollHandle::new(), on_close: None, by_state, wanted: true });
    // After the page is built: the builder may read the view that asked for the dialog.
    window.defer(cx, move |window, cx| {
        if !cx.default_global::<Layers>().dialogs.iter().any(|d| d.key == key) { return; }
        let first = build(window, cx).first.unwrap_or(focus);
        window.focus(&first, cx);
        refresh_dialog(window);
    });
}

// A modal can open or close without a native input event. An idle Metal
// display link can leave both the modal and the restored view unpainted.
// Schedule a single display pass for this transition, never a polling loop.
fn refresh_dialog(window: &mut Window) {
    window.refresh();
    #[cfg(target_os = "macos")]
    crate::win::request_display(window);
}

/// Closes a dialog of [`open_dialog`] without running its `on_close`.
pub fn close_dialog(key: &str, window: &mut Window, cx: &mut App) {
    let dialogs = &mut cx.default_global::<Layers>().dialogs;
    if let Some(at) = dialogs.iter().position(|d| d.key == key) {
        let gone = dialogs.remove(at);
        if let Some(back) = gone.back {
            window.focus(&back, cx);
        }
        refresh_dialog(window);
    }
}

/// Moves what lies in the dialog on top, as the wheel does. Says whether there was one that moved.
pub(super) fn scroll_dialog(by: Pixels, window: &mut Window, cx: &mut App) -> bool {
    let Some(scroll) = cx.try_global::<Layers>().and_then(|l| l.dialogs.last()).map(|d| d.scroll.clone()) else { return false };
    let at = scroll.offset();
    let to = (at.y + by).clamp(-scroll.max_offset().y, px(0.));
    if to != at.y {
        scroll.set_offset(point(at.x, to));
        window.refresh();
    }
    to != at.y
}

pub fn dialog_is_open(cx: &App) -> bool {
    cx.try_global::<Layers>().is_some_and(|l| !l.dialogs.is_empty())
}

/// What Esc, the scrim and Cancel do.
fn dismiss(key: &SharedString, window: &mut Window, cx: &mut App) {
    let found = cx.default_global::<Layers>().dialogs.iter().find(|d| d.key == *key).map(|d| (d.on_close.clone(), d.by_state));
    let Some((on_close, by_state)) = found else { return };
    if !by_state {
        close_dialog(key, window, cx);
    }
    if let Some(act) = on_close {
        act(window, cx);
    }
}

/// Esc: closes what lies on top. Says whether there was anything.
pub fn escape(window: &mut Window, cx: &mut App) -> bool {
    let Some(layers) = cx.try_global::<Layers>() else { return false };
    if layers.menu.is_some() {
        close_menu(window, cx);
        return true;
    }
    let Some(key) = layers.dialogs.last().map(|d| d.key.clone()) else { return false };
    dismiss(&key, window, cx);
    true
}

fn dialog_card(key: SharedString, dialog: Dialog, scroll: &ScrollHandle, width: f32, highest: Pixels) -> impl IntoElement + use<> {
    let (on_x, on_cancel) = (key.clone(), key);
    let footer = dialog.action.is_some() || dialog.cancel.is_some();
    div()
        .id("dialog")
        .relative()
        .w(px(width))
        .max_h(highest)
        .flex()
        .flex_col()
        .rounded(t::RADIUS_12)
        .bg(t::card())
        .border_1()
        .border_color(t::border())
        .shadow(floating())
        .type_label()
        .text_color(t::text())
        .child(probe("dialog"))
        // A press in the dialog is not a press on the scrim.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .flex_none()
                .px(px(24.))
                .pt(px(24.))
                .pb(px(16.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(div().pr(px(32.)).type_title().text_color(t::strong()).child(dialog.title))
                .when_some(dialog.sentence, |d, text| d.child(super::help(text))),
        )
        .when_some(dialog.body, |d, body| {
            d.child(
                div()
                    .relative()
                    .map(|d| match dialog.room {
                        // Lower only where the window is.
                        Some(room) => d.h(room),
                        None => d.flex_1(),
                    })
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(div().id("dialog-body").flex_1().min_h_0().overflow_y_scroll().track_scroll(scroll).px(px(24.)).pb(px(8.)).child(body))
                    .child(super::scrollbar("dialog-body".into(), scroll)),
            )
        })
        .when(footer, |d| {
            d.child(
                div()
                    .flex_none()
                    .px(px(24.))
                    .pt(px(16.))
                    .pb(px(24.))
                    .flex()
                    .gap(px(8.))
                    .when(dialog.done, |d| d.justify_end())
                    .when_some(dialog.cancel, |d, label| {
                        let close = super::button("dialog-cancel", label).large().raised().probe("dialogCancel").on_click(move |_, window, cx| dismiss(&on_cancel, window, cx));
                        d.child(if dialog.done { div().flex_none().child(close) } else { div().flex_1().min_w_0().child(close.full()) })
                    })
                    .when_some(dialog.action, |d, action| d.child(div().flex_1().min_w_0().child(action.large().full().raised()))),
            )
        })
        .child(div().absolute().top(px(19.)).right(px(16.)).child(super::icon_button("dialog-close", icons::CLOSE, "Close").shortcut("Esc").on_click(move |_, window, cx| dismiss(&on_x, window, cx))))
}

fn dialog_box(key: SharedString, dialog: Dialog, focus: &FocusHandle, scroll: &ScrollHandle, window: &Window) -> impl IntoElement + use<> {
    let size = window.viewport_size();
    let on_scrim = key.clone();
    let width = dialog.width.min(f32::from(size.width) - 80.);
    div()
        .id("dialog-layer")
        .size_full()
        .occlude()
        .bg(t::scrim())
        .font_family(t::FONT)
        .flex()
        .items_center()
        .justify_center()
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            dismiss(&on_scrim, window, cx);
            // The focus went back to where it was. This press must not give it to the layer.
            window.prevent_default();
        })
        // The title bar still moves the window; its buttons lie over the scrim (see the shell).
        .child(div().absolute().top_0().left_0().w_full().h(crate::ui::desktop::title()).window_control_area(WindowControlArea::Drag))
        .child(dialog_card(key, dialog, scroll, width, size.height - px(80.)))
        .focus_trap("dialog-trap", focus)
}

/// Asks in a dialog first: runs `then` only after the button that names what happens. The first
/// sentence of the message is the question, the rest explains it.
pub fn confirm(message: impl Into<String>, then: impl Fn(&mut App) + 'static) -> super::Click {
    let message = message.into();
    let then = Rc::new(then);
    Box::new(move |_, window, cx| {
        let (question, rest) = match message.split_once("? ") {
            Some((question, rest)) => (format!("{question}?"), Some(rest.to_string())),
            None => (message.clone(), None),
        };
        let (word, harm) = verb(&question);
        let then = then.clone();
        open_dialog("confirm", window, cx, move |_, _| {
            let then = then.clone();
            let action = super::button("confirm-action", word.clone()).probe("confirmAction").on_click(move |_, window, cx| {
                close_dialog("confirm", window, cx);
                then(cx);
            });
            let dialog = dialog(question.clone()).action(if harm { action.danger() } else { action.primary() });
            match &rest {
                Some(text) => dialog.sentence(text.clone()),
                None => dialog,
            }
        });
    })
}

/// The word on the button, from the question ("Remove this project?"), and whether it takes
/// something away.
fn verb(question: &str) -> (String, bool) {
    let first = question.split(' ').next().unwrap_or_default();
    match first {
        "Delete" | "Remove" | "Discard" | "Replace" => (first.into(), true),
        "Take" => ("Take over".into(), true),
        "Stop" => ("Stop sharing".into(), true),
        "Create" => ("Create more".into(), false),
        _ => ("Continue".into(), false),
    }
}

// ---------- for the KIT shot ----------

/// A menu as it looks when it is open, with the pointer on row `at`.
pub(super) fn menu_still(entries: Vec<MenuEntry>, at: Option<usize>) -> Stateful<Div> {
    menu_panel(&entries, at).w(px(220.)).flex_none()
}

pub(super) fn tip_still(tip: impl Into<Tip>) -> Div {
    tip_box(&tip.into())
}

pub(super) fn dialog_still(dialog: Dialog) -> impl IntoElement {
    let width = dialog.width;
    dialog_card("still".into(), dialog, &ScrollHandle::new(), width, px(600.))
}

// ---------- drawing ----------

struct Drawn {
    dialogs: Vec<AnyElement>,
    menu: Option<AnyElement>,
    tip: Option<(AnyElement, Bounds<Pixels>, Bounds<Pixels>, Side)>,
}

/// Everything that lies over the page. The last child of the window.
pub fn layers() -> impl IntoElement {
    deferred(
        canvas(
            |bounds, window, cx| draw(bounds, window, cx),
            |_, mut drawn: Drawn, window, cx| {
                for dialog in &mut drawn.dialogs {
                    dialog.paint(window, cx);
                }
                if let Some(menu) = &mut drawn.menu {
                    menu.paint(window, cx);
                }
                if let Some((tip, at, owner, side)) = &mut drawn.tip {
                    tip.paint(window, cx);
                    arrow(*owner, *at, *side, window);
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full(),
    )
    .with_priority(1)
}

fn draw(bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) -> Drawn {
    let free = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
    let whole = size(AvailableSpace::Definite(bounds.size.width), AvailableSpace::Definite(bounds.size.height));
    cx.default_global::<Layers>();

    // Dialogs whose state ended give the focus back to where it was.
    let (kept, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut cx.global_mut::<Layers>().dialogs).into_iter().partition(|d| d.wanted);
    cx.global_mut::<Layers>().dialogs = kept;
    if let Some(back) = gone.into_iter().next().and_then(|d| d.back) {
        window.defer(cx, move |window, cx| {
            window.focus(&back, cx);
            window.refresh();
        });
    }
    let open: Vec<_> = cx.global::<Layers>().dialogs.iter().map(|d| (d.key.clone(), d.build.clone(), d.focus.clone(), d.scroll.clone())).collect();
    let dialogs = open
        .into_iter()
        .map(|(key, build, focus, scroll)| {
            let dialog = build(window, cx);
            if let Some(open) = cx.global_mut::<Layers>().dialogs.iter_mut().find(|d| d.key == key) {
                open.on_close = dialog.on_close.clone();
            }
            // Stacked dialogs reuse footer and focus-trap IDs. Scope each tree
            // so a covered Cancel button cannot consume the top one's click.
            let mut el = div().id(key.clone()).size_full().child(dialog_box(key, dialog, &focus, &scroll, window)).into_any_element();
            el.prepaint_as_root(bounds.origin, whole, window, cx);
            el
        })
        .collect();

    let menu = draw_menu(bounds, window, cx);

    let layers = cx.global::<Layers>();
    let busy = layers.menu.as_ref().map(|menu| menu.owner.clone());
    let tip = match (&layers.tip, &layers.tip_by_key) {
        (Some(tip), _) if tip.shown => Some((tip.owner.clone(), tip.tip.clone())),
        (_, Some((owner, tip))) => Some((owner.clone(), tip.clone())),
        _ => None,
    };
    let tip = tip.filter(|(owner, _)| busy.as_ref() != Some(owner)).and_then(|(owner, tip)| Some((*layers.owners.get(&owner)?, tip))).map(|(owner, tip)| {
        let mut el = tip_box(&tip).into_any_element();
        let size = el.layout_as_root(free, window, cx);
        let (at, side) = place(owner, size, bounds.size, tip.side, 8.);
        el.prepaint_at(at, window, cx);
        (el, Bounds::new(at, size), owner, side)
    });
    Drawn { dialogs, menu, tip }
}

fn draw_menu(bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let layers = cx.global_mut::<Layers>();
    let owner = layers.menu.as_ref().and_then(|menu| layers.owners.get(&menu.owner).copied());
    let menu = layers.menu.as_mut()?;
    // Its button is gone, or the focus went elsewhere: so does the menu.
    let held = menu.focus.is_focused(window);
    if owner.is_none() || (menu.held && !held) {
        layers.menu = None;
        return None;
    }
    menu.held |= held;
    let owner = owner?;
    let width = menu.width.map(px).unwrap_or(owner.size.width);
    let menu = cx.global::<Layers>().menu.as_ref()?;
    let free = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
    let mut measured = menu_box(menu, width, bounds.size.height).into_any_element();
    let size = measured.layout_as_root(free, window, cx);
    let (at, highest) = place_menu(owner, size, bounds.size, 4.);
    if size.height > highest {
        let menu = cx.global::<Layers>().menu.as_ref()?;
        measured = menu_box(menu, width, highest).into_any_element();
        measured.layout_as_root(free, window, cx);
    }
    measured.prepaint_at(at, window, cx);
    Some(measured)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn at(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
    }

    #[test]
    fn a_tooltip_stays_in_the_window_and_changes_sides() {
        let window = size(px(1000.), px(600.));
        let tip = size(px(120.), px(34.));
        // In the middle: above, centred.
        assert_eq!(place(at(500., 300., 32., 32.), tip, window, Side::Above, 8.), (point(px(456.), px(258.)), Side::Above));
        // At the top there is no room above.
        assert_eq!(place(at(500., 10., 32., 32.), tip, window, Side::Above, 8.).1, Side::Below);
        // At the right edge it moves in.
        assert_eq!(place(at(960., 300., 32., 32.), tip, window, Side::Above, 8.).0.x, px(872.));
        // The rail: at the right of its button.
        assert_eq!(place(at(16., 100., 44., 44.), tip, window, Side::Right, 8.), (point(px(68.), px(105.)), Side::Right));
    }

    #[test]
    fn a_menu_opens_where_there_is_room() {
        let window = size(px(1000.), px(600.));
        let menu = size(px(220.), px(200.));
        assert_eq!(place_menu(at(100., 48., 200., 32.), menu, window, 4.).0, point(px(100.), px(84.)));
        assert_eq!(place_menu(at(100., 500., 200., 32.), menu, window, 4.).0, point(px(100.), px(296.)));
        // Longer than both sides: the larger one, and it scrolls.
        let (_, highest) = place_menu(at(100., 48., 200., 32.), size(px(220.), px(900.)), window, 4.);
        assert_eq!(highest, px(508.));
    }

    #[test]
    fn the_keyboard_skips_what_cannot_be_picked() {
        let entries: Vec<MenuEntry> =
            vec![MenuEntry::Heading("Work".into()), menu_row("Add").into(), menu_row("Invite").disabled(true).into(), menu_separator(), menu_row("Remove").into()];
        assert_eq!(step(&entries, None, 1), Some(1));
        assert_eq!(step(&entries, Some(1), 1), Some(4));
        assert_eq!(step(&entries, Some(4), 1), Some(1));
        assert_eq!(step(&entries, None, -1), Some(4));
        assert_eq!(typed_row(&entries, None, "r"), Some(4));
        assert_eq!(typed_row(&entries, None, "i"), None);
        assert_eq!(step(&[MenuEntry::Separator], None, 1), None);
    }
}
