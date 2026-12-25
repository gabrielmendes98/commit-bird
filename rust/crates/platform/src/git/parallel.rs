//! Local, ticket-free worktrees. Only a reviewed, clean fast-forward may update
//! the parent checkout. On older Git versions a detached worktree provides a
//! real three-way merge test without writing conflict markers to either side.
use super::{Branch, Cancel, Command, Commit, Folder, Git, Status, validate::ProjectBranch};
use std::path::{Path, PathBuf};

fn issue(e: impl ToString) -> String {
    e.to_string()
}

#[derive(Clone, Debug)]
pub struct ParallelTree {
    repo: PathBuf,
    path: PathBuf,
    branch: ProjectBranch,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParallelReview {
    pub parent_tip: String,
    pub tip: String,
    pub base: String,
    pub commits: u64,
    pub conflicts: Vec<String>,
    pub blocked: Option<String>,
}

fn same(a: &Path, b: &Path) -> bool {
    a.canonicalize().ok().zip(b.canonicalize().ok()).is_some_and(|(a, b)| a == b)
}

fn idle(path: &Path) -> Result<(), String> {
    let git = path.join(".git");
    let dir = if git.is_dir() {
        git
    } else {
        let line = std::fs::read_to_string(git).map_err(issue)?;
        path.join(line.trim().strip_prefix("gitdir: ").ok_or("The worktree registration changed.")?)
    };
    if !dir.is_dir()
        || [
            "MERGE_HEAD",
            "CHERRY_PICK_HEAD",
            "REVERT_HEAD",
            "rebase-merge",
            "rebase-apply",
            "sequencer",
            "index.lock",
        ]
        .iter()
        .any(|p| dir.join(p).try_exists().unwrap_or(true))
    {
        return Err("Finish the Git operation in this checkout first.".into());
    }
    Ok(())
}

impl ParallelTree {
    pub fn new(repository: &Path, root: &Path, id: &str) -> Result<Self, String> {
        let branch = ProjectBranch::new(id).map_err(issue)?;
        let path = root.join(id);
        Folder::new(&path).map_err(issue)?;
        Folder::new(repository).map_err(issue)?;
        Ok(Self {
            repo: repository.into(),
            path,
            branch,
        })
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn branch(&self) -> &str {
        self.branch.as_str()
    }

    /// A workspace is always based on the project's original checkout, even if
    /// New session was clicked inside an isolated session.
    pub fn parent(git: &Git, repo: &Path, c: &Cancel) -> Result<(String, String), String> {
        if !repo.join(".git").exists() {
            return Err("Isolation needs a Git checkout. Choose Shared to work in this folder.".into());
        }
        let s = git.status(repo, false, c).map_err(issue)?;
        let name = s
            .branch
            .ok_or("Check out a branch before creating an isolated session, or choose Shared.")?;
        Branch::new(&name).map_err(issue)?;
        let commit = s
            .commit
            .ok_or("Make the first commit before creating an isolated session, or choose Shared.")?;
        idle(repo)?;
        Ok((name, commit))
    }

    pub fn create(&self, git: &Git, parent: &str, base: &str, c: &Cancel) -> Result<(), String> {
        if Self::parent(git, &self.repo, c)? != (parent.into(), base.into()) {
            return Err("The parent changed. Open New session to review the branch again.".into());
        }
        if self.path.try_exists().map_err(issue)? || git.local_branch(&self.repo, self.branch(), c).map_err(issue)?.is_some() {
            return Err("This session folder or branch already exists. Try again.".into());
        }
        let root = self.path.parent().ok_or("Missing worktree directory.")?;
        std::fs::create_dir_all(root).map_err(issue)?;
        if root
            .canonicalize()
            .map_err(issue)?
            .starts_with(self.repo.canonicalize().map_err(issue)?)
        {
            return Err("The app data folder is inside the project. Use Shared for this checkout.".into());
        }
        let add = Command::ProjectAdd {
            branch: self.branch.clone(),
            path: Folder::new(&self.path).map_err(issue)?,
            base: Commit::new(base).map_err(issue)?,
        };
        git.call(&add, &self.repo, None, c).map_err(issue)?;
        Ok(())
    }

    fn verify(&self, git: &Git, c: &Cancel, ignored: bool) -> Result<Status, String> {
        if !self.path.join(".git").is_file() || self.path.is_symlink() || same(&self.path, &self.repo) {
            return Err("The isolated worktree is missing or was moved. Check its location before continuing.".into());
        }
        let s = git.status(&self.path, ignored, c).map_err(issue)?;
        let registered = git.worktrees(&self.repo, c).map_err(issue)?.into_iter().any(|w| {
            !w.locked && !w.prunable && w.branch.as_deref() == Some(self.branch()) && w.commit == s.commit && same(&w.path, &self.path)
        });
        if !registered || s.branch.as_deref() != Some(self.branch()) {
            return Err(format!(
                "Check out {} in the original unlocked session worktree first.",
                self.branch()
            ));
        }
        idle(&self.path)?;
        Ok(s)
    }

    /// A restored path alone cannot establish the identity of a linked checkout.
    pub fn verify_launch(&self, git: &Git, c: &Cancel) -> Result<(), String> {
        self.verify(git, c, false).map(|_| ())
    }

    pub fn review(&self, git: &Git, parent: &str, c: &Cancel) -> Result<ParallelReview, String> {
        let local = self.verify(git, c, false)?;
        let tip = local.commit.ok_or("The session branch has no commits.")?;
        let original = git.status(&self.repo, false, c).map_err(issue)?;
        let parent_tip = git
            .local_branch(&self.repo, parent, c)
            .map_err(issue)?
            .ok_or("The original parent branch is missing.")?;
        let base = git
            .merge_base(&self.repo, &parent_tip, &tip, c)
            .map_err(issue)?
            .ok_or("The branches no longer share a history.")?;
        let commits = git.count(&self.repo, &parent_tip, &tip, c).map_err(issue)?;
        let mut conflicts = Vec::new();
        let blocked = if !local.changed.is_empty() || !local.untracked.is_empty() {
            Some("Commit or move your session changes before merging.".to_string())
        } else if original.branch.as_deref() != Some(parent) || original.commit.as_ref() != Some(&parent_tip) {
            Some(format!("Switch the original checkout back to {parent} first."))
        } else if !original.is_clean() {
            Some(format!("Commit or move the changes in {parent} before merging."))
        } else if let Err(e) = idle(&self.repo) {
            Some(e)
        } else if commits == 0 {
            Some(format!("No new commits to merge into {parent}."))
        } else if base != parent_tip {
            match self.combine(git, &parent_tip, &tip, true, c)? {
                Probe::Conflicts(files) => {
                    conflicts = files;
                    Some(format!(
                        "Merge {parent} into the session, resolve the conflicts and commit before retrying."
                    ))
                }
                _ => None,
            }
        } else {
            None
        };
        Ok(ParallelReview {
            parent_tip,
            tip,
            base,
            commits,
            conflicts,
            blocked,
        })
    }

    fn combine(&self, git: &Git, head: &str, tip: &str, preview: bool, c: &Cancel) -> Result<Probe, String> {
        let temp = self.path.with_file_name(format!("check-{}", commit_bird_core::workbench::new_id()));
        let folder = Folder::new(&temp).map_err(issue)?;
        let add = Command::ProbeAdd {
            path: folder.clone(),
            base: Commit::new(head).map_err(issue)?,
        };
        let merge = Command::ProbeMerge {
            tip: Commit::new(tip).map_err(issue)?,
            preview,
            branch: self.branch.clone(),
        };
        // Do not interrupt registration halfway when the review dialog closes.
        // Once created, the temporary checkout always reaches the removal below.
        let clean = Cancel::new();
        if c.is_cancelled() { return Err("Review cancelled.".into()) }
        git.call(&add, &self.repo, None, &clean).map_err(issue)?;
        let result = git.call(&merge, &temp, None, c);
        let outcome = match &result {
            Ok(_) if preview => Ok(Probe::Clear),
            Ok(_) => git
                .head(&temp, c)
                .map_err(issue)
                .and_then(|sha| sha.map(Probe::Commit).ok_or("Missing merge result.".into())),
            Err(e) => {
                let conflicts = git
                    .call(&Command::Conflicts, &temp, None, &clean)
                    .ok()
                    .map(|o| {
                        o.stdout
                            .split(|b| *b == 0)
                            .filter(|p| !p.is_empty())
                            .map(|p| String::from_utf8_lossy(p).into_owned())
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                if !conflicts.is_empty() {
                    Ok(Probe::Conflicts(conflicts))
                } else {
                    Err(e.to_string())
                }
            }
        };
        if preview || result.is_err() {
            let _ = git.call(&Command::ProbeAbort, &temp, None, &clean);
        }
        git.remove_worktree(&self.repo, &temp, &clean)
            .map_err(|e| format!("Could not remove temporary merge check {}. {e}", temp.display()))?;
        outcome
    }

    /// Never merge different commits from the ones shown to the user.
    pub fn merge(&self, git: &Git, parent: &str, seen: &ParallelReview, c: &Cancel) -> Result<(), String> {
        if let Some(reason) = &seen.blocked {
            return Err(reason.clone());
        }
        let ensure = || -> Result<(), String> {
            let local = self.verify(git, c, false)?;
            let original = git.status(&self.repo, false, c).map_err(issue)?;
            idle(&self.repo)?;
            if local.commit.as_ref() != Some(&seen.tip)
                || original.commit.as_ref() != Some(&seen.parent_tip)
                || original.branch.as_deref() != Some(parent)
                || !local.is_clean()
                || !original.is_clean()
            {
                return Err("A branch or checkout changed. Review the changes again.".into());
            }
            Ok(())
        };
        ensure()?;
        if seen.commits == 0 || git.merge_base(&self.repo, &seen.parent_tip, &seen.tip, c).map_err(issue)?.as_ref() != Some(&seen.base) {
            return Err("Review the current session commits first.".into());
        }
        let next = if seen.base == seen.parent_tip {
            seen.tip.clone()
        } else {
            let Probe::Commit(result) = self.combine(git, &seen.parent_tip, &seen.tip, false, c)? else {
                return Err("The branches conflict. Review and resolve changes in the session.".into());
            };
            ensure()?;
            result
        };
        let ff = Command::FastForward {
            tip: Commit::new(&next).map_err(issue)?,
        };
        git.call(&ff, &self.repo, None, c).map_err(issue)?;
        if git.local_branch(&self.repo, parent, c).map_err(issue)?.as_ref() != Some(&next) {
            return Err("Check the parent branch. Its tip changed during the merge.".into());
        }
        Ok(())
    }

    /// The worktree may be cleaned up only after all its commits have reached
    /// the parent and there is no local work. Never force removal, even on retry.
    pub fn removable(&self, git: &Git, parent: &str, c: &Cancel) -> Result<String, String> {
        let s = self.verify(git, c, true)?;
        if !s.is_clean() {
            return Err("Session kept. Commit or move the changed and untracked files first.".into());
        }
        if !s.ignored.is_empty() {
            return Err(format!(
                "Session kept to protect ignored files such as {}. Move them out before closing.",
                s.ignored[0]
            ));
        }
        let tip = s.commit.ok_or("No session tip.")?;
        let target = git
            .local_branch(&self.repo, parent, c)
            .map_err(issue)?
            .ok_or("Parent branch missing.")?;
        if git.merge_base(&self.repo, &target, &tip, c).map_err(issue)?.as_ref() != Some(&tip) {
            return Err(format!("Session kept. Merge its commits into {parent} before closing."));
        }
        Ok(tip)
    }
    pub fn cleanup(&self, git: &Git, parent: &str, c: &Cancel) -> Result<Option<String>, String> {
        let tip = self.removable(git, parent, c)?;
        git.remove_worktree(&self.repo, &self.path, c).map_err(issue)?;
        let retire = Command::Retire {
            branch: self.branch.clone(),
            merged: Commit::new(&tip).map_err(issue)?,
        };
        let result = git.call(&retire, &self.repo, None, c);
        Ok(result
            .err()
            .map(|e| format!("Worktree removed. The branch {} was kept. {e}", self.branch())))
    }
}

#[cfg(test)]
#[path = "parallel_tests.rs"]
mod tests;

enum Probe {
    Clear,
    Conflicts(Vec<String>),
    Commit(String),
}
