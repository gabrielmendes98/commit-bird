//! Where the app keeps its data (`app.getPath("userData")`) and the atomic file
//! write every store uses.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Folder name under the per-user configuration directory, as Electron derived it
/// from the product name.
pub const APP_DIR_NAME: &str = "Meeting Copilot";

/// The per-user data folder, created on demand: `%APPDATA%\Meeting Copilot` on
/// Windows (Roaming AppData, the folder Electron used for `userData`),
/// `~/Library/Application Support/Meeting Copilot` on macOS and
/// `~/.config/Meeting Copilot` on Linux.
pub fn app_data_dir() -> PathBuf {
    let base = dirs::config_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join(APP_DIR_NAME);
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
    let mut handle = options.open(&temporary).map_err(|error| error.to_string())?;
    let pending = PreparedWrite { temporary, file };
    let result = handle.write_all(contents).and_then(|()| handle.sync_all());
    drop(handle);
    result.map(|()| pending).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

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
