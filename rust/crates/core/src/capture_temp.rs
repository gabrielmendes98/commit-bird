//! Speech, screen capture and assistant helpers need files. Give each operation
//! a private directory and a lock released by the OS even after a hard exit.
//! Only an unlocked marker matching the directory ID and file type permits cleanup.
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use uuid::Uuid;

mod review;
pub use review::{REVIEW_RUNS_DIR, ReviewFiles};

const PREFIX: &str = "commit-bird-capture-";
const MEETING: &str = "commit-bird-meeting-";
const ANSWER: &str = "answer.txt";
const LEASE: &str = ".commit-bird-capture-v1";
const CLIP: &str = "chunk.wav";
const IMAGE: &str = "capture.png";
const CURSOR: &str = "cursor";
// The bridge checks this layout against the SDK before passing it a request.
const CURSOR_FILES: [&str; 4] = ["agents.ndjson", "checkpoints.ndjson", "run_events.ndjson", "runs.ndjson"];

/// Release the lock explicitly on a normal handoff. On Unix a duplicated
/// descriptor can otherwise keep the same open file description locked after
/// the original handle closes. A hard exit still relies on OS cleanup.
struct Lease(File);

impl Lease {
    fn acquire(file: File) -> io::Result<Self> {
        file.try_lock().map_err(io::Error::other)?;
        Ok(Self(file))
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

pub struct TemporaryCapture {
    path: PathBuf,
    lease: Option<Lease>,
    // Only a meeting run has an answer, a working directory and numbered images.
    images: Option<usize>,
}

/// Files shared with one Codex subprocess. It gets no access to the lease handle.
pub struct MeetingFiles {
    answer: TemporaryCapture,
    pub images: Vec<PathBuf>,
    pub work: PathBuf,
}

impl MeetingFiles {
    pub fn new(images: &[Vec<u8>]) -> io::Result<Self> {
        Self::new_in(&std::env::temp_dir(), images)
    }

    fn new_in(parent: &Path, images: &[Vec<u8>]) -> io::Result<Self> {
        let answer = TemporaryCapture::create(parent, ANSWER, Some(images.len()))?;
        let folder = answer.path.parent().expect("reserved answer file");
        let work = folder.join("work");
        fs::create_dir(&work)?;
        let mut paths = Vec::with_capacity(images.len());
        for (index, bytes) in images.iter().enumerate() {
            let path = folder.join(format!("image-{}.png", index + 1));
            create_file(&path)?.write_all(bytes)?;
            paths.push(path);
        }
        Ok(Self { answer, images: paths, work })
    }

    pub fn answer(&self) -> &Path {
        self.answer.path()
    }
}

fn plain(info: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Junctions and other reparse points can also redirect access.
        if info.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    !info.is_symlink()
}

fn remove_private_file(path: &Path) -> io::Result<()> {
    match path.symlink_metadata() {
        Ok(info) if plain(&info) && info.is_file() => fs::remove_file(path),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        _ => Err(io::ErrorKind::PermissionDenied.into()),
    }
}

fn remove_meeting_files(folder: &Path, count: usize) -> io::Result<()> {
    // Enumerate actual files before deleting them. Directory iterators can
    // skip entries if the directory changes, and the count may be damaged.
    let mut owned = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(number) = name.to_str().and_then(|s| s.strip_prefix("image-")).and_then(|s| s.strip_suffix(".png"))
        else {
            continue;
        };
        if let Ok(n) = number.parse::<usize>()
            && (1..=count).contains(&n)
            && n.to_string() == number
        {
            owned.push(entry.path());
        }
    }
    let mut result = Ok(());
    for path in owned { result = result.and(remove_private_file(&path)); }
    let work = folder.join("work");
    if work.symlink_metadata().is_ok_and(|info| plain(&info) && info.is_dir()) {
        let _ = fs::remove_dir(work);
    }
    result
}

fn real_directory(path: &Path) -> io::Result<bool> {
    match path.symlink_metadata() {
        Ok(info) if plain(&info) && info.is_dir() => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        _ => Err(io::ErrorKind::PermissionDenied.into()),
    }
}

fn remove_cursor_files(folder: &Path) -> io::Result<()> {
    if !real_directory(folder)? {
        return Ok(());
    }
    let state = folder.join("state");
    if real_directory(&state)? {
        let mut result = Ok(());
        for name in CURSOR_FILES {
            result = result.and(remove_private_file(&state.join(name)));
        }
        result?;
        let _ = fs::remove_dir(state);
    }
    // Only an empty SDK working directory can be removed. Never follow links
    // or recurse into other files that the process might have created.
    let workspace = folder.join("workspace");
    if real_directory(&workspace)? {
        let _ = fs::remove_dir(workspace);
    }
    let _ = fs::remove_dir(folder);
    Ok(())
}

fn create_directory(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().mode(0o700).create(path)
    }
    #[cfg(not(unix))]
    fs::create_dir(path)
}

fn claim_lease(marker: &Path) -> Option<(Lease, String)> {
    let info = marker.symlink_metadata().ok()?;
    if !info.is_file() || !plain(&info) || !(37..=80).contains(&info.len()) {
        return None;
    }
    let file = OpenOptions::new().read(true).write(true).open(marker).ok()?;
    let mut lease = Lease::acquire(file).ok()?;
    let mut tag = String::new();
    (&mut lease.0).take(81).read_to_string(&mut tag).ok()?;
    Some((lease, tag))
}

fn create_file(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

impl TemporaryCapture {
    /// Reserve a private path. Interactive cancellation may produce no file.
    pub fn screenshot() -> io::Result<Self> {
        Self::reserve(&std::env::temp_dir(), IMAGE)
    }

    /// Only Codex writes a last-message file for a read-only code review.
    pub fn review_answer() -> io::Result<Self> {
        Self::reserve(&std::env::temp_dir(), ANSWER)
    }

    /// An empty SDK workspace inside a private, independently locked parent.
    pub fn cursor() -> io::Result<Self> {
        Self::cursor_in(&std::env::temp_dir())
    }

    fn cursor_in(parent: &Path) -> io::Result<Self> {
        let pending = Self::reserve(parent, CURSOR)?;
        fs::create_dir(pending.path())?;
        Ok(pending)
    }

    pub fn audio(wav: &[u8]) -> io::Result<Self> {
        Self::write_in(&std::env::temp_dir(), wav)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn write_in(parent: &Path, wav: &[u8]) -> io::Result<Self> {
        let pending = Self::reserve(parent, CLIP)?;
        create_file(&pending.path)?.write_all(wav)?;
        Ok(pending)
    }

    fn reserve(parent: &Path, name: &str) -> io::Result<Self> {
        Self::create(parent, name, None)
    }

    fn create(parent: &Path, name: &str, images: Option<usize>) -> io::Result<Self> {
        let prefix = if images.is_some() { MEETING } else { PREFIX };
        let id = Uuid::new_v4();
        let folder = parent.join(format!("{prefix}{id}"));
        create_directory(&folder)?;

        // A cleanup pass cannot claim the folder before the marker is complete.
        // No capture exists until this process holds the lock.
        let mut pending = Self { path: folder.join(name), lease: None, images };
        let lease = pending.lease.insert(Lease::acquire(create_file(&folder.join(LEASE))?)?);
        match images {
            Some(count) => write!(lease.0, "{id}/{name}/{count}")?,
            None => write!(lease.0, "{id}/{name}")?,
        }
        Ok(pending)
    }

    fn abandoned(folder: &Path, id: Uuid, meeting: bool) -> Option<Self> {
        let marker = folder.join(LEASE);
        let (lease, tag) = claim_lease(&marker)?;
        let (name, images) = if meeting {
            let number = tag.strip_prefix(&format!("{id}/{ANSWER}/"))?;
            let count = number.parse::<usize>().ok()?;
            if count.to_string() != number {
                return None;
            }
            (ANSWER, Some(count))
        } else {
            let name = [CLIP, IMAGE, CURSOR, ANSWER].into_iter().find(|name| tag == format!("{id}/{name}"))?;
            (name, None)
        };
        Some(Self { path: folder.join(name), lease: Some(lease), images })
    }
}

impl Drop for TemporaryCapture {
    fn drop(&mut self) {
        let Some(folder) = self.path.parent() else { return };
        if !folder.symlink_metadata().is_ok_and(|info| plain(&info) && info.is_dir()) {
            return;
        }
        if self.lease.is_none() {
            // An interrupted reservation or a previous owner cannot authorize
            // deleting any inputs or markers after handing the lock off.
            let _ = fs::remove_dir(folder);
            return;
        }
        let main =
            if self.path.ends_with(CURSOR) { remove_cursor_files(&self.path) } else { remove_private_file(&self.path) };
        let other = self.images.map(|count| remove_meeting_files(folder, count));
        if main.is_err() || other.is_some_and(|result| result.is_err()) {
            // Keep the ownership marker so the next launch can retry.
            return;
        }
        drop(self.lease.take());
        let _ = remove_private_file(&folder.join(LEASE));
        // Never recurse into other files, even inside a recognized directory.
        let _ = fs::remove_dir(folder);
    }
}

/// Run once off the UI thread on a normal desktop launch.
pub fn cleanup_interrupted() {
    cleanup(&std::env::temp_dir());
}

fn cleanup(parent: &Path) {
    let Ok(entries) = fs::read_dir(parent) else { return };
    let mut candidates = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let meeting = name.starts_with(MEETING);
        let Some(suffix) = name.strip_prefix(if meeting { MEETING } else { PREFIX }) else { continue };
        let Ok(id) = Uuid::parse_str(suffix) else { continue };
        if id.to_string() != suffix || !entry.metadata().is_ok_and(|info| plain(&info) && info.is_dir()) {
            continue;
        }
        candidates.push((entry.path(), id, meeting));
    }
    for (path, id, meeting) in candidates {
        if matches!(real_directory(&path), Ok(true)) {
            drop(TemporaryCapture::abandoned(&path, id, meeting));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    const SAMPLE: &[u8] = b"synthetic-speech-marker-never-recorded";

    #[test]
    fn active_clip_survives_cleanup_and_drop_removes_only_its_files() {
        let root = tempfile::tempdir().unwrap();
        let wav = TemporaryCapture::write_in(root.path(), SAMPLE).unwrap();
        let path = wav.path.clone();
        let folder = path.parent().unwrap();
        let saved = folder.join("deliberate-save.wav");
        fs::write(&saved, b"keep").unwrap();
        cleanup(root.path());
        assert_eq!(fs::read(&path).unwrap(), SAMPLE);
        assert!(folder.join(LEASE).exists());
        drop(wav);
        assert!(!path.exists());
        assert!(!folder.join(LEASE).exists());
        assert_eq!(fs::read(saved).unwrap(), b"keep");
    }

    fn seed_cursor(parent: &Path) -> TemporaryCapture {
        let scratch = TemporaryCapture::cursor_in(parent).unwrap();
        let state = scratch.path().join("state");
        fs::create_dir(&state).unwrap();
        fs::create_dir(scratch.path().join("workspace")).unwrap();
        for name in CURSOR_FILES {
            fs::write(state.join(name), b"synthetic-attachment").unwrap();
        }
        scratch
    }

    #[test]
    fn cursor_cleanup_preserves_active_state_and_unrelated_files() {
        let root = tempfile::tempdir().unwrap();
        let scratch = seed_cursor(root.path());
        let folder = scratch.path().to_owned();
        let saved = folder.join("workspace/saved.png");
        let other = folder.join("state/recovery.ndjson");
        fs::write(&saved, b"saved").unwrap();
        fs::write(&other, b"recovery").unwrap();
        cleanup(root.path());
        for name in CURSOR_FILES {
            assert_eq!(fs::read(folder.join("state").join(name)).unwrap(), b"synthetic-attachment");
        }
        drop(scratch);
        cleanup(root.path());
        for name in CURSOR_FILES {
            assert!(!folder.join("state").join(name).exists());
        }
        assert_eq!(fs::read(saved).unwrap(), b"saved");
        assert_eq!(fs::read(other).unwrap(), b"recovery");
    }

    #[test]
    fn cursor_cleanup_retries_inaccessible_records_on_the_next_pass() {
        let root = tempfile::tempdir().unwrap();
        let scratch = seed_cursor(root.path());
        let folder = scratch.path().to_owned();
        let blocked = folder.join("state/checkpoints.ndjson");
        fs::remove_file(&blocked).unwrap();
        fs::create_dir(&blocked).unwrap();
        drop(scratch);
        assert!(blocked.is_dir());
        assert!(folder.parent().unwrap().join(LEASE).exists());
        assert!(!folder.join("state/agents.ndjson").exists());
        fs::remove_dir(&blocked).unwrap();
        fs::write(&blocked, b"synthetic-checkpoints").unwrap();
        cleanup(root.path());
        assert!(!folder.parent().unwrap().exists());
    }

    #[cfg(unix)]
    #[test]
    fn cursor_cleanup_never_traverses_a_link_to_other_state() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let scratch = TemporaryCapture::cursor_in(root.path()).unwrap();
        let keep = outside.path().join(CURSOR_FILES[0]);
        fs::write(&keep, b"preserved").unwrap();
        std::os::unix::fs::symlink(outside.path(), scratch.path().join("state")).unwrap();
        drop(scratch);
        cleanup(root.path());
        assert_eq!(fs::read(keep).unwrap(), b"preserved");
    }

    #[test]
    fn restart_removes_orphans_but_keeps_the_current_recording() {
        const CHILD: &str = "COMMIT_BIRD_TEST_ABANDONED_CAPTURES";
        if let Some(folder) = std::env::var_os(CHILD) {
            // Skip destructors as with a hard stop. The OS releases the lease.
            let _clip = TemporaryCapture::write_in(Path::new(&folder), SAMPLE).unwrap();
            let screenshot = TemporaryCapture::reserve(Path::new(&folder), IMAGE).unwrap();
            fs::write(screenshot.path(), b"synthetic-screen-marker").unwrap();
            let meeting =
                MeetingFiles::new_in(Path::new(&folder), &[b"synthetic-image".to_vec(), b"second".to_vec()]).unwrap();
            fs::write(meeting.answer(), b"synthetic-answer").unwrap();
            let _cursor = seed_cursor(Path::new(&folder));
            let review = TemporaryCapture::reserve(Path::new(&folder), ANSWER).unwrap();
            fs::write(review.path(), b"synthetic-review-finding").unwrap();
            std::process::exit(0);
        }
        let root = tempfile::tempdir().unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            child.creation_flags(0x08000000);
        }
        let result = child
            .args([
                "--exact",
                "capture_temp::tests::restart_removes_orphans_but_keeps_the_current_recording",
                "--test-threads=1",
            ])
            .env(CHILD, root.path())
            .output()
            .unwrap();
        assert!(result.status.success());
        let orphans: Vec<_> = fs::read_dir(root.path()).unwrap().map(|e| e.unwrap().path()).collect();
        assert_eq!(orphans.len(), 5);
        assert!(orphans.iter().any(|p| fs::read(p.join(ANSWER)).is_ok_and(|bytes| bytes == b"synthetic-review-finding")));
        assert!(orphans.iter().any(|p| CURSOR_FILES.iter().all(|name| {
            fs::read(p.join(CURSOR).join("state").join(name)).is_ok_and(|bytes| bytes == b"synthetic-attachment")
        })));
        assert!(orphans.iter().any(|p| fs::read(p.join(ANSWER)).is_ok_and(|bytes| bytes == b"synthetic-answer")
            && fs::read(p.join("image-1.png")).is_ok_and(|bytes| bytes == b"synthetic-image")
            && fs::read(p.join("image-2.png")).is_ok_and(|bytes| bytes == b"second")));
        assert!(orphans.iter().any(|p| fs::read(p.join(CLIP)).is_ok_and(|bytes| bytes == SAMPLE)));
        assert!(orphans.iter().any(|p| fs::read(p.join(IMAGE)).is_ok_and(|bytes| bytes == b"synthetic-screen-marker")));
        let live = TemporaryCapture::write_in(root.path(), b"still recording").unwrap();
        let recovery = root.path().join("recovery.json");
        fs::write(&recovery, b"keep").unwrap();
        cleanup(root.path());
        cleanup(root.path());
        assert!(orphans.iter().all(|p| !p.exists()));
        assert_eq!(fs::read(recovery).unwrap(), b"keep");
        assert_eq!(fs::read(&live.path).unwrap(), b"still recording");
        drop(live);
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }

    #[test]
    fn meeting_cleanup_only_removes_owned_images_and_answer() {
        let root = tempfile::tempdir().unwrap();
        let mut run = MeetingFiles::new_in(root.path(), &[b"sample".to_vec()]).unwrap();
        fs::write(run.answer(), b"response").unwrap();
        let folder = run.answer().parent().unwrap().to_owned();
        let saves = ["image-2.png", "image-01.png", "image-0.png", "other.png", "work/notes.txt"];
        for name in saves {
            fs::write(folder.join(name), b"keep").unwrap();
        }
        cleanup(root.path());
        assert_eq!(fs::read(&run.images[0]).unwrap(), b"sample");
        assert_eq!(fs::read(run.answer()).unwrap(), b"response");
        drop(run.answer.lease.take());
        cleanup(root.path());
        assert!(!run.images[0].exists());
        assert!(!run.answer().exists());
        assert!(!folder.join(LEASE).exists());
        for name in saves {
            assert_eq!(fs::read(folder.join(name)).unwrap(), b"keep");
        }
    }

    #[test]
    fn handing_off_a_lease_never_gives_the_previous_owner_cleanup_rights() {
        let root = tempfile::tempdir().unwrap();
        let mut old = MeetingFiles::new_in(root.path(), &[SAMPLE.to_vec()]).unwrap();
        let folder = old.work.parent().unwrap().to_owned();
        let image = old.images[0].clone();
        let id = Uuid::parse_str(folder.file_name().unwrap().to_str().unwrap().strip_prefix(MEETING).unwrap()).unwrap();
        // Model a descriptor that is still open when a process is starting.
        #[cfg(unix)]
        let _duplicate = old.answer.lease.as_ref().unwrap().0.try_clone().unwrap();
        assert!(TemporaryCapture::abandoned(&folder, id, true).is_none());
        drop(old.answer.lease.take());
        let new = TemporaryCapture::abandoned(&folder, id, true).expect("the lock was released");
        drop(old);
        cleanup(root.path());
        assert_eq!(fs::read(&image).unwrap(), SAMPLE);
        assert!(folder.join(LEASE).exists());
        drop(new);
        assert!(!folder.exists());
    }

    #[test]
    fn one_cleanup_pass_reclaims_multiple_folders_and_numbered_images() {
        let root = tempfile::tempdir().unwrap();
        let images = vec![SAMPLE.to_vec(); 24];
        let mut runs = (0..5).map(|_| MeetingFiles::new_in(root.path(), &images).unwrap()).collect::<Vec<_>>();
        let live = runs.pop().unwrap();
        for run in &mut runs { drop(run.answer.lease.take()); }
        cleanup(root.path());
        for run in &runs {
            assert!(run.images.iter().all(|p| !p.exists()));
            assert!(!run.work.parent().unwrap().exists());
        }
        assert!(live.images.iter().all(|p| fs::read(p).unwrap() == SAMPLE));
        drop(live);
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
    }

    #[test]
    fn malformed_meeting_marker_never_authorizes_removal() {
        let root = tempfile::tempdir().unwrap();
        let id = Uuid::new_v4();
        let folder = root.path().join(format!("{MEETING}{id}"));
        fs::create_dir(&folder).unwrap();
        let image = folder.join("image-1.png");
        fs::write(&image, SAMPLE).unwrap();
        for marker in [
            format!("{id}/{CLIP}"),
            format!("{id}/{ANSWER}/01"),
            format!("{id}/{ANSWER}/-1"),
            format!("{id}/{ANSWER}/1/../1"),
        ] {
            fs::write(folder.join(LEASE), marker).unwrap();
            cleanup(root.path());
            assert_eq!(fs::read(&image).unwrap(), SAMPLE);
        }
    }

    #[test]
    fn screenshot_cleanup_handles_cancel_partial_write_and_success() {
        let root = tempfile::tempdir().unwrap();
        for data in [None, Some(&b"partial"[..]), Some(&b"synthetic PNG"[..])] {
            let capture = TemporaryCapture::reserve(root.path(), IMAGE).unwrap();
            if let Some(bytes) = data {
                fs::write(capture.path(), bytes).unwrap();
            }
            cleanup(root.path());
            assert_eq!(fs::read(capture.path()).ok().as_deref(), data);
            drop(capture);
            assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
        }
    }

    #[test]
    fn missing_or_mismatched_ownership_never_removes_a_clip() {
        let root = tempfile::tempdir().unwrap();
        let id = Uuid::new_v4();
        let folder = root.path().join(format!("{PREFIX}{id}"));
        fs::create_dir(&folder).unwrap();
        let path = folder.join(CLIP);
        fs::write(&path, SAMPLE).unwrap();
        cleanup(root.path());
        assert_eq!(fs::read(&path).unwrap(), SAMPLE);
        for marker in [
            String::new(),
            "wrong".to_owned(),
            format!("{}/{CLIP}", Uuid::new_v4()),
            format!("{id}/saved.wav"),
            format!("{id}/../{CLIP}"),
            format!("{id}/{CLIP}{}", "x".repeat(65)),
        ] {
            fs::write(folder.join(LEASE), marker).unwrap();
            cleanup(root.path());
            assert_eq!(fs::read(&path).unwrap(), SAMPLE);
        }
    }

    #[cfg(unix)]
    #[test]
    fn cleanup_never_follows_directory_or_clip_symlinks() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let id = Uuid::new_v4();
        let outside = other.path().join(CLIP);
        fs::write(&outside, SAMPLE).unwrap();
        fs::write(other.path().join(LEASE), format!("{id}/{CLIP}")).unwrap();
        let folder = root.path().join(format!("{PREFIX}{id}"));
        symlink(other.path(), &folder).unwrap();
        cleanup(root.path());
        assert_eq!(fs::read(&outside).unwrap(), SAMPLE);
        fs::remove_file(&folder).unwrap();
        fs::create_dir(&folder).unwrap();
        symlink(other.path().join(LEASE), folder.join(LEASE)).unwrap();
        fs::write(folder.join(CLIP), SAMPLE).unwrap();
        cleanup(root.path());
        assert!(folder.join(LEASE).is_symlink());
        assert_eq!(fs::read(folder.join(CLIP)).unwrap(), SAMPLE);
        fs::remove_file(folder.join(LEASE)).unwrap();
        fs::remove_file(folder.join(CLIP)).unwrap();
        fs::write(folder.join(LEASE), format!("{id}/{CLIP}")).unwrap();
        symlink(&outside, folder.join(CLIP)).unwrap();
        cleanup(root.path());
        assert!(folder.join(CLIP).is_symlink());
        assert_eq!(fs::read(outside).unwrap(), SAMPLE);
    }
}
