//! A support report is an allowlist snapshot. Never serialize AppState or a raw error.
use crate::{controller::Store, model::AppState, updates};
use gpui_kit::Context;
use serde::Serialize;
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Clone, Copy, Debug)]
pub enum Command {
    Preview,
    PreviewChecks(Snapshot),
    Cancel,
    Export,
    Reveal,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stage {
    Preview,
    Saving,
    Saved,
}

/// No free-form fields are accepted from the device check UI.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub enum Check {
    #[default]
    Unchecked,
    Available,
    Unavailable,
    Configured,
    Incomplete,
    Passed,
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct Snapshot {
    pub microphone: Check,
    pub output: Check,
    pub transcription: Check,
    pub assistant: Check,
    pub mouse: Check,
    pub headset: Check,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub build: &'static str,
    pub platform: String,
    pub operation: &'static str,
    pub error_category: &'static str,
    pub correlation_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checks: Option<Snapshot>,
}

#[derive(Clone, Debug)]
pub struct Preview {
    pub report: Report,
    pub stage: Stage,
}
impl Report {
    fn capture(state: &AppState) -> Self {
        let (operation, error_category) = if state.microphone_denied {
            ("Microphone", "Permission denied")
        } else if !state.listen_problem.is_empty() {
            ("Meeting audio", "Listening unavailable")
        } else if matches!(state.updates, updates::Status::Failed(_)) {
            ("Desktop update", "Verification or download unavailable")
        } else if matches!(state.updates, updates::Status::Withdrawn(..)) {
            ("Desktop update", "Release withdrawn")
        } else if state.setting("STT_PROVIDER") == "included" && !state.account.signed_in {
            ("Included transcription", "Sign-in required")
        } else if state.account.signed_in && !state.account.active && !state.account.busy {
            ("Account", "Access unavailable")
        } else if !state.configuration_error.is_empty() {
            ("Setup", "Configuration incomplete")
        } else {
            ("Desktop status", "No current issue detected")
        };
        Self {
            build: updates::VERSION,
            platform: updates::target(),
            operation,
            error_category,
            checks: None,
            correlation_id: Uuid::new_v4().to_string(),
        }
    }

    fn path(&self, profile: &Path) -> PathBuf {
        profile
            .join("support")
            .join(format!("diagnostics-{}.json", self.correlation_id))
    }

    fn export(&self, profile: &Path) -> bool {
        commit_bird_core::history::write_private_json(&self.path(profile), self).is_ok()
    }
}

impl Store {
    pub(crate) fn diagnostics(&mut self, cmd: Command, cx: &mut Context<Self>) {
        if self
            .state
            .diagnostics
            .as_ref()
            .is_some_and(|p| p.stage == Stage::Saving)
        {
            return;
        }
        match cmd {
            Command::Preview | Command::PreviewChecks(_) => {
                let mut report = Report::capture(&self.state);
                if let Command::PreviewChecks(checks) = cmd { report.checks = Some(checks); }
                self.state.diagnostics = Some(Preview {
                    report,
                    stage: Stage::Preview,
                });
            }
            Command::Cancel => self.state.diagnostics = None,
            Command::Export | Command::Reveal => {
                let Some(preview) = self.state.diagnostics.as_mut() else {
                    return;
                };
                let Some(services) = self.services.as_ref() else {
                    return;
                };
                let root = services.data_dir.clone();
                if matches!(cmd, Command::Reveal) {
                    if preview.stage == Stage::Saved {
                        cx.reveal_path(&preview.report.path(&root));
                    }
                    return;
                }
                if preview.stage != Stage::Preview {
                    return;
                }
                preview.stage = Stage::Saving;
                let report = preview.report.clone();
                let task = cx
                    .background_executor()
                    .spawn(async move { report.export(&root) });
                cx.spawn(async move |this, cx| {
                    let saved = task.await;
                    let _ = this.update(cx, |store, cx| {
                        if let Some(preview) = store.state.diagnostics.as_mut() {
                            preview.stage = if saved { Stage::Saved } else { Stage::Preview };
                        }
                        if saved {
                            store.notify_user("Report saved on this device.", false, cx);
                        } else {
                            store.notify_user("Could not save the report. Check available space and folder permissions.", true, cx);
                        }
                    });
                }).detach();
            }
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_inputs_never_enter_preview_or_export() {
        let mut state = crate::shots::base_state();
        let marker = "private-marker@example.test";
        state.account.label = marker.into();
        state.context_text = marker.into();
        state.latest_reply = marker.into();
        state.listen_problem = marker.into();
        state
            .settings
            .insert("STT_PROVIDER_API_KEY".into(), marker.into());
        state.configuration_error = marker.into();
        state.updates = updates::Status::Failed(marker);
        state.microphone_denied = false;
        let report = Report::capture(&state);
        assert_eq!(report.operation, "Meeting audio");
        assert!(!format!("{report:?}").contains(marker));
        assert_ne!(
            Report::capture(&state).correlation_id,
            report.correlation_id
        );
        let root = tempfile::tempdir().unwrap();
        assert!(!report.path(root.path()).exists());
        state.microphone_denied = true;
        assert_eq!(Report::capture(&state).error_category, "Permission denied");
        assert!(report.export(root.path()));
        let contents = std::fs::read_to_string(report.path(root.path())).unwrap();
        assert!(!contents.contains(marker));
        assert!(!contents.contains(root.path().to_string_lossy().as_ref()));
        let data: serde_json::Value = serde_json::from_str(&contents).unwrap();
        assert_eq!(data.as_object().unwrap().len(), 5);
        assert_eq!(data, serde_json::to_value(report).unwrap());
    }

    #[test]
    fn device_report_is_a_frozen_snapshot_of_categories() {
        let mut state = crate::shots::base_state();
        state.listen_problem = "private-marker".into();
        let mut report = Report::capture(&state);
        report.checks = Some(Snapshot { headset:Check::Incomplete, mouse:Check::Passed, ..Default::default() });
        let preview = serde_json::to_value(&report).unwrap();
        assert_eq!(preview["checks"]["headset"],"Incomplete");
        assert_eq!(preview["checks"]["mouse"],"Passed");
        assert_eq!(preview["checks"].as_object().unwrap().len(),6);
        assert!(!preview.to_string().contains("private-marker"));
        let root = tempfile::tempdir().unwrap();
        assert!(report.export(root.path()));
        let saved = std::fs::read(report.path(root.path())).unwrap();
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&saved).unwrap(),preview);
    }

    #[test]
    fn failed_write_does_not_replace_a_regular_file() {
        let profile = tempfile::tempdir().unwrap();
        let file = profile.path().join("support");
        std::fs::write(&file, "saved").unwrap();
        let report = Report::capture(&crate::shots::base_state());
        assert!(!report.export(profile.path()));
        assert_eq!(std::fs::read_to_string(file).unwrap(), "saved");
    }
}
