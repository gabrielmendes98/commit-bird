use crate::{
    controller::Action,
    model::AppState,
    theme as t,
    ui::{kit, workspace::WorkspaceView},
    updates::{self, Status},
};
use gpui_kit::*;

pub(super) fn section(view: &WorkspaceView, state: &AppState) -> Div {
    let status = &state.updates;
    let platform = match updates::target().as_str() {
        "windows-x86_64" => "Windows x64",
        "macos-x86_64" => "Mac · Intel",
        "macos-aarch64" => "Mac · Apple silicon",
        _ => "Unsupported platform",
    };
    let busy = matches!(status, Status::Checking | Status::Downloading);
    let mut panel = div().flex().flex_col().gap(px(14.)).child(
        super::rows().child(
            kit::settings_row(format!("Version {}", updates::VERSION), platform)
                .control(
                    kit::button(
                        "check-updates",
                        if busy {
                            "Checking…"
                        } else {
                            "Check for updates"
                        },
                    )
                    .raised()
                    .disabled(busy)
                    .probe("checkUpdates")
                    .on_click(view.act(Action::CheckUpdates)),
                )
                .last(),
        ),
    );
    let (title, body) = match status {
        Status::Idle => (String::new(), "Update checks contact GitHub. Your meetings and API keys stay on this device.".to_owned()),
        Status::Checking => ("Checking for updates…".into(), "Verifying release information.".into()),
        Status::Downloading => ("Downloading and verifying…".into(), "Keep the app open. You can continue working.".into()),
        Status::Current(version, notes) => (format!("You’re up to date · Latest release {version}"), notes.clone()),
        Status::Withdrawn(version, notes) => (format!("Version {version} was withdrawn. Do not install it."), notes.clone()),
        Status::Available(offer) => (format!("Version {} is available", offer.version), offer.notes.clone()),
        Status::Staged(offer, _) => (
            format!("Verified download · {}", offer.filename),
            "Finish any meeting and quit the app before installing. Follow the system’s publisher checks.".into(),
        ),
        Status::Failed(reason) => ("Update unavailable".into(), reason.to_string()),
    };
    if !title.is_empty() {
        panel = panel.child(div().text_color(t::strong()).child(title));
    }
    panel = panel.child(kit::help(body));
    let mut actions = div().flex().items_center().flex_wrap().gap(px(8.));
    match status {
        Status::Available(offer) => {
            actions = actions.child(
                kit::button(
                    "download-update",
                    format!(
                        "Download for {platform} · {:.1} MB",
                        offer.bytes as f64 / 1e6
                    ),
                )
                .primary()
                .probe("downloadUpdate")
                .on_click(view.act(Action::DownloadUpdate)),
            );
        }
        Status::Staged(..) => {
            actions = actions.child(
                kit::button("show-update", "Show in folder")
                    .primary()
                    .probe("showUpdate")
                    .on_click(view.act(Action::ShowUpdate)),
            );
        }
        _ => {}
    }
    panel.child(
        actions.child(
            kit::button("release-notes", "Release notes ↗")
                .link()
                .probe("releaseNotes")
                .on_click(|_, _, cx| cx.open_url(updates::RELEASES)),
        ),
    )
}
