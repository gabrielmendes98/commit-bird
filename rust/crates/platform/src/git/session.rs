//! Starting, pushing and closing a code session with git. The plan, the names and the records
//! are in `commit_bird_core::workbench::sessions`; here they meet the repositories.
//!
//! Everything blocks and can take minutes: call it from the workbench runtime.

use std::fs;
use std::path::{Path, PathBuf};

use commit_bird_core::workbench::sessions::{
    CodeSession, PlannedBase, PlannedTree, Problem, SessionPlan, SessionStore, SessionTree, FINDINGS_FILE, TICKET_FILE, findings_file_is_ours, is_free, numbered, same_path, ticket_file_is_ours,
    write_ticket_file,
};

use super::{Cancel, Changes, FileChange, Git, GitError, GitHubAccess, LogEntry, Status};

/// Most names tried for a branch: `ticket-12-x`, `ticket-12-x-2` and so on.
const BRANCH_TRIES: usize = 50;

fn plural(count: u64, one: &str, many: &str) -> String {
    if count == 1 { format!("1 {one}") } else { format!("{count} {many}") }
}

fn short(commit: &str) -> &str {
    commit.get(..7).unwrap_or(commit)
}

// ---------- checking a plan ----------

/// Looks at every Change repository of `plan` with git and fills in where its work starts: the
/// default branch of `origin`, fetched now, or what this PC has of it when that does not work.
/// The notes say which, and what else the person should know. Nothing is made; the only change
/// is the fetched copy of one remote branch per repository.
pub fn check_plan(git: &Git, mut plan: SessionPlan, access: Option<&GitHubAccess>, cancel: &Cancel) -> Result<SessionPlan, Vec<Problem>> {
    if let Err(error) = git.version(cancel) {
        return Err(vec![Problem::Git { name: None, message: error.to_string() }]);
    }
    let mut problems = Vec::new();
    for tree in &mut plan.trees {
        match check_tree(git, tree, access, &mut plan.notes, cancel) {
            Ok(()) => {}
            Err(Problem::Git { message, .. }) if cancel.is_cancelled() => return Err(vec![Problem::Git { name: None, message }]),
            Err(problem) => problems.push(problem),
        }
    }
    if problems.is_empty() { Ok(plan) } else { Err(problems) }
}

fn check_tree(git: &Git, tree: &mut PlannedTree, access: Option<&GitHubAccess>, notes: &mut Vec<String>, cancel: &Cancel) -> Result<(), Problem> {
    let name = tree.name.clone();
    let problem = |error: GitError| Problem::Git { name: Some(name.clone()), message: error.to_string() };
    let status = git.status(&tree.original, false, cancel).map_err(problem)?;
    if status.commit.is_none() {
        return Err(Problem::NoCommits { name });
    }
    let dirty = (status.changed.len() + status.untracked.len()) as u64;
    if dirty > 0 {
        let files = plural(dirty, "file that is not committed. It stays", "files that are not committed. They stay");
        notes.push(format!("{name} has {files} in your folder and will not be in the new one."));
    }
    let base = find_base(git, tree, &status, access, notes, cancel).map_err(problem)?.ok_or_else(|| Problem::NoBase { name: name.clone() })?;
    let branch = free_branch(git, &tree.original, &tree.branch, cancel).map_err(problem)?;
    if branch != tree.branch {
        notes.push(format!("{name} has a branch {} already, so the new one is {branch}.", tree.branch));
        tree.branch = branch;
    }
    tree.base = Some(base);
    Ok(())
}

/// The branch and commit the work starts from.
///
/// The order: the default branch of `origin` as the clone knows it, `main` and `master` when
/// the clone has them, the branch the project remembers (a hint, it may be the one that was
/// checked out when the repository was added), then `main` and `master` by asking the remote.
/// Without an answer of the remote this PC's copy of the same branches counts, and at last the
/// local branches.
fn find_base(
    git: &Git,
    tree: &PlannedTree,
    status: &Status,
    access: Option<&GitHubAccess>,
    notes: &mut Vec<String>,
    cancel: &Cancel,
) -> Result<Option<PlannedBase>, GitError> {
    let (name, folder) = (&tree.name, tree.original.as_path());
    // A remembered name that is no branch name is ignored.
    let hint = tree.default_branch.clone().filter(|hint| !matches!(git.local_branch(folder, hint, cancel), Err(GitError::BadName)));
    let mut order: Vec<String> = git.origin_default(folder, cancel)?.into_iter().collect();
    for branch in ["main", "master"] {
        if git.origin_branch(folder, branch, cancel)?.is_some() {
            order.push(branch.into());
        }
    }
    order.extend(hint.clone());
    order.extend(["main".to_string(), "master".into()]);
    let mut seen = Vec::new();
    order.retain(|branch| !seen.contains(branch) && { seen.push(branch.clone()); true });

    // Only a repository on GitHub gets the account of GitHub.
    let access = access.filter(|_| tree.github.is_some());
    let mut failed: Option<GitError> = None;
    for branch in &order {
        match git.fetch(folder, branch, access, cancel) {
            Ok(()) => {
                let Some(commit) = git.origin_branch(folder, branch, cancel)? else { continue };
                if let Some(local) = git.local_branch(folder, branch, cancel)? {
                    let ahead = git.count(folder, &commit, &local, cancel)?;
                    if ahead > 0 {
                        let commits = plural(ahead, "commit", "commits");
                        notes.push(format!("{name} has {commits} on your local {branch} that the remote does not have. The new folder starts without them."));
                    }
                }
                return Ok(Some(PlannedBase { branch: branch.clone(), commit, local: false }));
            }
            Err(GitError::NoSuchBranch) => {}
            Err(GitError::Cancelled) => return Err(GitError::Cancelled),
            // The next branch would fail the same way.
            Err(error) => {
                failed = Some(error);
                break;
            }
        }
    }
    let why = failed.map(|error| format!("{error} ")).unwrap_or_default();
    for branch in &order {
        if let Some(commit) = git.origin_branch(folder, branch, cancel)? {
            notes.push(format!("{name}: {why}The work starts from {branch} as this PC last saw it, at {}.", short(&commit)));
            return Ok(Some(PlannedBase { branch: branch.clone(), commit, local: true }));
        }
    }
    let local = ["main".to_string(), "master".into()].into_iter().chain(hint).chain(status.branch.clone());
    for branch in local {
        if let Some(commit) = git.local_branch(folder, &branch, cancel)? {
            notes.push(format!("{name}: {why}The work starts from your local branch {branch}, at {}.", short(&commit)));
            return Ok(Some(PlannedBase { branch, commit, local: true }));
        }
    }
    Ok(None)
}

/// `wanted`, or the first of `wanted-2`, `wanted-3`... that neither this repository nor its
/// remote (as last read) has. The app never takes over a branch and never deletes one.
fn free_branch(git: &Git, repository: &Path, wanted: &str, cancel: &Cancel) -> Result<String, GitError> {
    for count in 1..=BRANCH_TRIES {
        let branch = numbered(wanted, count);
        if git.local_branch(repository, &branch, cancel)?.is_none() && git.origin_branch(repository, &branch, cancel)?.is_none() {
            return Ok(branch);
        }
    }
    Err(GitError::BranchExists)
}

// ---------- starting ----------

/// What [`create_session`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Started {
    New(CodeSession),
    /// The ticket had an open session, and nothing was made.
    Existing(CodeSession),
}

impl Started {
    pub fn session(&self) -> &CodeSession {
        match self {
            Self::New(session) | Self::Existing(session) => session,
        }
    }
}

/// Why a session was not made. What the call had made is gone again, except `left`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartError {
    /// For people; names the repository that failed.
    pub message: String,
    /// Folders that could not be taken away again.
    pub left: Vec<PathBuf>,
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)?;
        for folder in &self.left {
            write!(f, " The folder {} is still there.", folder.display())?;
        }
        Ok(())
    }
}

impl std::error::Error for StartError {}

impl From<String> for StartError {
    fn from(message: String) -> Self {
        Self { message, left: Vec::new() }
    }
}

/// Makes what `plan` says (it has to come from [`check_plan`]): the session folder, a worktree
/// for every Change repository, `TICKET.md`, and the record in `store`.
///
/// A ticket has one open session: a second start, also one at the same moment, gets the first
/// one. When a repository fails, the worktrees this call made are removed again if they are
/// clean. Their new branches stay, because the app never deletes a branch; the next start takes
/// the next free name. `cancel` is looked at between the repositories, never in the middle of
/// one, so that no half checkout is left.
pub fn create_session(git: &Git, plan: &SessionPlan, store: &mut SessionStore, cancel: &Cancel) -> Result<Started, StartError> {
    let ticket = &plan.ticket.id;
    let _claim = store.claim(ticket)?;
    store.load()?;
    if let Some(session) = store.for_ticket(ticket) {
        return Ok(Started::Existing(session));
    }
    if store.unreadable_for(ticket) {
        return Err("The session of this ticket could not be read. A newer version of the app may have made it. Nothing was changed.".to_string().into());
    }
    if !is_free(&plan.folder) {
        return Err(Problem::FolderExists { path: plan.folder.clone() }.to_string().into());
    }
    let mut plan = plan.clone();
    fs::create_dir_all(&plan.folder).map_err(|error| format!("The folder {} could not be made: {error}.", plan.folder.display()))?;
    let mut made = 0;
    for tree in &mut plan.trees {
        match add_tree(git, tree, cancel) {
            Ok(()) => made += 1,
            Err(error) => {
                let message = if error == GitError::Cancelled { "The start was cancelled.".to_string() } else { format!("{} could not be prepared. {error}", tree.name) };
                return Err(undo(git, &plan, made, message));
            }
        }
    }
    let saved = write_ticket_file(&plan.folder, &plan.ticket_text()).and_then(|hash| store.save(plan.session(Some(hash))));
    saved.map(Started::New).map_err(|error| undo(git, &plan, made, format!("The session could not be saved: {error}")))
}

fn add_tree(git: &Git, tree: &mut PlannedTree, cancel: &Cancel) -> Result<(), GitError> {
    if cancel.is_cancelled() {
        return Err(GitError::Cancelled);
    }
    let base = tree.base.clone().ok_or(GitError::BadName)?;
    // The folder of an earlier session that was deleted by hand leaves an entry that would be
    // in the way. The folder is not there now, so taking the entry away removes no file.
    if git.worktrees(&tree.original, cancel)?.iter().any(|known| same_path(&known.path, &tree.path)) {
        git.remove_worktree(&tree.original, &tree.path, cancel)?;
    }
    // Two repositories of a ticket can be two checkouts of one, so the name is looked up again.
    tree.branch = free_branch(git, &tree.original, &tree.branch, cancel)?;
    git.add_worktree(&tree.original, &tree.branch, &tree.path, &base.commit, &Cancel::new())
}

/// Takes the first `made` worktrees of `plan` away again and then the session folder, as far as
/// nothing is in them.
fn undo(git: &Git, plan: &SessionPlan, made: usize, message: String) -> StartError {
    let cancel = Cancel::new();
    let mut left = Vec::new();
    for (index, tree) in plan.trees.iter().enumerate() {
        if index < made && git.status(&tree.path, false, &cancel).is_ok_and(|status| status.is_clean()) {
            let _ = git.remove_worktree(&tree.original, &tree.path, &cancel);
        }
        if tree.path.exists() {
            left.push(tree.path.clone());
        }
    }
    if left.is_empty() {
        let _ = fs::remove_file(plan.folder.join(TICKET_FILE));
        // Only an empty folder goes.
        if fs::remove_dir(&plan.folder).is_err() && plan.folder.exists() {
            left.push(plan.folder.clone());
        }
    }
    StartError { message, left }
}

// ---------- the work ----------

/// What was done in one worktree since it was made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeWork {
    /// The last commit.
    pub head: String,
    /// What the work is compared with: the last commit it shares with the base branch, which is
    /// what GitHub shows in a pull request.
    pub base: String,
    /// Newest first.
    pub commits: Vec<LogEntry>,
    /// The files these commits change.
    pub files: Vec<FileChange>,
    /// The state of the folder, for what is not committed.
    pub status: Status,
}

impl TreeWork {
    /// The committed changes, for [`Git::patch`].
    pub fn changes(&self) -> Changes {
        Changes::Between { from: self.base.clone(), to: self.head.clone() }
    }
}

pub fn tree_work(git: &Git, tree: &SessionTree, cancel: &Cancel) -> Result<TreeWork, GitError> {
    let folder = tree.path.as_path();
    let status = git.status(folder, false, cancel)?;
    let head = status.commit.clone().ok_or(GitError::Unreadable)?;
    // The branch may have taken in newer commits of the base branch; they are not its work.
    let tip = git.origin_branch(folder, &tree.base_branch, cancel)?.unwrap_or_else(|| tree.base_commit.clone());
    let base = git.merge_base(folder, &tip, &head, cancel)?.unwrap_or_else(|| tree.base_commit.clone());
    let changes = Changes::Between { from: base.clone(), to: head.clone() };
    Ok(TreeWork { commits: git.log(folder, &base, &head, cancel)?, files: git.files(folder, &changes, cancel)?, head, base, status })
}

/// Pushes the branch of a worktree to the branch of the same name and returns the commit that
/// is there now. Refused when another branch is checked out in the folder or there is no commit
/// to push. Files that are not committed are not pushed; [`tree_work`] shows them.
pub fn push_tree(git: &Git, tree: &SessionTree, access: Option<&GitHubAccess>, cancel: &Cancel) -> Result<String, GitError> {
    push_checked(git, tree, None, access, cancel)
}

/// A draft authorizes only the commit that was shown in its preview.
pub fn push_reviewed_tree(git: &Git, tree: &SessionTree, expected: &str, origin: super::GitHubOrigin, access: &GitHubAccess, cancel: &Cancel) -> Result<String, GitError> {
    origin.recheck(git, tree, cancel)?;
    push_checked(git, tree, Some(expected), origin.push_access(access), cancel)
}

fn push_checked(git: &Git, tree: &SessionTree, expected: Option<&str>, access: Option<&GitHubAccess>, cancel: &Cancel) -> Result<String, GitError> {
    let status = git.status(&tree.path, false, cancel)?;
    if status.branch.as_deref() != Some(tree.branch.as_str()) {
        return Err(GitError::Refused { message: other_branch(&status, tree) });
    }
    let head = status.commit.ok_or(GitError::Unreadable)?;
    if git.count(&tree.path, &tree.base_commit, &head, cancel)? == 0 {
        return Err(GitError::Refused { message: "There are no commits to push yet.".into() });
    }
    git.push_at(&tree.path, &tree.branch, expected, access.filter(|_| tree.github.is_some()), cancel)
}

fn other_branch(status: &Status, tree: &SessionTree) -> String {
    match &status.branch {
        Some(branch) => format!("The branch {branch} is checked out in the folder, not {}.", tree.branch),
        None => format!("No branch is checked out in the folder. It should be {}.", tree.branch),
    }
}

// ---------- closing ----------

/// What closing means for one worktree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TreeState {
    /// The folder is gone already.
    Gone,
    /// Everything is committed and pushed, or nothing was done. `ignored` are files that git
    /// ignores (`.env`, build output): they would be deleted with the folder, so the person has
    /// to see them before saying yes.
    Removable { ignored: Vec<String> },
    /// Work would be lost. One sentence says which.
    Stays { reason: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeCheck {
    pub repository_id: String,
    pub name: String,
    pub path: PathBuf,
    pub state: TreeState,
}

/// Looks at every worktree of a session. Nothing changes.
pub fn check_close(git: &Git, session: &CodeSession, cancel: &Cancel) -> Vec<TreeCheck> {
    let check = |tree: &SessionTree| TreeCheck {
        repository_id: tree.repository_id.clone(),
        name: tree.name.clone(),
        path: tree.path.clone(),
        state: tree_state(git, tree, cancel).unwrap_or_else(|error| TreeState::Stays { reason: error.to_string() }),
    };
    session.worktrees.iter().map(check).collect()
}

fn tree_state(git: &Git, tree: &SessionTree, cancel: &Cancel) -> Result<TreeState, GitError> {
    let stays = |reason: String| Ok(TreeState::Stays { reason });
    let folder = tree.path.as_path();
    if fs::symlink_metadata(folder).is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound) {
        // On a drive that is not plugged in the work is not gone.
        let drive = folder.ancestors().last().is_some_and(Path::exists);
        return if drive { Ok(TreeState::Gone) } else { stays("The drive of the folder is not connected.".into()) };
    }
    if !tree.is_on_disk() {
        return stays("The folder is not a Git worktree any more.".into());
    }
    let known = match git.worktrees(&tree.original, cancel) {
        Ok(known) => known,
        Err(error) => return stays(format!("{}: {error}", tree.original.display())),
    };
    if !known.iter().any(|known| same_path(&known.path, folder)) {
        return stays(format!("The folder does not belong to {} any more.", tree.original.display()));
    }
    let status = git.status(folder, true, cancel)?;
    if status.branch.as_deref() != Some(tree.branch.as_str()) {
        return stays(other_branch(&status, tree));
    }
    let open = (status.changed.len() + status.untracked.len()) as u64;
    if open > 0 {
        return stays(format!("{} not committed.", plural(open, "file is", "files are")));
    }
    let Some(head) = status.commit.clone() else { return Err(GitError::Unreadable) };
    if git.count(folder, &tree.base_commit, &head, cancel)? > 0 {
        // Safe is what the remote has: in the branch, in the base branch after a merge, or as
        // the head of the pull request.
        let in_pull = tree.pull.as_ref().is_some_and(|pull| pull.head_sha == head);
        let mut missing = None;
        for branch in [&tree.branch, &tree.base_branch] {
            if let Some(remote) = git.origin_branch(folder, branch, cancel)? {
                let count = git.count(folder, &remote, &head, cancel)?;
                missing = Some(missing.map_or(count, |least: u64| least.min(count)));
            }
        }
        match missing {
            _ if in_pull => {}
            Some(0) => {}
            Some(count) => return stays(format!("{} not pushed.", plural(count, "commit is", "commits are"))),
            None => return stays("The commits are not pushed.".into()),
        }
    }
    Ok(TreeState::Removable { ignored: status.ignored })
}

/// What [`close_session`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Closed {
    /// The session as stored now. `closed` only when no worktree is left.
    pub session: CodeSession,
    /// The worktrees that stay, by name, and why.
    pub kept: Vec<(String, String)>,
}

/// Closes a session after the person said yes to `seen` (from [`check_close`]). A worktree goes
/// only when it is still removable now and loses no ignored file the person did not see. What
/// stays keeps the session open. The branches and the commits are never touched, and neither is
/// a `TICKET.md` that someone edited. End the terminals of the session before: a program that
/// works in a folder keeps it in use.
pub fn close_session(git: &Git, store: &mut SessionStore, id: &str, seen: &[TreeCheck], cancel: &Cancel) -> Result<Closed, String> {
    let _claim = store.claim(&store.get(id)?.ticket_id)?;
    // Another program may have changed the record since it was read.
    store.load()?;
    let session = store.get(id)?;
    let mut kept = Vec::new();
    for (tree, now) in session.worktrees.iter().zip(check_close(git, &session, cancel)) {
        if let Err(reason) = close_tree(git, tree, now.state, seen, cancel) {
            kept.push((tree.name.clone(), reason));
        }
    }
    if kept.is_empty() {
        if ticket_file_is_ours(&session) {
            let _ = fs::remove_file(session.folder.join(TICKET_FILE));
        }
        if findings_file_is_ours(&session) {
            let _ = fs::remove_file(session.folder.join(FINDINGS_FILE));
        }
        // Only an empty folder goes: files someone put there stay.
        let _ = fs::remove_dir(&session.folder);
    }
    let closed = kept.is_empty();
    Ok(Closed { session: store.update(id, |session| session.closed = closed)?, kept })
}

fn close_tree(git: &Git, tree: &SessionTree, now: TreeState, seen: &[TreeCheck], cancel: &Cancel) -> Result<(), String> {
    let ignored = match now {
        TreeState::Stays { reason } => return Err(reason),
        TreeState::Gone => {
            // The entry in the original repository is all that is left. Without that repository
            // there is nothing to do.
            let known = git.worktrees(&tree.original, cancel).unwrap_or_default();
            if let Some(known) = known.iter().find(|known| same_path(&known.path, &tree.path)) {
                // When a worktree was deleted, Git may only know its canonical path (for
                // example /private/var/... on macOS). Use the registered path for the removal.
                let _ = git.remove_worktree(&tree.original, &known.path, cancel);
            }
            return Ok(());
        }
        TreeState::Removable { ignored } => ignored,
    };
    let agreed = seen.iter().find(|check| check.repository_id == tree.repository_id && same_path(&check.path, &tree.path));
    let Some(TreeCheck { state: TreeState::Removable { ignored: shown }, .. }) = agreed else {
        return Err("It changed since you looked. Look again before closing.".into());
    };
    if ignored.iter().any(|file| !shown.contains(file)) {
        return Err("There are new files that Git ignores. Look again before closing.".into());
    }
    if is_in_use(&tree.path) {
        return Err("Another program works in the folder. Close it and try again.".into());
    }
    if cancel.is_cancelled() {
        return Err(GitError::Cancelled.to_string());
    }
    // Not cancelled half way: that would leave a part of the files.
    git.remove_worktree(&tree.original, &tree.path, &Cancel::new()).map_err(|error| error.to_string())?;
    if tree.path.exists() { Err("Some files could not be deleted, because another program uses them.".into()) } else { Ok(()) }
}

/// Whether a program has the folder open, for example a terminal that is in it. Windows would
/// refuse to delete it half way through.
fn is_in_use(folder: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const DELETE: u32 = 0x0001_0000;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        const ERROR_SHARING_VIOLATION: i32 = 32;
        let opened = fs::OpenOptions::new().access_mode(DELETE).share_mode(0).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(folder);
        opened.is_err_and(|error| error.raw_os_error() == Some(ERROR_SHARING_VIOLATION))
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::{ffi::OsStrExt, fs::MetadataExt};
        let Ok(folder) = folder.canonicalize() else { return false };
        let Ok(folder_info) = fs::metadata(&folder) else { return false };
        let (device, inode) = (folder_info.dev(), folder_info.ino());
        // On Unix an open cwd does not prevent removal. Query the native process table to
        // preserve a worktree if a shell or another process still works in it.
        let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
        if count <= 0 { return false; }
        let mut pids = vec![0i32; count as usize + 128];
        let bytes = (pids.len() * std::mem::size_of::<i32>()) as i32;
        let read = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
        if read <= 0 { return false; }
        pids.truncate(read as usize);
        let size = std::mem::size_of::<libc::proc_vnodepathinfo>() as i32;
        pids.into_iter().filter(|pid| *pid > 0).any(|pid| {
            let mut info = std::mem::MaybeUninit::<libc::proc_vnodepathinfo>::uninit();
            // SAFETY: the structure is initialized when libproc returns its full size.
            let read = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDVNODEPATHINFO, 0, info.as_mut_ptr().cast(), size) };
            if read != size { return false; }
            let info = unsafe { info.assume_init() };
            let cwd_info = &info.pvi_cdir.vip_vi.vi_stat;
            if cwd_info.vst_dev == device as u32 && cwd_info.vst_ino == inode { return true; }
            let path = &info.pvi_cdir.vip_path;
            // vip_path is a contiguous fixed-size C character buffer.
            let bytes = unsafe { std::slice::from_raw_parts(path.as_ptr().cast::<u8>(), std::mem::size_of_val(path)) };
            let end = bytes.iter().position(|byte| *byte == 0).unwrap_or(bytes.len());
            let cwd = Path::new(std::ffi::OsStr::from_bytes(&bytes[..end]));
            let Ok(cwd) = cwd.canonicalize() else { return false };
            // Compare whole components; a sibling called `folder-copy` is not inside `folder`.
            // The filesystem identity check also handles case-insensitive volumes and aliases.
            cwd.starts_with(&folder) || cwd.ancestors().any(|ancestor| {
                fs::metadata(ancestor).is_ok_and(|meta| meta.dev() == device && meta.ino() == inode)
            })
        })
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = folder;
        false
    }
}

#[cfg(test)]
mod tests {
    use super::super::proc::testing::Lab;
    use super::*;
    use commit_bird_core::workbench::sessions::{PullRef, PullState, plan_session};
    use commit_bird_core::workbench::{Approval, Project, RepoPurpose, Repository, Ticket, TicketRepository, TicketStatus, new_id};

    /// A project with clones, a ticket that changes all of them, and a data folder.
    struct Desk {
        lab: Lab,
        project: Project,
        ticket: Ticket,
    }

    fn go() -> Cancel {
        Cancel::new()
    }

    impl Desk {
        fn empty() -> Self {
            let ticket = Ticket {
                id: new_id(),
                number: 12,
                title: "Speed up the list".into(),
                description: "It is slow.".into(),
                acceptance: vec![],
                questions: vec![],
                excerpt: String::new(),
                suggested_owner: None,
                status: TicketStatus::Todo,
                workspace: "personal".into(),
                project_id: None,
                repositories: vec![],
                meeting_id: None,
                meeting_title: String::new(),
                created_at: 1,
                updated_at: 1,
                revision: 1,
                approval: Some(Approval { at: 1, revision: 1 }),
                remote: None,
            };
            Self { lab: Lab::new(), project: Project::new("Shop"), ticket }
        }

        fn with(names: &[&str]) -> Self {
            let mut desk = Self::empty();
            for name in names {
                let path = desk.lab.cloned(name, "main");
                desk.add(name, path);
            }
            desk
        }

        fn add(&mut self, name: &str, path: PathBuf) {
            let repository = Repository { path: Some(path), ..Repository::new(name) };
            self.ticket.repositories.push(TicketRepository { repository_id: repository.id.clone(), purpose: RepoPurpose::Change });
            self.project.repositories.push(repository);
        }

        fn path(&self, index: usize) -> &Path {
            self.project.repositories[index].path.as_deref().unwrap()
        }

        fn root(&self) -> PathBuf {
            self.lab.root.join("my sessions")
        }

        fn store(&self) -> SessionStore {
            let mut store = SessionStore::new(self.lab.root.join("data"));
            store.load().unwrap();
            store
        }

        fn plan(&self) -> SessionPlan {
            plan_session(&self.ticket, Some(&self.project), &self.root()).unwrap()
        }

        fn checked(&self) -> SessionPlan {
            check_plan(&self.lab.git(), self.plan(), None, &go()).unwrap()
        }

        fn start(&self) -> CodeSession {
            match create_session(&self.lab.git(), &self.checked(), &mut self.store(), &go()).unwrap() {
                Started::New(session) => session,
                Started::Existing(_) => panic!("it exists already"),
            }
        }

        fn close(&self, session: &CodeSession) -> Closed {
            let git = self.lab.git();
            let seen = check_close(&git, session, &go());
            close_session(&git, &mut self.store(), &session.id, &seen, &go()).unwrap()
        }

        fn state(&self, session: &CodeSession, index: usize) -> TreeState {
            check_close(&self.lab.git(), session, &go()).remove(index).state
        }
    }

    fn reason(state: TreeState) -> String {
        match state {
            TreeState::Stays { reason } => reason,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_session_has_a_worktree_per_repository_and_leaves_the_checkouts_alone() {
        let desk = Desk::with(&["api", "web"]);
        std::fs::write(desk.path(0).join("a.txt"), "changed\n").unwrap();
        std::fs::write(desk.path(0).join(".env"), "SECRET=1\n").unwrap();
        let theirs = desk.lab.someone_pushes("api", "main", "b.txt");
        let before = [desk.lab.snapshot(desk.path(0)), desk.lab.snapshot(desk.path(1))];
        let plan = desk.checked();
        assert!(!plan.folder.exists(), "the check made something");
        assert!(plan.notes.iter().any(|n| n == "api has 2 files that are not committed. They stay in your folder and will not be in the new one."), "{:?}", plan.notes);
        assert_eq!(plan.trees[0].base, Some(PlannedBase { branch: "main".into(), commit: theirs.clone(), local: false }));
        let session = desk.start();
        assert_eq!([desk.lab.snapshot(desk.path(0)), desk.lab.snapshot(desk.path(1))], before);
        assert_eq!(session.folder, desk.root().join("ticket-12-speed-up-the-list"));
        let names: Vec<_> = session.worktrees.iter().map(|t| (t.name.as_str(), t.path.clone(), t.branch.as_str())).collect();
        assert_eq!(
            names,
            [
                ("api", session.folder.join("api"), "ticket-12-speed-up-the-list"),
                ("web", session.folder.join("web"), "ticket-12-speed-up-the-list"),
            ]
        );
        assert!(session.worktrees.iter().all(SessionTree::is_on_disk));
        assert!(session.worktrees[0].path.join("b.txt").exists() && !session.worktrees[0].path.join(".env").exists());
        let text = std::fs::read_to_string(session.folder.join(TICKET_FILE)).unwrap();
        assert!(text.contains("It is slow.") && text.contains("branch `ticket-12-speed-up-the-list`, made from `main`"), "{text}");
        assert!(ticket_file_is_ours(&session));
        assert_eq!(desk.store().list(), [session]);
    }

    #[test]
    fn a_second_start_opens_the_first_session_even_at_the_same_moment() {
        let desk = Desk::with(&["api"]);
        let plan = desk.checked();
        let results: Vec<_> = std::thread::scope(|scope| {
            let start = || create_session(&desk.lab.git(), &plan, &mut desk.store(), &go());
            let threads: Vec<_> = (0..4).map(|_| scope.spawn(start)).collect();
            threads.into_iter().map(|thread| thread.join().unwrap()).collect()
        });
        let new = results.iter().filter(|r| matches!(r, Ok(Started::New(_)))).count();
        assert_eq!(new, 1, "{results:?}");
        for result in &results {
            match result {
                Ok(started) => assert_eq!(started.session().ticket_id, desk.ticket.id),
                // It came while the first one was still at work.
                Err(error) => assert_eq!((error.message.as_str(), error.left.len()), ("This ticket is being started or closed already.", 0)),
            }
        }
        assert_eq!(desk.store().list().len(), 1);
        let again = create_session(&desk.lab.git(), &plan, &mut desk.store(), &go()).unwrap();
        assert_eq!(again, Started::Existing(desk.store().list().remove(0)));
        assert_eq!(desk.lab.git().worktrees(desk.path(0), &go()).unwrap().len(), 2);
    }

    #[test]
    fn when_the_second_repository_fails_the_first_worktree_goes_again() {
        let mut desk = Desk::with(&["api"]);
        // A file whose path does not fit in the session folder, but does in this clone.
        let long = format!("{}/{}/{}/f.txt", "d".repeat(60), "e".repeat(60), "f".repeat(60));
        let web = desk.lab.repository("w", "main");
        desk.lab.run(&web, &["config", "core.longpaths", "true"]);
        desk.lab.commit(&web, &long, "x\n", "Long");
        desk.lab.run(&web, &["config", "--unset", "core.longpaths"]);
        desk.add("web", web.clone());
        let before = desk.lab.snapshot(desk.path(0));
        let plan = desk.checked();
        if !cfg!(windows) {
            return;
        }
        let error = create_session(&desk.lab.git(), &plan, &mut desk.store(), &go()).unwrap_err();
        assert_eq!(error.message, format!("web could not be prepared. {}", GitError::PathTooLong));
        assert_eq!(error.left, Vec::<PathBuf>::new());
        assert!(!plan.folder.exists() && desk.store().list().is_empty());
        assert_eq!(desk.lab.snapshot(desk.path(0)), before);
        assert_eq!(desk.lab.git().worktrees(desk.path(0), &go()).unwrap().len(), 1);
        // The branch of the first try stays, so the next start has the next name, and says so.
        desk.ticket.repositories.pop();
        let plan = desk.checked();
        assert_eq!(plan.trees[0].branch, "ticket-12-speed-up-the-list-2");
        assert!(plan.notes.iter().any(|n| n == "api has a branch ticket-12-speed-up-the-list already, so the new one is ticket-12-speed-up-the-list-2."), "{:?}", plan.notes);
    }

    #[test]
    fn a_worktree_that_is_not_clean_stays_when_the_start_fails() {
        let desk = Desk::with(&["api", "web"]);
        // The hook of the first repository leaves a new file, the second one stops.
        desk.lab.hook(desk.path(0), "post-checkout", "echo made > generated.txt");
        let mut plan = desk.checked();
        plan.trees[1].base.as_mut().unwrap().commit = "0".repeat(40);
        let error = create_session(&desk.lab.git(), &plan, &mut desk.store(), &go()).unwrap_err();
        assert!(error.message.starts_with("web could not be prepared. "), "{error}");
        assert_eq!(error.left, [plan.trees[0].path.clone()]);
        assert!(error.to_string().contains("is still there") && plan.trees[0].path.join("generated.txt").exists());
    }

    #[test]
    fn cancelling_leaves_nothing_behind() {
        let desk = Desk::with(&["api"]);
        let plan = desk.checked();
        let cancel = Cancel::new();
        cancel.cancel();
        let error = create_session(&desk.lab.git(), &plan, &mut desk.store(), &cancel).unwrap_err();
        assert_eq!((error.message.as_str(), error.left.len(), plan.folder.exists()), ("The start was cancelled.", 0, false));
        assert_eq!(check_plan(&desk.lab.git(), desk.plan(), None, &cancel).unwrap_err(), [Problem::Git { name: None, message: "Cancelled.".into() }]);
        let missing = Git::new(desk.lab.root.join("nothing.exe"));
        let problems = check_plan(&missing, desk.plan(), None, &go()).unwrap_err();
        assert!(problems.len() == 1 && problems[0].to_string().starts_with("Git is not installed."), "{problems:?}");
    }

    #[test]
    fn without_the_network_the_work_starts_from_what_this_pc_has() {
        let desk = Desk::with(&["api"]);
        let known = desk.lab.run(desk.path(0), &["rev-parse", "origin/main"]);
        desk.lab.someone_pushes("api", "main", "b.txt");
        std::fs::rename(desk.lab.remote_of("api"), desk.lab.root.join("moved.git")).unwrap();
        // Commits that are only on the local main are not the base.
        desk.lab.commit(desk.path(0), "mine.txt", "x\n", "Mine");
        let plan = desk.checked();
        assert_eq!(plan.trees[0].base, Some(PlannedBase { branch: "main".into(), commit: known.clone(), local: true }));
        let note = format!("api: {} The work starts from main as this PC last saw it, at {}.", GitError::Unreachable, &known[..7]);
        assert!(plan.notes.contains(&note), "{:?}", plan.notes);
        create_session(&desk.lab.git(), &plan, &mut desk.store(), &go()).unwrap();
    }

    #[test]
    fn the_base_is_the_default_branch_whatever_it_is_called_and_whatever_is_checked_out() {
        let mut desk = Desk::empty();
        let trunk = desk.lab.cloned("trunk", "trunk");
        let detached = desk.lab.cloned("detached", "main");
        let no_head = desk.lab.cloned("no-head", "main");
        let alone = desk.lab.repository("alone", "develop");
        let odd = desk.lab.cloned("odd", "release");
        // Another branch is checked out, and the project remembers that one.
        desk.lab.run(&trunk, &["checkout", "-q", "-b", "feature/x"]);
        desk.lab.commit(&trunk, "x.txt", "x\n", "X");
        desk.lab.run(&detached, &["checkout", "-q", "--detach"]);
        desk.lab.commit(&detached, "x.txt", "x\n", "Loose");
        desk.lab.run(&no_head, &["update-ref", "--no-deref", "-d", "refs/remotes/origin/HEAD"]);
        desk.lab.run(&no_head, &["checkout", "-q", "-b", "feature/y"]);
        // No origin/HEAD, no main, no master: what the project remembers is all there is.
        desk.lab.run(&odd, &["update-ref", "--no-deref", "-d", "refs/remotes/origin/HEAD"]);
        for (name, path) in [("trunk", trunk), ("detached", detached), ("no-head", no_head), ("alone", alone), ("odd", odd)] {
            desk.add(name, path);
        }
        for (index, branch) in [(0, "feature/x"), (2, "feature/y"), (4, "release")] {
            desk.project.repositories[index].default_branch = Some(branch.into());
        }
        desk.project.repositories[1].default_branch = Some("--not a branch".into());
        let plan = desk.checked();
        let bases: Vec<_> = plan.trees.iter().map(|t| (t.name.as_str(), t.base.as_ref().unwrap().branch.as_str(), t.base.as_ref().unwrap().local)).collect();
        assert_eq!(bases, [("trunk", "trunk", false), ("detached", "main", false), ("no-head", "main", false), ("alone", "develop", true), ("odd", "release", false)]);
        assert!(plan.notes.iter().any(|n| n.starts_with("alone: The repository has no remote called origin. The work starts from your local branch develop, at ")), "{:?}", plan.notes);
        let session = match create_session(&desk.lab.git(), &plan, &mut desk.store(), &go()).unwrap() {
            Started::New(session) => session,
            other => panic!("{other:?}"),
        };
        assert!(!session.worktrees[0].path.join("x.txt").exists() && !session.worktrees[1].path.join("x.txt").exists());
    }

    #[test]
    fn local_commits_on_the_base_branch_are_mentioned() {
        let desk = Desk::with(&["api"]);
        desk.lab.commit(desk.path(0), "mine.txt", "x\n", "Mine");
        let plan = desk.checked();
        assert!(plan.notes.iter().any(|n| n == "api has 1 commit on your local main that the remote does not have. The new folder starts without them."), "{:?}", plan.notes);
    }

    #[test]
    fn repositories_that_cannot_start_are_named() {
        let mut desk = Desk::empty();
        let empty = desk.lab.root.join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        desk.lab.run(&empty, &["init", "-q"]);
        // Detached, without a remote and without main or master.
        let loose = desk.lab.repository("loose", "x");
        desk.lab.run(&loose, &["checkout", "-q", "--detach"]);
        desk.lab.run(&loose, &["branch", "-q", "-D", "x"]);
        let broken = desk.lab.root.join("broken");
        std::fs::create_dir_all(broken.join(".git")).unwrap();
        // Pass the folder picker’s HEAD check, but leave the object database missing.
        // This exercises Git's own validation after the initial repository check.
        std::fs::write(broken.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        for (name, path) in [("empty", empty), ("loose", loose), ("broken", broken)] {
            desk.add(name, path);
        }
        let problems = check_plan(&desk.lab.git(), desk.plan(), None, &go()).unwrap_err();
        assert_eq!(
            problems,
            [
                Problem::NoCommits { name: "empty".into() },
                Problem::NoBase { name: "loose".into() },
                Problem::Git { name: Some("broken".into()), message: GitError::NotARepository.to_string() },
            ]
        );
    }

    #[test]
    fn a_branch_on_the_remote_counts_as_taken() {
        let desk = Desk::with(&["api"]);
        let git = desk.lab.git();
        desk.lab.run(desk.path(0), &["push", "-q", "origin", "HEAD:refs/heads/ticket-12-speed-up-the-list"]);
        assert_eq!(git.local_branch(desk.path(0), "ticket-12-speed-up-the-list", &go()), Ok(None));
        assert_eq!(desk.checked().trees[0].branch, "ticket-12-speed-up-the-list-2");
    }

    #[test]
    fn two_checkouts_of_one_repository_get_two_branches() {
        let mut desk = Desk::with(&["api"]);
        let second = desk.lab.root.join("code").join("second");
        desk.lab.run(desk.path(0), &["worktree", "add", "-q", "--detach", second.to_str().unwrap()]);
        desk.add("second", second);
        let session = desk.start();
        let branches: Vec<_> = session.worktrees.iter().map(|t| t.branch.as_str()).collect();
        assert_eq!(branches, ["ticket-12-speed-up-the-list", "ticket-12-speed-up-the-list-2"]);
        let text = std::fs::read_to_string(session.folder.join(TICKET_FILE)).unwrap();
        assert!(text.contains("branch `ticket-12-speed-up-the-list-2`"));
        assert!(desk.close(&session).session.closed);
    }

    #[test]
    fn a_session_folder_deleted_by_hand_can_be_closed_and_started_again() {
        let desk = Desk::with(&["api"]);
        let session = desk.start();
        let tree = &session.worktrees[0];
        let commit = desk.lab.commit(&tree.path, "b.txt", "b\n", "Work");
        std::fs::remove_dir_all(&session.folder).unwrap();
        assert!(!tree.is_on_disk());
        assert_eq!(tree_work(&desk.lab.git(), tree, &go()), Err(GitError::NoFolder));
        assert_eq!(desk.state(&session, 0), TreeState::Gone);
        let closed = desk.close(&session);
        assert!(closed.session.closed && closed.kept.is_empty());
        assert_eq!(desk.lab.git().worktrees(desk.path(0), &go()).unwrap().len(), 1, "the entry is gone");
        // The commits are still in the repository, and the next start takes the next name.
        assert_eq!(desk.lab.git().local_branch(desk.path(0), &tree.branch, &go()).unwrap(), Some(commit));
        let again = desk.start();
        assert_eq!((again.worktrees[0].branch.as_str(), &again.folder), ("ticket-12-speed-up-the-list-2", &session.folder));
        // The same without closing first, when the record is lost as well.
        std::fs::remove_dir_all(&again.folder).unwrap();
        std::fs::remove_dir_all(desk.store().sessions_dir()).unwrap();
        assert_eq!(desk.start().worktrees[0].branch, "ticket-12-speed-up-the-list-3");
    }

    #[test]
    fn a_session_file_that_cannot_be_read_stops_a_second_session() {
        let desk = Desk::with(&["api"]);
        let session = desk.start();
        let file = desk.store().sessions_dir().join(format!("{}.json", session.id));
        let newer = std::fs::read_to_string(&file).unwrap().replace("\"version\":1", "\"version\":2");
        std::fs::write(&file, &newer).unwrap();
        std::fs::rename(&session.folder, desk.lab.root.join("elsewhere")).unwrap();
        let error = create_session(&desk.lab.git(), &desk.checked(), &mut desk.store(), &go()).unwrap_err();
        assert!(error.message.contains("newer version"), "{error}");
        assert_eq!((std::fs::read_to_string(&file).unwrap(), session.folder.exists()), (newer, false));
    }

    #[test]
    fn closing_keeps_work_and_says_why() {
        let desk = Desk::with(&["api", "web"]);
        let git = desk.lab.git();
        let session = desk.start();
        let (api, web) = (&session.worktrees[0], &session.worktrees[1]);
        std::fs::write(api.path.join("new.txt"), "x").unwrap();
        assert_eq!(reason(desk.state(&session, 0)), "1 file is not committed.");
        // The same when the person told git not to show new files.
        desk.lab.config("[status]\n\tshowUntrackedFiles = no\n");
        assert_eq!(reason(desk.state(&session, 0)), "1 file is not committed.");
        desk.lab.run(&api.path, &["add", "new.txt"]);
        desk.lab.run(&api.path, &["commit", "-q", "-m", "New"]);
        assert_eq!(reason(desk.state(&session, 0)), "1 commit is not pushed.");
        // The one that is untouched goes, the other one stays and keeps the session open.
        let closed = desk.close(&session);
        assert_eq!(closed.kept, [("api".to_string(), "1 commit is not pushed.".to_string())]);
        assert!(!closed.session.closed && closed.session.worktrees.len() == 2);
        assert!(api.is_on_disk() && !web.path.exists() && session.folder.join(TICKET_FILE).exists());
        // Another branch in the folder.
        desk.lab.run(&api.path, &["checkout", "-q", "-b", "mine"]);
        assert_eq!(reason(desk.state(&session, 0)), "The branch mine is checked out in the folder, not ticket-12-speed-up-the-list.");
        assert!(push_tree(&git, api, None, &go()).unwrap_err().to_string().contains("The branch mine is checked out"));
        desk.lab.run(&api.path, &["checkout", "-q", "--detach"]);
        assert!(reason(desk.state(&session, 0)).starts_with("No branch is checked out"));
        desk.lab.run(&api.path, &["checkout", "-q", &api.branch]);
        // Pushed: now it can go, and the branch stays.
        let head = push_tree(&git, api, None, &go()).unwrap();
        let closed = desk.close(&session);
        assert_eq!((closed.session.closed, closed.kept.len(), session.folder.exists()), (true, 0, false));
        assert_eq!(git.local_branch(desk.path(0), &api.branch, &go()).unwrap(), Some(head));
        assert_eq!(desk.store().for_ticket(&desk.ticket.id), None);
    }

    #[test]
    fn a_repository_or_drive_that_is_away_keeps_the_session() {
        let desk = Desk::with(&["api"]);
        let mut session = desk.start();
        let (original, moved) = (desk.path(0).to_path_buf(), desk.lab.root.join("moved"));
        std::fs::rename(&original, &moved).unwrap();
        assert_eq!(reason(desk.state(&session, 0)), format!("{}: The folder is not there any more.", original.display()));
        let closed = desk.close(&session);
        assert!(!closed.session.closed && session.worktrees[0].path.join("a.txt").exists());
        std::fs::rename(&moved, &original).unwrap();
        let free = ('D'..='Z').rev().map(|letter| PathBuf::from(format!("{letter}:\\"))).find(|root| !root.exists());
        if let (true, Some(root)) = (cfg!(windows), free) {
            session.worktrees[0].path = root.join("s").join("api");
            assert_eq!(reason(desk.state(&session, 0)), "The drive of the folder is not connected.");
        }
    }

    #[test]
    fn merged_work_can_go_after_the_remote_branch_was_deleted() {
        let desk = Desk::with(&["api"]);
        let mut session = desk.start();
        let tree = session.worktrees[0].clone();
        let head = desk.lab.commit(&tree.path, "b.txt", "b\n", "Work");
        // Squashed on GitHub: no branch has the commit, but the pull request had it as its head.
        assert!(matches!(desk.state(&session, 0), TreeState::Stays { .. }));
        let pull = |head: &str| PullRef {
            repository: "acme/api".into(),
            number: 3,
            url_path: "acme/api/pull/3".into(),
            draft: false,
            state: PullState::Merged,
            head_sha: head.into(),
            checked_at: 1,
        };
        session.worktrees[0].pull = Some(pull(&"1".repeat(40)));
        assert!(matches!(desk.state(&session, 0), TreeState::Stays { .. }));
        session.worktrees[0].pull = Some(pull(&head));
        assert!(matches!(desk.state(&session, 0), TreeState::Removable { .. }));
        // Merged with a merge commit: the base branch has it.
        session.worktrees[0].pull = None;
        desk.lab.run(&tree.path, &["push", "-q", "origin", "HEAD:refs/heads/main"]);
        assert!(matches!(desk.state(&session, 0), TreeState::Removable { .. }));
    }

    #[test]
    fn ignored_files_are_shown_before_they_go() {
        let mut desk = Desk::empty();
        let api = desk.lab.repository("seeds/api", "main");
        desk.lab.commit(&api, ".gitignore", ".env\nbuild/\n", "Ignore");
        desk.add("api", api);
        let git = desk.lab.git();
        let session = desk.start();
        let path = session.worktrees[0].path.clone();
        std::fs::write(path.join(".env"), "SECRET=1").unwrap();
        let seen = check_close(&git, &session, &go());
        assert_eq!(seen[0].state, TreeState::Removable { ignored: vec![".env".into()] });
        // Something new that the person did not see.
        std::fs::create_dir_all(path.join("build")).unwrap();
        std::fs::write(path.join("build").join("x"), "x").unwrap();
        let closed = close_session(&git, &mut desk.store(), &session.id, &seen, &go()).unwrap();
        assert!(closed.kept[0].1.contains("ignores") && path.join(".env").exists(), "{closed:?}");
        // Nobody looked at all.
        let closed = close_session(&git, &mut desk.store(), &session.id, &[], &go()).unwrap();
        assert!(closed.kept[0].1.contains("Look again") && path.exists());
        assert!(desk.close(&session).session.closed && !path.exists());
    }

    #[test]
    fn closing_keeps_what_another_program_wrote_into_the_record() {
        let desk = Desk::with(&["api"]);
        let git = desk.lab.git();
        let session = desk.start();
        let mut old = desk.store();
        desk.store().update(&session.id, |session| session.shell = Some("pwsh".into())).unwrap();
        let seen = check_close(&git, &session, &go());
        let closed = close_session(&git, &mut old, &session.id, &seen, &go()).unwrap();
        assert!(closed.session.closed);
        assert_eq!(desk.store().get(&session.id).unwrap().shell.as_deref(), Some("pwsh"));
    }

    #[test]
    fn what_someone_put_into_the_session_folder_stays() {
        let desk = Desk::with(&["api"]);
        let session = desk.start();
        let file = session.folder.join(TICKET_FILE);
        std::fs::write(&file, "my own notes").unwrap();
        assert!(desk.close(&session).session.closed);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "my own notes");
        // The folder is in the way of the next start, and the plan says so.
        let problems = plan_session(&desk.ticket, Some(&desk.project), &desk.root()).unwrap_err();
        assert_eq!(problems, [Problem::FolderExists { path: session.folder }]);
    }

    #[cfg(windows)]
    #[test]
    fn a_folder_that_a_program_works_in_stays_whole() {
        use std::os::windows::fs::OpenOptionsExt;
        let desk = Desk::with(&["api"]);
        let session = desk.start();
        let path = &session.worktrees[0].path;
        // The way a program holds its working folder: shared for reading and writing only.
        let held = fs::OpenOptions::new().read(true).share_mode(3).custom_flags(0x0200_0000).open(path).unwrap();
        let closed = desk.close(&session);
        assert_eq!(closed.kept, [("api".to_string(), "Another program works in the folder. Close it and try again.".to_string())]);
        assert!(path.join("a.txt").exists() && session.worktrees[0].is_on_disk());
        drop(held);
        assert!(desk.close(&session).session.closed);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_folder_that_a_program_works_in_stays_whole() {
        struct Running(std::process::Child);
        impl Drop for Running {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let desk = Desk::with(&["api"]);
        let session = desk.start();
        let path = &session.worktrees[0].path;
        let held = Running(std::process::Command::new("/bin/sleep").arg("30").current_dir(path).spawn().unwrap());
        let closed = desk.close(&session);
        assert_eq!(closed.kept, [("api".to_string(), "Another program works in the folder. Close it and try again.".to_string())]);
        assert!(path.join("a.txt").exists() && session.worktrees[0].is_on_disk());
        drop(held);
        assert!(desk.close(&session).session.closed);
    }

    #[test]
    fn the_work_is_compared_with_the_base_branch() {
        let desk = Desk::with(&["api"]);
        let git = desk.lab.git();
        let session = desk.start();
        let tree = &session.worktrees[0];
        let nothing = tree_work(&git, tree, &go()).unwrap();
        assert!(nothing.commits.is_empty() && nothing.files.is_empty() && nothing.status.is_clean());
        assert_eq!(push_tree(&git, tree, None, &go()).unwrap_err().to_string(), "Git refused this: There are no commits to push yet.");
        desk.lab.commit(&tree.path, "mine.txt", "one\n", "Mine");
        // The CLI takes in what others pushed to main. That is not its work.
        let theirs = desk.lab.someone_pushes("api", "main", "theirs.txt");
        git.fetch(&tree.path, "main", None, &go()).unwrap();
        desk.lab.run(&tree.path, &["merge", "-q", "--no-edit", "origin/main"]);
        std::fs::write(tree.path.join("open.txt"), "x").unwrap();
        let work = tree_work(&git, tree, &go()).unwrap();
        assert_eq!(work.base, theirs);
        assert_eq!(work.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["mine.txt"]);
        assert!(work.commits.iter().any(|c| c.subject == "Mine") && !work.commits.iter().any(|c| c.subject == "Theirs"));
        assert_eq!(work.status.untracked, ["open.txt"]);
        assert!(git.patch(&tree.path, &work.changes(), &go()).unwrap().text.contains("+++ b/mine.txt"));
    }
}
