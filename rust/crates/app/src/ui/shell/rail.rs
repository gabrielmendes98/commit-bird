//! Display names for legacy project owners.
use commit_bird_core::workbench::{Workspace, WorkspaceKind};

pub(in crate::ui) fn name_of(workspace: &Workspace) -> String {
    match workspace.kind {
        WorkspaceKind::Personal => "Personal".into(),
        _ => workspace.login.clone().unwrap_or_else(|| crate::github::workspace_label(workspace)),
    }
}
