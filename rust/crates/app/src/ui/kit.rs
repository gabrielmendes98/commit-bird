//! Small building blocks that reproduce the original CSS classes (`.primary`,
//! `.secondary`, `.text-button`, `kbd`, `.settings-card`, headings).
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::theme as t;

pub type Click = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// Windows labels for an Electron accelerator, space-joined like the original
/// `shortcut()` helper in `src/application/app.js:75`.
pub fn shortcut_label(value: &str) -> String {
    value
        .split('+')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|part| match part.to_ascii_lowercase().as_str() {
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

/// Compact form for the overlay header chips (`macShortcut` in overlay.js).
pub fn shortcut_chip(value: &str) -> String {
    shortcut_label(value).replace(' ', "+")
}

pub fn kbd(text: impl Into<SharedString>, on_primary: bool) -> Div {
    div()
        .text_size(px(10.))
        .font_weight(FontWeight::NORMAL)
        .text_color(if on_primary { t::kbd_on_primary() } else { t::kbd() })
        .child(text.into())
}

fn base_button(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .whitespace_nowrap()
        .cursor_pointer()
}

pub fn primary_button(id: impl Into<ElementId>, label: impl Into<SharedString>, shortcut: Option<String>, disabled: bool, on_click: Click) -> Stateful<Div> {
    base_button(id)
        .px(px(15.))
        .py(px(10.))
        .rounded(px(9.))
        .border_1()
        .border_color(transparent_black())
        .bg(t::accent())
        .text_color(white())
        .text_size(px(12.))
        .font_weight(FontWeight(550.))
        .child(label.into())
        .when_some(shortcut.filter(|s| !s.is_empty()), |el, s| el.child(kbd(s, true).ml(px(12.))))
        .when(disabled, |el| el.opacity(0.45).cursor_default())
        .when(!disabled, |el| el.hover(|s| s.bg(t::accent_hover())).on_click(on_click))
}

pub fn secondary_button(id: impl Into<ElementId>, label: impl Into<SharedString>, shortcut: Option<String>, disabled: bool, on_click: Click) -> Stateful<Div> {
    base_button(id)
        .px(px(15.))
        .py(px(10.))
        .rounded(px(9.))
        .border_1()
        .border_color(t::secondary_border())
        .bg(t::secondary_bg())
        .text_color(t::secondary_text())
        .text_size(px(12.))
        .font_weight(FontWeight(550.))
        .child(label.into())
        .when_some(shortcut.filter(|s| !s.is_empty()), |el, s| el.child(kbd(s, false).ml(px(8.))))
        .when(disabled, |el| el.opacity(0.45).cursor_default())
        .when(!disabled, |el| el.hover(|s| s.bg(t::secondary_hover())).on_click(on_click))
}

pub fn text_button(id: impl Into<ElementId>, label: impl Into<SharedString>, shortcut: Option<String>, disabled: bool, on_click: Click) -> Stateful<Div> {
    base_button(id)
        .p(px(6.))
        .rounded(px(6.))
        .text_size(px(12.))
        .text_color(t::text_button())
        .child(label.into())
        .when_some(shortcut.filter(|s| !s.is_empty()), |el, s| el.child(kbd(s, false).ml(px(6.))))
        .when(disabled, |el| el.opacity(0.45).cursor_default())
        .when(!disabled, |el| el.hover(|s| s.text_color(white()).bg(rgba(0xffffff09))).on_click(on_click))
}

/// A small button with a border, for the footers of cards: 12 px text.
pub fn small_button(id: impl Into<ElementId>, label: impl Into<SharedString>, disabled: bool, on_click: Click) -> Stateful<Div> {
    base_button(id)
        .px(px(9.))
        .py(px(5.))
        .rounded(px(7.))
        .border_1()
        .border_color(t::secondary_border())
        .text_size(px(12.))
        .text_color(t::secondary_text())
        .child(label.into())
        .when(disabled, |el| el.opacity(0.45).cursor_default())
        .when(!disabled, |el| el.hover(|s| s.bg(t::secondary_hover())).on_click(on_click))
}

/// A text button that turns to the danger colour on hover, or always when `always`.
pub fn danger_button(id: impl Into<ElementId>, label: impl Into<SharedString>, always: bool, disabled: bool, on_click: Click) -> Stateful<Div> {
    base_button(id)
        .p(px(6.))
        .rounded(px(6.))
        .text_size(px(12.))
        .text_color(if always { t::danger_text() } else { t::text_button() })
        .child(label.into())
        .when(disabled, |el| el.opacity(0.45).cursor_default())
        .when(!disabled, |el| el.hover(|s| s.text_color(t::danger_text()).bg(t::danger_bg())).on_click(on_click))
}

/// `window.confirm(message)`: runs `then` only after OK.
pub fn confirm(message: impl Into<String>, then: impl Fn(&mut App) + 'static) -> Click {
    let message = message.into();
    let then = std::rc::Rc::new(then);
    Box::new(move |_, window, cx| {
        let answer = window.prompt(PromptLevel::Warning, "Meeting Copilot", Some(message.as_str()), &["OK", "Cancel"], cx);
        let then = then.clone();
        cx.spawn(async move |cx| {
            if answer.await == Ok(0) {
                cx.update(|cx| then(cx));
            }
        })
        .detach();
    })
}

pub fn noop() -> Click {
    Box::new(|_, _, _| {})
}

pub fn h1(text: impl Into<SharedString>) -> Div {
    div().text_size(px(28.)).font_weight(FontWeight::SEMIBOLD).line_height(relative(1.2)).child(text.into())
}

pub fn h2(text: impl Into<SharedString>) -> Div {
    div().text_size(px(15.)).font_weight(FontWeight(550.)).child(text.into())
}

pub fn subtitle(text: impl Into<SharedString>) -> Div {
    div().mt(px(12.)).text_size(px(13.)).line_height(relative(1.7)).text_color(t::muted()).child(text.into())
}

/// `.settings-card`
pub fn settings_card() -> Div {
    div().bg(t::settings_card()).border_1().border_color(t::line()).rounded(px(12.)).p(px(21.)).mb(px(18.))
}

/// `.settings-heading` (h2 plus a description paragraph).
pub fn settings_heading(title: &str, description: Option<&str>) -> Div {
    div()
        .child(h2(title.to_string()))
        .when_some(description, |el, d| {
            el.child(div().mt(px(8.)).mb(px(20.)).text_size(px(12.)).line_height(relative(1.7)).text_color(t::muted()).child(d.to_string()))
        })
        .when(description.is_none(), |el| el.mb(px(20.)))
}

/// `.stealth-card .settings-heading p { margin-bottom: 12px }`.
pub fn settings_heading_tight(title: &str, description: Option<&str>) -> Div {
    div().child(h2(title.to_string())).when_some(description, |el, d| {
        el.child(div().mt(px(8.)).mb(px(12.)).text_size(px(12.)).line_height(relative(1.7)).text_color(t::muted()).child(d.to_string()))
    })
}

/// A form `label` element: caption above the control, 9 px gap.
pub fn field(caption: impl Into<SharedString>, control: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(9.))
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .child(caption.into())
        .child(control)
}

pub fn small_hint(text: impl Into<SharedString>) -> Div {
    div().text_size(px(11.)).font_weight(FontWeight::NORMAL).line_height(relative(1.5)).text_color(t::label_small()).child(text.into())
}

/// Box styling shared by inputs, selects and textareas.
pub fn input_box() -> Div {
    div()
        .w_full()
        .border_1()
        .border_color(t::input_border())
        .rounded(px(8.))
        .bg(t::input_bg())
        .text_size(px(12.))
        .text_color(t::input_text())
}

/// Native-style checkbox square used by "Use screen context" and the overlay switch.
pub fn checkbox_square(checked: bool, size: f32) -> Div {
    div()
        .size(px(size))
        .rounded(px(3.))
        .border_1()
        .border_color(rgb(0x8f8f8f))
        .bg(if checked { rgb(0x319cdd) } else { rgb(0x3b3b3b) })
        .flex()
        .items_center()
        .justify_center()
        .when(checked, |el| el.child(div().text_size(px(size - 3.)).text_color(white()).child("✓")))
}

pub fn select_chevron() -> Div {
    div().text_size(px(10.)).text_color(t::input_text()).child("⌄")
}

#[cfg(test)]
mod tests {
    use super::{shortcut_chip, shortcut_label};

    #[test]
    fn shortcut_labels_ignore_spaces_around_plus() {
        assert_eq!(shortcut_label("Shift + Tab"), "Shift Tab");
        assert_eq!(shortcut_chip("Shift + Tab"), "Shift+Tab");
        assert_eq!(shortcut_chip("CommandOrControl+Shift+\\"), "Ctrl+Shift+\\");
    }
}
