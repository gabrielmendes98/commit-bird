//! An isolated folder for one read-only CLI run. Keep its lock outside the
//! reviewer's working directory so it sees just REVIEW.md and the patches.
use super::{Lease, claim_lease, create_directory, create_file, real_directory, remove_private_file};
use crate::paths::create_private_dir;
use crate::workbench::{is_id, new_id};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub const REVIEW_RUNS_DIR: &str = "review-runs";
const EXTENSION: &str = "review-v1";

pub struct ReviewFiles {
    folder: PathBuf,
    lease: Option<Lease>,
}

fn patch_name(name: &str) -> bool {
    name.strip_suffix(".patch").is_some_and(|stem| {
        !stem.is_empty()
            && !stem.starts_with('.')
            && stem.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    })
}

impl ReviewFiles {
    pub fn new(data: &Path, files: &[(String, String)]) -> io::Result<Self> {
        Self::cleanup_interrupted(data);
        let root = data.join(REVIEW_RUNS_DIR);
        let id = new_id();
        let folder = root.join(&id);
        // Reserve the folder before creating the marker. A concurrent cleanup
        // might remove an empty root but cannot take an unmarked run.
        for attempt in 0..2 {
            create_private_dir(&root)?;
            if !real_directory(&root)? {
                continue;
            }
            match create_directory(&folder) {
                Err(e) if attempt == 0 && e.kind() == io::ErrorKind::NotFound => continue,
                result => result?,
            }
            let mut run = Self { folder, lease: None };
            let marker = create_file(&run.folder.with_extension(EXTENSION))?;
            let lease = run.lease.insert(Lease::acquire(marker)?);
            write!(lease.0, "{id}/review")?;
            create_directory(&run.folder.join("diffs"))?;
            for (name, text) in files {
                if name != "REVIEW.md" && !name.strip_prefix("diffs/").is_some_and(patch_name) {
                    return Err(io::ErrorKind::InvalidInput.into());
                }
                create_file(&run.folder.join(name))?.write_all(text.as_bytes())?;
            }
            return Ok(run);
        }
        Err(io::ErrorKind::NotFound.into())
    }

    pub fn path(&self) -> &Path {
        &self.folder
    }

    /// Run off the UI thread when opening this profile. A stopped process
    /// releases its lock even when its destructors never ran.
    pub fn cleanup_interrupted(data: &Path) {
        let root = data.join(REVIEW_RUNS_DIR);
        if !matches!(real_directory(&root), Ok(true)) {
            return;
        }
        let Ok(entries) = fs::read_dir(&root) else { return };
        let markers: Vec<_> = entries.flatten().map(|entry| entry.path())
            .filter(|p| p.extension().and_then(|s| s.to_str()) == Some(EXTENSION)).collect();
        for marker in markers {
            if !matches!(real_directory(&root), Ok(true)) { return; }
            let Some(id) = marker.file_stem().and_then(|s| s.to_str()).filter(|id| is_id(id)) else {
                continue;
            };
            let Some((lease, tag)) = claim_lease(&marker) else {
                continue;
            };
            if tag != format!("{id}/review") {
                continue;
            }
            let folder = root.join(id);
            if clean_inputs(&folder).is_ok() {
                drop(lease);
                let _ = remove_private_file(&marker);
            }
        }
        let _ = fs::remove_dir(root);
    }
}

// A recovered folder may now contain other work. Only remove recognized
// regular input files. A locked file keeps the marker for a later retry.
fn clean_inputs(folder: &Path) -> io::Result<()> {
    if !real_directory(folder)? {
        return Ok(());
    }
    let mut result = remove_private_file(&folder.join("REVIEW.md"));
    let diffs = folder.join("diffs");
    if real_directory(&diffs)? {
        let mut patches = Vec::new();
        for entry in fs::read_dir(&diffs)? {
            let entry = entry?;
            if entry.file_name().to_str().is_some_and(patch_name) { patches.push(entry.path()); }
        }
        for path in patches { result = result.and(remove_private_file(&path)); }
        let _ = fs::remove_dir(diffs);
    }
    let _ = fs::remove_dir(folder);
    result
}

impl Drop for ReviewFiles {
    fn drop(&mut self) {
        let Some(root) = self.folder.parent() else { return };
        if !matches!(real_directory(root), Ok(true)) {
            return;
        }
        if self.lease.is_none() {
            let _ = fs::remove_dir(&self.folder);
            return;
        }
        // The child has exited. This run owns its entire disposable working
        // directory including any files the CLI added. Windows can briefly
        // keep a handle open. Leave the locked run for recovery on failure.
        for attempt in 0..40 {
            match real_directory(&self.folder) {
                Ok(true) if fs::remove_dir_all(&self.folder).is_err() => {
                    if attempt == 39 {
                        return;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                Err(_) => return,
                _ => break,
            }
        }
        drop(self.lease.take());
        let _ = remove_private_file(&self.folder.with_extension(EXTENSION));
        let _ = fs::remove_dir(root);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start(profile: &Path) -> ReviewFiles {
        ReviewFiles::new(
            profile,
            &[
                ("REVIEW.md".into(), "private ticket".into()),
                ("diffs/app.api.patch".into(), "synthetic source".into()),
                ("diffs/app-2.patch".into(), "another change".into()),
            ],
        )
        .unwrap()
    }

    #[test]
    fn restart_reclaims_only_the_interrupted_reviews_in_this_profile() {
        const CHILD: &str = "COMMIT_BIRD_TEST_INTERRUPTED_REVIEW";
        if let Some(profile) = std::env::var_os(CHILD) {
            let _run = start(Path::new(&profile));
            std::process::exit(0);
        }
        let profile = tempfile::tempdir().unwrap();
        let data = profile.path();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            child.creation_flags(0x08000000);
        }
        let live = start(data);
        let status = child
            .args([
                "--exact",
                "capture_temp::review::tests::restart_reclaims_only_the_interrupted_reviews_in_this_profile",
                "--test-threads=1",
            ])
            .env(CHILD, data)
            .output()
            .unwrap();
        assert!(status.status.success());
        let root = data.join(REVIEW_RUNS_DIR);
        let orphan = fs::read_dir(&root)
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p.is_dir() && p != live.path())
            .unwrap();
        let other = tempfile::tempdir().unwrap();
        ReviewFiles::cleanup_interrupted(other.path());
        assert_eq!(fs::read(orphan.join("REVIEW.md")).unwrap(), b"private ticket");
        assert_eq!(
            fs::read(orphan.join("diffs/app.api.patch")).unwrap(),
            b"synthetic source"
        );
        fs::write(orphan.join("diffs/saved.diff"), b"saved").unwrap();
        fs::write(orphan.join("notes.txt"), b"keep").unwrap();
        let unmarked = root.join(new_id());
        fs::create_dir(&unmarked).unwrap();
        fs::write(unmarked.join("REVIEW.md"), b"old").unwrap();
        ReviewFiles::cleanup_interrupted(data);
        ReviewFiles::cleanup_interrupted(data);
        assert!(!orphan.join("REVIEW.md").exists());
        assert!(!orphan.join("diffs/app.api.patch").exists());
        assert!(!orphan.join("diffs/app-2.patch").exists());
        assert!(!orphan.with_extension(EXTENSION).exists());
        assert_eq!(fs::read(orphan.join("notes.txt")).unwrap(), b"keep");
        assert_eq!(fs::read(orphan.join("diffs/saved.diff")).unwrap(), b"saved");
        assert_eq!(fs::read(unmarked.join("REVIEW.md")).unwrap(), b"old");
        assert_eq!(fs::read(live.path().join("REVIEW.md")).unwrap(), b"private ticket");
        assert_eq!(
            fs::read(live.path().join("diffs/app.api.patch")).unwrap(),
            b"synthetic source"
        );
    }

    #[test]
    fn known_files_require_a_matching_lock_and_failed_cleanup_is_retried() {
        let profile = tempfile::tempdir().unwrap();
        let data = profile.path();
        let mut run = start(data);
        let folder = run.path().to_owned();
        let marker = folder.with_extension(EXTENSION);
        drop(run.lease.take());
        drop(run);
        let tag = fs::read(&marker).unwrap();
        fs::write(&marker, format!("{}/review", new_id())).unwrap();
        ReviewFiles::cleanup_interrupted(data);
        assert_eq!(fs::read(folder.join("REVIEW.md")).unwrap(), b"private ticket");
        fs::write(&marker, tag).unwrap();
        let blocked = folder.join("diffs/app-2.patch");
        fs::remove_file(&blocked).unwrap();
        fs::create_dir(&blocked).unwrap();
        ReviewFiles::cleanup_interrupted(data);
        assert!(marker.exists() && blocked.is_dir());
        assert!(!folder.join("REVIEW.md").exists());
        fs::remove_dir(&blocked).unwrap();
        fs::write(&blocked, b"retry").unwrap();
        ReviewFiles::cleanup_interrupted(data);
        assert!(!data.join(REVIEW_RUNS_DIR).exists());
    }

    #[test]
    fn staging_refuses_unexpected_paths_and_cleans_partial_writes() {
        let profile = tempfile::tempdir().unwrap();
        for name in [
            "../escape.patch",
            "diffs/../../escape.patch",
            "diffs/a/b.patch",
            "diffs/evil\\escape.patch",
            "diffs/.patch",
            "diffs/file:secret.patch",
            "REVIEW.md",
        ] {
            assert!(
                ReviewFiles::new(
                    profile.path(),
                    &[("REVIEW.md".into(), "ticket".into()), (name.into(), "unsafe".into()),]
                )
                .is_err()
            );
            assert_eq!(fs::read_dir(profile.path()).unwrap().count(), 0);
        }
        let run = start(profile.path());
        assert_eq!(fs::read_dir(run.path()).unwrap().count(), 2);
        fs::write(run.path().join("cli-temporary"), b"private").unwrap();
        drop(run);
        assert_eq!(fs::read_dir(profile.path()).unwrap().count(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn private_permissions_and_links_cannot_redirect_review_cleanup() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("app.api.patch"), b"saved").unwrap();
        let profile = tempfile::tempdir().unwrap();
        let data = profile.path();
        let root = data.join(REVIEW_RUNS_DIR);
        symlink(outside.path(), &root).unwrap();
        assert!(ReviewFiles::new(data, &[]).is_err());
        fs::remove_file(&root).unwrap();
        let mut run = start(data);
        let folder = run.path().to_owned();
        for name in ["", "REVIEW.md", "diffs", "diffs/app.api.patch"] {
            assert_eq!(fs::metadata(folder.join(name)).unwrap().permissions().mode() & 0o077, 0);
        }
        fs::remove_dir_all(folder.join("diffs")).unwrap();
        symlink(outside.path(), folder.join("diffs")).unwrap();
        drop(run.lease.take());
        drop(run);
        ReviewFiles::cleanup_interrupted(data);
        assert!(folder.with_extension(EXTENSION).exists());
        assert_eq!(fs::read(outside.path().join("app.api.patch")).unwrap(), b"saved");
    }
}
