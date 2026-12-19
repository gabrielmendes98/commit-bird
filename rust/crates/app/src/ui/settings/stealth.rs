//! "Stealth mode": out of the taskbar, and out of screen sharing as far as Windows allows.
use gpui_kit::*;

use crate::controller::Action;
use crate::model::AppState;
use crate::ui::kit::{self, Tone};
use crate::ui::workspace::WorkspaceView;

pub(super) fn section(view: &WorkspaceView, state: &AppState) -> Div {
    let hint = if state.stealth_available {
        format!("Press {} to restore the app, even while it is working. Restarting restores normal mode.", kit::shortcut_chip(&state.setting("STEALTH_HOTKEY")))
    } else {
        "Stealth mode requires an available restore shortcut. Check Settings for shortcut conflicts.".to_string()
    };
    let enter = kit::button("enter-stealth", "Enter stealth mode").raised().shortcut(state.setting("STEALTH_HOTKEY")).disabled(!state.stealth_available).on_click(view.act(Action::ToggleStealth));
    div()
        .child(
            kit::banner(
                Tone::Warn,
                "On Windows, full-screen sharing in Meet, Slack, or Teams may still show the overlay. Share a specific app window and verify the viewer’s screen before relying on it.",
            )
            .title("Screen-share protection is best effort"),
        )
        .child(
            super::rows()
                .child(
                    kit::settings_row("Screen-share protection", "Asks Windows to leave this app out of what others see when you share your screen.").control(
                        kit::switch("screen-share-protection", state.screen_share_protection)
                            .disabled(state.stealth)
                            .probe("screenShareProtection")
                            .on_change(view.change(Action::ToggleScreenShareProtection)),
                    ),
                )
                .child(kit::settings_row("Stealth mode", hint).control(enter).last()),
        )
}
