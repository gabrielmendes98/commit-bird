//! The workbench: projects, local ticket drafts and their settings. See
//! `rust/docs/WORKBENCH.md`. Everything here is plain files under the data folder:
//! no process is started and nothing touches the network.

pub mod agent_runs;
pub mod keys;
pub mod meetings;
pub mod projects;
pub mod pulls;
pub mod reviews;
pub mod sessions;
pub mod settings;
pub mod sharing;
pub mod tickets;
pub mod transcript_file;
pub mod workspaces;

pub use projects::{
    FoundRepository, Project, ProjectStore, Readiness, Repository, RepositoryAccess, discover,
    github_address,
};
pub use pulls::{ChangeRepository, Progress, PullOptions, PullPlace, PullRef, PullState, ticket_progress};
pub use reviews::{Review, ReviewStore, Verdict};
pub use settings::WorkbenchSettings;
pub use sharing::{IgnoredIssues, issue_key};
pub use workspaces::{
    Allowed, MeetingWorkspaces, OrganizationRole, RepositoryRole, Workspace, WorkspaceKind,
    WorkspaceStore, allowed, same_workspace, valid_login, visible_to_others,
};
pub use tickets::{
    Approval, DraftTicket, MeetingRef, NewShared, RemoteTicket, RepoPurpose, Synced, Ticket,
    TicketEdit, TicketRepository, TicketStatus, TicketStore,
};

/// The id of the workspace every data folder has.
pub const PERSONAL_WORKSPACE: &str = "personal";

/// A fresh lower-case UUID, the form every workbench id has.
pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Whether `id` is a lower-case UUID, the only form accepted in a path.
pub fn is_id(id: &str) -> bool {
    crate::history::is_meeting_id(id)
}

/// A file (or entry) a store could not use and left alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkippedFile {
    pub file: String,
    pub reason: String,
}

/// What a `load` found: how many items were read and what had to be skipped. A bad
/// item never stops the others from loading.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LoadReport {
    pub loaded: usize,
    pub skipped: Vec<SkippedFile>,
}

/// The largest file a store reads, so a foreign file cannot exhaust memory.
pub(crate) const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;

/// Reads a regular file of at most [`MAX_FILE_BYTES`] as text (invalid UTF-8 is
/// replaced). `Err` carries a short sentence for people.
pub(crate) fn read_text_file(path: &std::path::Path) -> Result<String, String> {
    use std::io::Read;
    let meta = std::fs::metadata(path).map_err(|error| error.to_string())?;
    if !meta.is_file() {
        return Err("It is not a file.".into());
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err("The file is too large.".into());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(MAX_FILE_BYTES).read_to_end(&mut bytes))
        .map_err(|error| error.to_string())?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}
