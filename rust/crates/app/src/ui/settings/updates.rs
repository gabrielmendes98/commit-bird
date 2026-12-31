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
    panel
        .child(
            actions.child(
                kit::button("release-notes", "Release notes ↗")
                    .link()
                    .probe("releaseNotes")
                    .on_click(|_, _, cx| cx.open_url(updates::RELEASES)),
            ),
        )
        .child(diagnostics(view, state, None))
}

pub(super) fn diagnostics(view: &WorkspaceView, state: &AppState, checks: Option<crate::diagnostics::Snapshot>) -> Div {
    use crate::diagnostics::{Command, Stage};
    let button = |id: &'static str, label: &'static str, command| {
        kit::button(id, label)
            .raised()
            .probe(id)
            .on_click(view.act(Action::Diagnostics(command)))
    };
    let Some(preview) = &state.diagnostics else {
        return super::rows().child(
            kit::settings_row(
                "Support report",
                "Review a short diagnostic summary before saving it. Nothing is sent.",
            )
            .control(button(
                "diagnosticPreview",
                "Preview report",
                checks.map_or(Command::Preview, Command::PreviewChecks),
            ))
            .last(),
        );
    };
    let report = &preview.report;
    let mut controls = div().flex().flex_wrap().gap(px(8.));
    match preview.stage {
        Stage::Preview => {
            controls = controls
                .child(button("diagnosticCancel", "Cancel", Command::Cancel))
                .child(button("diagnosticExport", "Save report", Command::Export));
        }
        Stage::Saving => controls = controls.child(kit::help("Saving on this device…")),
        Stage::Saved => {
            controls = controls
                .child(button("diagnosticClose", "Done", Command::Cancel))
                .child(button(
                    "diagnosticReveal",
                    "Show in folder",
                    Command::Reveal,
                ));
        }
    }
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(div().text_color(t::strong()).child("Support report"))
        .child(kit::help(
            if report.checks.is_some() { "This snapshot includes only the fields shown. Share it only if you choose." }
            else { "These five fields make up the entire file. Only share it if you choose." },
        ))
        .child(format!("Build {} · {}", report.build, report.platform))
        .child(format!("{} · {}", report.operation, report.error_category))
        .child(kit::help(format!(
            "Reference ID · {}",
            report.correlation_id
        )))
        .children(report.checks.map(|c| div().flex().flex_col()
            .child(format!("Microphone {:?} · Output {:?}", c.microphone, c.output))
            .child(format!("Transcription {:?} · Assistant {:?}", c.transcription, c.assistant))
            .child(format!("Mouse {:?} · Headset {:?}", c.mouse, c.headset))))
        .child(controls)
}
