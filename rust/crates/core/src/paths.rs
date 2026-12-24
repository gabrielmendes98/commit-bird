//! Where the app keeps its data (`app.getPath("userData")`) and the atomic file
//! write every store uses.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

pub const APP_DIR_NAME: &str = "Commit Bird";
const LEGACY_DIR_NAMES: [&str; 2] = ["Commitbird", "Meeting Copilot"];

/// Never relocate an existing profile or a worktree implicitly. An inaccessible
/// directory must surface an error instead of creating an apparently empty profile.
pub(crate) fn product_folder(base: &Path) -> PathBuf {
    let current = base.join(APP_DIR_NAME);
    if matches!(current.try_exists(), Ok(false)) {
        for name in LEGACY_DIR_NAMES {
            let legacy = base.join(name);
            if !matches!(legacy.try_exists(), Ok(false)) {
                return legacy;
            }
        }
    }
    current
}

/// Finder launches GUI programs with a shorter PATH than a login shell. Keep the inherited
/// absolute entries and add the usual native, Homebrew and per-user CLI installation locations.
/// Reads no shell startup files and runs no commands.
#[cfg(target_os = "macos")]
pub fn macos_command_folders(
    path: Option<std::ffi::OsString>,
    home: Option<std::ffi::OsString>,
) -> Vec<PathBuf> {
    let mut folders = Vec::new();
    let mut add = |folder: PathBuf| {
        if folder.is_absolute() && !folders.contains(&folder) {
            folders.push(folder);
        }
    };
    if let Some(path) = path {
        for folder in std::env::split_paths(&path) {
            add(folder);
        }
    }
    if let Some(home) = home.map(PathBuf::from).filter(|dir| dir.is_absolute()) {
        for relative in [".local/bin", ".cargo/bin", ".volta/bin", ".npm-global/bin"] {
            add(home.join(relative));
        }
        // npm CLIs installed under nvm are found even when Finder did not inherit nvm's PATH.
        let mut nvm = fs::read_dir(home.join(".nvm/versions/node"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let version = entry.file_name();
                let mut parts = version.to_str()?.strip_prefix('v')?.split('.');
                let version = (
                    parts.next()?.parse::<u32>().ok()?,
                    parts.next()?.parse::<u32>().ok()?,
                    parts.next()?.parse::<u32>().ok()?,
                );
                if parts.next().is_some() {
                    return None;
                }
                Some((version, entry.path().join("bin")))
            })
            .collect::<Vec<_>>();
        nvm.sort_by_key(|entry| std::cmp::Reverse(entry.0));
        for (_, folder) in nvm {
            add(folder);
        }
    }
    for directory in [
        "/opt/homebrew/bin",
        "/opt/homebrew/sbin",
        "/usr/local/bin",
        "/usr/local/sbin",
        "/opt/local/bin",
        "/opt/local/sbin",
        "/usr/bin",
        "/bin",
        "/usr/sbin",
        "/sbin",
    ] {
        add(PathBuf::from(directory));
    }
    folders
}

/// PATH for child processes (including npm shebangs and git helpers) started by the app.
#[cfg(target_os = "macos")]
pub fn macos_command_path() -> std::ffi::OsString {
    let path = std::env::var_os("PATH");
    std::env::join_paths(macos_command_folders(
        path.clone(),
        std::env::var_os("HOME"),
    ))
    .unwrap_or_else(|_| path.unwrap_or_default())
}

/// Locate the native helpers in a developer build or a signed macOS app.
/// Never interpret an empty override or the working directory as a trusted source.
pub fn native_helper(name: &str) -> Result<PathBuf, String> {
    let executable = std::env::current_exe().map_err(|e| e.to_string())?;
    let override_dir = crate::config::env_os("COMMIT_BIRD_HELPERS_DIR").map(PathBuf::from);
    helper_path(name, &executable, override_dir.as_deref())
}

fn helper_path(
    name: &str,
    executable: &Path,
    override_dir: Option<&Path>,
) -> Result<PathBuf, String> {
    let relative = match name {
        "audio-capture" => Path::new("audio-capture"),
        "speech-transcribe" => {
            Path::new("CommitBird Speech.app/Contents/MacOS/SpeechTranscribe")
        }
        _ => return Err(format!("Unknown native helper {name}.")),
    };
    let mut candidates = Vec::new();
    if let Some(directory) = override_dir {
        if !directory.is_absolute() {
            return Err("COMMIT_BIRD_HELPERS_DIR must be an absolute path.".into());
        }
        candidates.push(directory.to_owned());
    }
    if let Some(directory) = executable.parent() {
        candidates.push(directory.to_owned());
        if directory.ends_with("Contents/MacOS")
            && let Some(contents) = directory.parent()
        {
            candidates.push(contents.join("Helpers"));
        }
    }
    candidates.into_iter().map(|dir| dir.join(relative)).find(|path| path.is_file())
        .ok_or_else(|| format!("Native helper {name} is missing. Build the macOS helpers and set COMMIT_BIRD_HELPERS_DIR, or reinstall Commit Bird."))
}

/// Per-user configuration under AppData, Application Support or XDG config.
/// Older installations keep their existing path, including during rollback.
pub fn app_data_dir() -> PathBuf {
    let base = dirs::config_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = product_folder(&base);
    // A failure here resurfaces with a useful message when a store writes its file.
    let _ = create_private_dir(&dir);
    dir
}

/// `fs.mkdirSync(dir, { recursive: true, mode: 0o700 })`.
pub fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
    }
    #[cfg(not(unix))]
    {
        fs::create_dir_all(dir)
    }
}

/// Replace `file` atomically: write a uniquely named temporary file next to it
/// (created exclusively, owner-only on Unix), then rename it over the target. The
/// temporary file is removed when anything fails. The parent folder is created
/// first. Port of `writePrivateJson` (`src/meeting-history.ts:23`), also used for
/// the settings and context stores, which wrote `${file}.tmp` and renamed it.
pub fn write_file_atomic(file: &Path, contents: &[u8]) -> Result<(), String> {
    prepare_write(file, contents)?.commit()
}

/// A private, flushed file. Only the final rename needs the writer's turn.
/// Dropping a cancelled or superseded write leaves the original untouched.
pub(crate) struct PreparedWrite {
    temporary: PathBuf,
    file: PathBuf,
}

impl PreparedWrite {
    pub(crate) fn commit(self) -> Result<(), String> {
        fs::rename(&self.temporary, &self.file).map_err(|error| error.to_string())
    }
}

impl Drop for PreparedWrite {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.temporary);
    }
}

pub(crate) fn prepare_write(file: &Path, contents: &[u8]) -> Result<PreparedWrite, String> {
    if let Some(parent) = file
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        create_private_dir(parent).map_err(|error| error.to_string())?;
    }
    let mut temporary = file.as_os_str().to_owned();
    temporary.push(format!(".{}.tmp", uuid::Uuid::new_v4()));
    let temporary = PathBuf::from(temporary);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = file.to_owned();
    let mut handle = options
        .open(&temporary)
        .map_err(|error| error.to_string())?;
    let pending = PreparedWrite { temporary, file };
    let result = handle.write_all(contents).and_then(|()| handle.sync_all());
    drop(handle);
    result.map(|()| pending).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_profiles_use_commit_bird_and_upgrades_preserve_old_data_in_place() {
        let root = tempfile::tempdir().unwrap();
        let new = root.path().join("Commit Bird");
        let old = root.path().join("Meeting Copilot");
        assert_eq!(product_folder(root.path()), new);
        fs::create_dir(&old).unwrap();
        fs::write(old.join("notes"), "original meeting").unwrap();
        assert_eq!(product_folder(root.path()), old);
        assert!(!new.exists());
        let previous = root.path().join("Commitbird");
        fs::create_dir(&previous).unwrap();
        assert_eq!(product_folder(root.path()), previous);
        assert!(!new.exists());
        fs::create_dir(&new).unwrap();
        assert_eq!(product_folder(root.path()), new);
        assert_eq!(fs::read_to_string(old.join("notes")).unwrap(), "original meeting");
    }

    #[test]
    fn native_helpers_are_restricted_to_known_names_and_locations() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let exe = root.join("Contents/MacOS/commit-bird");
        let audio = root.join("Contents/MacOS/audio-capture");
        let speech = root
            .join("Contents/Helpers/CommitBird Speech.app/Contents/MacOS/SpeechTranscribe");
        for helper in [&audio, &speech] {
            fs::create_dir_all(helper.parent().unwrap()).unwrap();
            fs::write(helper, b"fixture").unwrap();
        }
        assert_eq!(helper_path("audio-capture", &exe, None), Ok(audio));
        assert_eq!(helper_path("speech-transcribe", &exe, None), Ok(speech));
        assert!(helper_path("speech-transcribe", &root.join("Contents/debug/app"), None).is_err());
        assert!(helper_path("../audio-capture", &exe, None).is_err());
        assert!(helper_path("audio-capture", &exe, Some(Path::new(""))).is_err());
        assert!(helper_path("audio-capture", &exe, Some(Path::new("relative"))).is_err());
        let debug = root.join("debug");
        fs::create_dir_all(&debug).unwrap();
        fs::write(debug.join("audio-capture"), b"fixture").unwrap();
        assert_eq!(
            helper_path("audio-capture", &exe, Some(&debug)),
            Ok(debug.join("audio-capture"))
        );
    }

    #[test]
    fn atomic_write_replaces_the_file_and_leaves_no_temporary_files() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("nested").join("value.json");
        write_file_atomic(&file, b"first").unwrap();
        write_file_atomic(&file, b"second").unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "second");
        let names: Vec<_> = fs::read_dir(file.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["value.json"]);
    }
}
