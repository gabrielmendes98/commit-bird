//! The overlay's own copies of small things the main window has too. The overlay looks and behaves
//! exactly as it did before the main window was redrawn, so nothing here follows `ui/kit`.
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

/// Windows labels for an Electron accelerator, space-joined like the original `shortcut()`
/// helper in `src/application/app.js:75`.
fn shortcut_label(value: &str) -> String {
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

/// Compact form for the overlay header chips (`macShortcut` in overlay.js), and for the
/// shortcuts named in the texts the overlay shows.
pub fn shortcut_chip(value: &str) -> String {
    shortcut_label(value).replace(' ', "+")
}

/// Native-style checkbox square of "Use screen context".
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

#[cfg(test)]
mod tests {
    use super::shortcut_chip;

    #[test]
    fn shortcut_chips_ignore_spaces_around_plus() {
        assert_eq!(shortcut_chip("Shift + Tab"), "Shift+Tab");
        assert_eq!(shortcut_chip("CommandOrControl+Shift+\\"), "Ctrl+Shift+\\");
    }
}
