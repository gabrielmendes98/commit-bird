//! Reading what git prints. Names, subjects and paths are text of other people: they are
//! bounded and used as plain text, never as a command or as a path outside the repository.

use std::path::PathBuf;

use commit_bird_core::workbench::sessions::is_commit;

use super::error::{GitError, clean, hide_credentials};

/// Longest name or subject kept of a commit.
const TEXT_MAX: usize = 300;

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// One plain line for showing.
fn line(value: &str) -> String {
    let value: String = hide_credentials(value).chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    value.trim().chars().take(TEXT_MAX).collect()
}

/// `git version 2.35.1.windows.2` as `("2.35.1.windows.2", 2, 35)`.
pub(super) fn version(stdout: &[u8]) -> Result<(String, u32, u32), GitError> {
    let text = text(stdout);
    let found = text.lines().next().and_then(|l| l.strip_prefix("git version ")).map(str::trim).ok_or(GitError::Unreadable)?;
    let found = found.split_whitespace().next().unwrap_or("");
    let mut numbers = found.split('.').map(|part| part.parse::<u32>().ok());
    match (numbers.next().flatten(), numbers.next().flatten()) {
        (Some(major), Some(minor)) if found.len() <= 40 => Ok((found.to_string(), major, minor)),
        _ => Err(GitError::Unreadable),
    }
}

/// One commit id, alone on its line.
pub(super) fn commit(stdout: &[u8]) -> Result<String, GitError> {
    let id = text(stdout).trim().to_string();
    if is_commit(&id) { Ok(id) } else { Err(GitError::Unreadable) }
}

/// A worktree of a repository.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Worktree {
    pub path: PathBuf,
    pub commit: Option<String>,
    /// `None` when no branch is checked out.
    pub branch: Option<String>,
    pub locked: bool,
    /// The folder is gone, only the entry is left.
    pub prunable: bool,
}

/// `worktree list --porcelain`: blocks of lines, the first one `worktree <path>`.
pub(super) fn worktrees(stdout: &[u8]) -> Vec<Worktree> {
    let mut all: Vec<Worktree> = Vec::new();
    for line in text(stdout).lines() {
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        if key == "worktree" {
            all.push(Worktree { path: PathBuf::from(value), ..Worktree::default() });
            continue;
        }
        let Some(tree) = all.last_mut() else { continue };
        match key {
            "HEAD" => tree.commit = Some(value.to_string()).filter(|id| is_commit(id)),
            "branch" => tree.branch = value.strip_prefix("refs/heads/").map(str::to_string),
            "locked" => tree.locked = true,
            "prunable" => tree.prunable = true,
            _ => {}
        }
    }
    all
}

/// The state of a working folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// `None` when the repository has no commits.
    pub commit: Option<String>,
    /// `None` when no branch is checked out.
    pub branch: Option<String>,
    /// Files that git tracks and that differ from the last commit, conflicts included.
    pub changed: Vec<String>,
    /// Files and folders git does not track and does not ignore.
    pub untracked: Vec<String>,
    /// Files and folders that are ignored. Only when they were asked for.
    pub ignored: Vec<String>,
}

impl Status {
    /// Nothing to commit. Ignored files do not count.
    pub fn is_clean(&self) -> bool {
        self.changed.is_empty() && self.untracked.is_empty()
    }
}

/// `status --porcelain=v2 --branch -z`.
pub(super) fn status(stdout: &[u8]) -> Result<Status, GitError> {
    let mut status = Status::default();
    let mut records = stdout.split(|b| *b == 0).filter(|r| !r.is_empty());
    let mut head = false;
    while let Some(record) = records.next() {
        let record = text(record);
        // Everything after the fixed number of fields is the path, spaces included.
        let path = |fields: usize| record.splitn(fields + 1, ' ').nth(fields).map(str::to_string).ok_or(GitError::Unreadable);
        match record.as_bytes()[0] {
            b'#' => {
                if let Some(id) = record.strip_prefix("# branch.oid ") {
                    status.commit = Some(id.to_string()).filter(|id| is_commit(id));
                    head = true;
                } else if let Some(name) = record.strip_prefix("# branch.head ") {
                    status.branch = Some(name.to_string()).filter(|name| name != "(detached)");
                }
            }
            b'1' => status.changed.push(path(8)?),
            b'2' => {
                status.changed.push(path(9)?);
                // The old path of a rename is a record of its own.
                records.next();
            }
            b'u' => status.changed.push(path(10)?),
            b'?' => status.untracked.push(path(1)?),
            b'!' => status.ignored.push(path(1)?),
            _ => return Err(GitError::Unreadable),
        }
    }
    if head { Ok(status) } else { Err(GitError::Unreadable) }
}

/// A commit for showing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogEntry {
    pub commit: String,
    pub author: String,
    /// Seconds since the Unix epoch.
    pub time: i64,
    pub subject: String,
}

/// `log -z` with the four fields of our format, each ended by a NUL.
pub(super) fn log(stdout: &[u8]) -> Result<Vec<LogEntry>, GitError> {
    let fields: Vec<String> = stdout.split(|b| *b == 0).map(text).collect();
    let fields = if fields.last().is_some_and(String::is_empty) { &fields[..fields.len() - 1] } else { &fields[..] };
    if fields.len() % 4 != 0 {
        return Err(GitError::Unreadable);
    }
    fields
        .chunks(4)
        .map(|f| {
            let commit = f[0].trim();
            let time = f[2].parse().map_err(|_| GitError::Unreadable)?;
            if !is_commit(commit) {
                return Err(GitError::Unreadable);
            }
            Ok(LogEntry { commit: commit.to_string(), author: line(&f[1]), time, subject: line(&f[3]) })
        })
        .collect()
}

/// Only the subjects survive the callback. The extra record distinguishes an
/// exact limit from a truncated scan without another Git process.
#[derive(Debug, PartialEq, Eq)]
pub struct DraftLog {
    pub subjects: Vec<String>,
    pub truncated: bool,
}

pub(super) fn draft_log(stdout: &[u8], max: usize, mut inspect: impl FnMut(&str)) -> Result<DraftLog, GitError> {
    let mut log = DraftLog { subjects: Vec::new(), truncated: false };
    if stdout.is_empty() { return Ok(log); }
    let mut fields = stdout.strip_suffix(&[0]).ok_or(GitError::Unreadable)?.split(|b| *b == 0);
    while let Some(subject) = fields.next() {
        let message = fields.next().ok_or(GitError::Unreadable)?;
        if log.subjects.len() == max {
            log.truncated = true;
            break;
        }
        log.subjects.push(line(&String::from_utf8_lossy(subject)));
        inspect(&String::from_utf8_lossy(message));
    }
    Ok(log)
}

/// A changed file with its line counts. Both are `None` for a binary file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileChange {
    /// Relative to the repository, with `/`.
    pub path: String,
    /// The path before a rename.
    pub old_path: Option<String>,
    pub added: Option<u64>,
    pub removed: Option<u64>,
}

/// `diff --numstat -z`: `added<TAB>removed<TAB>path`, where a rename has an empty path and
/// the old and new path as the next two records.
pub(super) fn numstat(stdout: &[u8]) -> Result<Vec<FileChange>, GitError> {
    let mut files = Vec::new();
    let mut records = stdout.split(|b| *b == 0);
    while let Some(record) = records.next() {
        if record.is_empty() {
            continue;
        }
        let record = text(record);
        let mut parts = record.splitn(3, '\t');
        let (Some(added), Some(removed), Some(path)) = (parts.next(), parts.next(), parts.next()) else {
            return Err(GitError::Unreadable);
        };
        let count = |value: &str| if value == "-" { Ok(None) } else { value.parse().map(Some).map_err(|_| GitError::Unreadable) };
        let (path, old_path) = if path.is_empty() {
            let old = records.next().map(text).ok_or(GitError::Unreadable)?;
            (records.next().map(text).ok_or(GitError::Unreadable)?, Some(old))
        } else {
            (path.to_string(), None)
        };
        if path.is_empty() {
            return Err(GitError::Unreadable);
        }
        files.push(FileChange { path, old_path, added: count(added)?, removed: count(removed)? });
    }
    Ok(files)
}

/// The line of git's error output that says the most: the last `fatal:`, else the last
/// `error:`, else the last line.
fn main_line(stderr: &str) -> &str {
    let lines = || stderr.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("hint:"));
    let with = |start: &str| lines().rfind(|l| l.starts_with(start)).map(|l| l[start.len()..].trim());
    with("fatal:").or_else(|| with("error:")).or_else(|| lines().next_back()).unwrap_or("")
}

/// What a failed command means. The words are the English ones: the environment asks for them.
pub(super) fn error(stderr: &[u8], secrets: &[&str]) -> GitError {
    let stderr = text(stderr);
    let has = |words: &[&str]| words.iter().any(|word| stderr.contains(word));
    if has(&["detected dubious ownership", "unsafe repository"]) {
        GitError::NotTrusted
    } else if has(&["'origin' does not appear to be a git repository", "No such remote"]) {
        GitError::NoRemote
    } else if has(&["not a git repository"]) {
        GitError::NotARepository
    } else if has(&["couldn't find remote ref"]) {
        GitError::NoSuchBranch
    } else if has(&["a branch named"]) {
        GitError::BranchExists
    } else if has(&["ilename too long", "ile name too long"]) {
        GitError::PathTooLong
    } else if has(&["contains modified or untracked files"]) {
        GitError::NotClean
    } else if has(&[
        "could not read Username",
        "could not read Password",
        "Authentication failed",
        "Permission denied (",
        "returned error: 401",
        "returned error: 403",
        "Repository not found",
        "repository not found",
    ]) {
        GitError::NoAccess
    } else if has(&[
        "unable to access",
        "Could not resolve host",
        "Could not resolve hostname",
        "Connection refused",
        "Connection timed out",
        "Connection reset",
        "Connection closed",
        "Network is unreachable",
        "Could not read from remote repository",
        "the remote end hung up",
        "early EOF",
        "RPC failed",
    ]) {
        GitError::Unreachable
    } else if has(&["already exists"]) {
        GitError::FolderExists
    } else {
        GitError::Refused { message: clean(main_line(&stderr), secrets) }
    }
}

/// What a failed push means. `stdout` has one line per ref (`--porcelain`), where `!` is a ref
/// the remote or git turned down; without one, nothing was sent.
pub(super) fn push_error(stdout: &[u8], stderr: &[u8], secrets: &[&str]) -> GitError {
    let stdout = text(stdout);
    let refused = stdout.lines().find_map(|l| l.strip_prefix("!\t")).and_then(|l| l.split('\t').nth(1));
    let stderr_text = text(stderr);
    if let Some(summary) = refused {
        if ["non-fast-forward", "fetch first", "stale info", "needs force"].iter().any(|word| summary.contains(word)) {
            return GitError::Behind;
        }
        // What the remote wrote says more than its short reason.
        let remote = stderr_text.lines().filter_map(|l| l.trim().strip_prefix("remote:")).map(str::trim).find_map(|l| l.strip_prefix("error:"));
        let reason = summary.split_once('(').map_or(summary, |(_, reason)| reason.trim_end().trim_end_matches(')'));
        let message = remote.map_or_else(|| reason.to_string(), |remote| format!("{} ({reason})", remote.trim()));
        return GitError::Refused { message: clean(&message, secrets) };
    }
    // Git ends a push that its hook stopped with this line alone and no `fatal:`.
    if stderr_text.contains("failed to push some refs") && !stderr_text.lines().any(|l| l.starts_with("fatal:")) {
        let mut said = stderr_text.lines().chain(stdout.lines()).map(str::trim).filter(|l| !l.is_empty() && !l.contains("failed to push some refs"));
        return GitError::HookStopped { message: clean(said.next_back().unwrap_or(""), secrets) };
    }
    error(stderr, secrets)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draft_log_bounds_each_subject_and_only_lends_the_messages() {
        let data = b"One\0One\n\nPrivate details\n\0Two\0Two\n\0";
        let mut seen = 0;
        let log = draft_log(data, 1, |msg| {
            assert!(msg.contains("Private details"));
            seen += 1;
        }).unwrap();
        assert_eq!(seen, 1);
        assert_eq!(log.subjects, ["One"]);
        assert!(log.truncated);
        assert!(!draft_log(data, 2, |_| {}).unwrap().truncated);
        assert!(draft_log(b"", 1, |_| panic!()).unwrap().subjects.is_empty());
        for incomplete in [b"One\0".as_slice(), b"One\0One"] {
            assert_eq!(draft_log(incomplete, 1, |_| panic!()), Err(GitError::Unreadable));
        }
        let long = format!("{}\0text\0", "x".repeat(TEXT_MAX + 1));
        assert_eq!(draft_log(long.as_bytes(), 1, |_| {}).unwrap().subjects[0].len(), TEXT_MAX);
    }

    const A: &str = "3d621fe024b43b6eea1590248dd374be434b77d8";
    const B: &str = "066bb6e024b43b6eea1590248dd374be434b77d8";

    #[test]
    fn versions() {
        assert_eq!(version(b"git version 2.35.1.windows.2\n"), Ok(("2.35.1.windows.2".into(), 2, 35)));
        assert_eq!(version(b"git version 2.39.5 (Apple Git-154)\n"), Ok(("2.39.5".into(), 2, 39)));
        assert_eq!(version(b"git version 3.0"), Ok(("3.0".into(), 3, 0)));
        for bad in ["", "gh version 2.1.0", "git version", "git version x.y", "git version 2"] {
            assert_eq!(version(bad.as_bytes()), Err(GitError::Unreadable), "{bad}");
        }
    }

    #[test]
    fn worktree_lists() {
        let list = format!(
            "worktree C:/a b/\u{e9}\nHEAD {A}\nbranch refs/heads/main\n\nworktree C:/s/api\nHEAD {B}\ndetached\nlocked\n\nworktree C:/s/web\nHEAD {B}\nbranch refs/heads/feature/x\nlocked initializing\nprunable gitdir file points to non-existent location\n\nworktree C:/bare\nbare\n\n"
        );
        let all = worktrees(list.as_bytes());
        assert_eq!(all.len(), 4);
        assert_eq!(all[0], Worktree { path: "C:/a b/\u{e9}".into(), commit: Some(A.into()), branch: Some("main".into()), locked: false, prunable: false });
        assert_eq!((all[1].branch.clone(), all[1].locked, all[1].prunable), (None, true, false));
        assert_eq!((all[2].branch.as_deref(), all[2].locked, all[2].prunable), (Some("feature/x"), true, true));
        assert_eq!((all[3].commit.clone(), all[3].branch.clone()), (None, None));
        assert!(worktrees(b"").is_empty());
    }

    #[test]
    fn statuses() {
        let z = |text: &str| text.replace('|', "\0").into_bytes();
        let clean = status(&z(&format!("# branch.oid {A}|# branch.head main|# branch.upstream origin/main|# branch.ab +1 -2|"))).unwrap();
        assert_eq!((clean.commit.as_deref(), clean.branch.as_deref(), clean.is_clean()), (Some(A), Some("main"), true));
        let empty = status(&z("# branch.oid (initial)|# branch.head main|")).unwrap();
        assert_eq!((empty.commit, empty.branch.as_deref()), (None, Some("main")));
        let dirty = status(&z(&format!(
            "# branch.oid {A}|# branch.head (detached)|1 .M N... 100644 100644 100644 {A} {A} src/a b.rs|2 R. N... 100644 100644 100644 {A} {A} R100 new \u{e9}.txt|old.txt|u UU N... 100644 100644 100644 100644 {A} {A} {A} both.txt|? notes|! target/|"
        )))
        .unwrap();
        assert_eq!(dirty.branch, None);
        assert_eq!(dirty.changed, ["src/a b.rs", "new \u{e9}.txt", "both.txt"]);
        assert_eq!((dirty.untracked, dirty.ignored), (vec!["notes".to_string()], vec!["target/".to_string()]));
        // Ignored files alone do not make a folder dirty.
        assert!(status(&z(&format!("# branch.oid {A}|! .env|"))).unwrap().is_clean());
        for bad in ["", "1 .M|", "x y|", "1 .M N...|# branch.oid x|"] {
            assert_eq!(status(&z(bad)), Err(GitError::Unreadable), "{bad}");
        }
    }

    #[test]
    fn logs() {
        let out = format!("{A}\0Ana\0\x31700000000\0Fix \x1b[31mred https://a:b@c/d\0{B}\0B\u{e9}\x001\0\0");
        let all = log(out.as_bytes()).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!((all[0].author.as_str(), all[0].time, all[0].subject.as_str()), ("Ana", 1_700_000_000, "Fix  [31mred https://***@c/d"));
        assert_eq!(all[1].subject, "");
        assert_eq!(log(b""), Ok(vec![]));
        assert!(log(b"abc\0").is_err() && log(b"x\0y\0z\0w\0").is_err());
        let long = format!("{A}\0a\x001\0{}\0", "x".repeat(5_000));
        assert_eq!(log(long.as_bytes()).unwrap()[0].subject.len(), TEXT_MAX);
    }

    #[test]
    fn numstats() {
        let files = numstat("3\t1\tsrc/a b.rs\x00-\t-\tlogo.png\x000\t0\t\0old.txt\0new \u{e9}.txt\0".as_bytes()).unwrap();
        assert_eq!(
            files,
            [
                FileChange { path: "src/a b.rs".into(), old_path: None, added: Some(3), removed: Some(1) },
                FileChange { path: "logo.png".into(), old_path: None, added: None, removed: None },
                FileChange { path: "new \u{e9}.txt".into(), old_path: Some("old.txt".into()), added: Some(0), removed: Some(0) },
            ]
        );
        assert_eq!(numstat(b""), Ok(vec![]));
        assert!(numstat(b"nope\0").is_err() && numstat(b"1\t2\t\0old\0").is_err() && numstat(b"x\t2\ta\0").is_err());
    }

    #[test]
    fn what_git_says_becomes_an_error_for_people() {
        for (said, expected) in [
            ("fatal: detected dubious ownership in repository at 'D:/x'", GitError::NotTrusted),
            ("fatal: not a git repository (or any of the parent directories): .git", GitError::NotARepository),
            ("fatal: 'origin' does not appear to be a git repository\nfatal: Could not read from remote repository.", GitError::NoRemote),
            ("fatal: 'C:/gone.git' does not appear to be a git repository\nfatal: Could not read from remote repository.", GitError::Unreachable),
            ("fatal: couldn't find remote ref refs/heads/x", GitError::NoSuchBranch),
            ("Preparing worktree (new branch 'ticket-1-x')\nfatal: a branch named 'ticket-1-x' already exists", GitError::BranchExists),
            ("fatal: 'C:/s/api' already exists", GitError::FolderExists),
            ("fatal: cannot create directory at 'a/b': Filename too long", GitError::PathTooLong),
            ("error: unable to create file a: File name too long", GitError::PathTooLong),
            ("fatal: 'x' contains modified or untracked files, use --force to delete it", GitError::NotClean),
            ("fatal: could not read Username for 'https://github.com': terminal prompts disabled", GitError::NoAccess),
            ("fatal: unable to access 'https://github.com/a/b/': The requested URL returned error: 403", GitError::NoAccess),
            ("remote: Repository not found.\nfatal: repository 'https://github.com/a/b/' not found", GitError::NoAccess),
            ("git@github.com: Permission denied (publickey).\nfatal: Could not read from remote repository.", GitError::NoAccess),
            ("fatal: unable to access 'https://github.com/a/b/': Could not resolve host: github.com", GitError::Unreachable),
            ("fatal: bad thing\nhint: do something", GitError::Refused { message: "bad thing".into() }),
            ("", GitError::Refused { message: String::new() }),
        ] {
            assert_eq!(error(said.as_bytes(), &[]), expected, "{said}");
        }
        let GitError::Refused { message } = error(b"error: bad https://u:hunter2@h/x tok-1", &["tok-1"]) else { panic!() };
        assert!(!message.contains("hunter2") && !message.contains("tok-1"), "{message}");
    }

    #[test]
    fn what_a_failed_push_means() {
        let line = |summary: &str| format!("To https://github.com/a/b\n!\trefs/heads/ticket-1-x:refs/heads/ticket-1-x\t{summary}\nDone\n");
        let failed = "error: failed to push some refs to 'https://u:hunter2@github.com/a/b'\n";
        for summary in ["[rejected] (fetch first)", "[rejected] (non-fast-forward)"] {
            assert_eq!(push_error(line(summary).as_bytes(), failed.as_bytes(), &[]), GitError::Behind);
        }
        let remote = format!("remote: error: GH013: Repository rule violations found for refs/heads/ticket-1-x.\nremote: \n{failed}");
        assert_eq!(
            push_error(line("[remote rejected] (push declined due to repository rule violations)").as_bytes(), remote.as_bytes(), &[]),
            GitError::Refused { message: "GH013: Repository rule violations found for refs/heads/ticket-1-x. (push declined due to repository rule violations)".into() }
        );
        assert_eq!(
            push_error(line("[remote rejected] (refusing to allow an OAuth App to create or update workflow)").as_bytes(), failed.as_bytes(), &[]),
            GitError::Refused { message: "refusing to allow an OAuth App to create or update workflow".into() }
        );
        let hook = format!("running tests\n2 tests failed, see https://u:hunter2@ci/x\n{failed}");
        assert_eq!(push_error(b"", hook.as_bytes(), &[]), GitError::HookStopped { message: "2 tests failed, see https://***@ci/x".into() });
        assert_eq!(push_error(b"", failed.as_bytes(), &[]), GitError::HookStopped { message: String::new() });
        assert_eq!(push_error(b"", b"fatal: unable to access 'https://x/': Could not resolve host: x", &[]), GitError::Unreachable);
    }
}
