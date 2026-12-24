//! User-initiated updates. Stage privately and let the OS installer handle replacement.
//! A build without a pinned public key never treats a download as trusted.
mod catalog;
#[cfg(test)]
mod tests;
use crate::controller::Store;
use catalog::{CHANGED, DISK, INVALID, MAX_CATALOG};
use commit_bird_core::paths::create_private_dir;
use gpui_kit::Context;
use ring::digest;
use std::io::Read;
use std::{
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const RELEASES: &str = "https://github.com/gabrielmendes98/meeting-copilot/releases";
const OFFLINE: &str = "Could not reach the release service. Check your connection and try again.";
const NOT_CONFIGURED: &str =
    "This build has no trusted update key. You can still read release notes.";
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Update {
    pub version: String,
    pub notes: String,
    pub filename: String,
    sequence: u64,
    pub bytes: u64,
    hash: [u8; 32],
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Idle,
    Checking,
    Downloading,
    Current(String, String),
    Available(Update),
    Withdrawn(String, String),
    Staged(Update, PathBuf),
    Failed(&'static str),
}

pub fn target() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

struct Feed {
    directory: PathBuf,
    key: [u8; 32],
    client: reqwest::Client,
    #[cfg(debug_assertions)]
    fixture: Option<PathBuf>,
}

impl Feed {
    fn new(data: &Path) -> Result<Self> {
        #[cfg(debug_assertions)]
        let fixture = commit_bird_core::config::env_os("COMMIT_BIRD_TEST_RELEASE_DIR")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute() && commit_bird_core::config::env_os("COMMIT_BIRD_DATA_DIR").is_some());
        let key = option_env!("COMMIT_BIRD_UPDATE_PUBLIC_KEY")
            .or(option_env!("COPILOT_UPDATE_PUBLIC_KEY"))
            .map(str::to_owned);
        #[cfg(debug_assertions)]
        let key = match &fixture {
            Some(dir) => std::fs::read_to_string(dir.join("public.hex")).ok(),
            None => key,
        };
        let key = catalog::unhex(key.as_deref().ok_or(NOT_CONFIGURED)?.trim())?;
        let client = reqwest::Client::builder()
            .https_only(true)
            .user_agent(concat!("CommitBird/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(600))
            .build()
            .map_err(|_| OFFLINE)?;
        let directory = data.join("updates");
        create_private_dir(&directory).map_err(|_| DISK)?;
        Ok(Self {
            directory,
            key,
            client,
            #[cfg(debug_assertions)]
            fixture,
        })
    }

    async fn read(
        &self,
        location: &str,
        limit: u64,
        mut write: impl FnMut(&[u8]) -> Result<()>,
    ) -> Result<u64> {
        let mut size = 0u64;
        let mut consume = |chunk: &[u8]| {
            size += chunk.len() as u64;
            if size > limit {
                return Err(INVALID);
            }
            write(chunk)
        };
        #[cfg(debug_assertions)]
        if let Some(folder) = &self.fixture {
            let mut file =
                std::fs::File::open(folder.join(location.rsplit('/').next().ok_or(INVALID)?))
                    .map_err(|_| OFFLINE)?;
            let mut buf = [0u8; 16384];
            loop {
                let n = file.read(&mut buf).map_err(|_| OFFLINE)?;
                if n == 0 {
                    return Ok(size);
                }
                consume(&buf[..n])?;
            }
        }
        let mut request = self.client.get(format!("{RELEASES}/{location}"));
        if limit == MAX_CATALOG as u64 {
            request = request
                .timeout(Duration::from_secs(20))
                .header("Cache-Control", "no-cache");
        }
        let mut response = request.send().await.map_err(|_| OFFLINE)?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err("The release is unavailable. Check for updates again later.");
        }
        if !response.status().is_success() {
            return Err(OFFLINE);
        }
        if response.content_length().is_some_and(|n| n > limit) {
            return Err(INVALID);
        }
        while let Some(chunk) = response.chunk().await.map_err(|_| OFFLINE)? {
            consume(&chunk)?;
        }
        Ok(size)
    }

    async fn check(&self) -> Result<Status> {
        let mut bytes = Vec::new();
        self.read(
            "latest/download/desktop.json",
            MAX_CATALOG as u64,
            |chunk| {
                bytes.extend_from_slice(chunk);
                Ok(())
            },
        )
        .await?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| INVALID)?
            .as_secs();
        catalog::verify(&bytes, &self.key, &target(), &self.directory, now)
    }

    // Check a second time on handoff. A file can be changed locally or a
    // previously valid release withdrawn while Settings is open.
    async fn revalidate(&self, offer: Update, path: PathBuf) -> Result<Status> {
        let latest = self.check().await?;
        if latest != Status::Available(offer.clone()) {
            return if matches!(latest, Status::Withdrawn(..)) {
                Ok(latest)
            } else {
                Err(CHANGED)
            };
        }
        if path.is_symlink() {
            return Err(INVALID);
        }
        let mut file = std::fs::File::open(&path).map_err(|_| INVALID)?;
        let mut digest = digest::Context::new(&digest::SHA256);
        let mut buf = [0u8; 16 * 1024];
        let mut size = 0;
        loop {
            let read = file.read(&mut buf).map_err(|_| INVALID)?;
            if read == 0 {
                break;
            }
            size += read as u64;
            if size > offer.bytes {
                return Err(INVALID);
            }
            digest.update(&buf[..read]);
        }
        if size != offer.bytes || digest.finish().as_ref() != offer.hash {
            return Err(INVALID);
        }
        Ok(Status::Staged(offer, path))
    }

    async fn stage(&self, offer: Update) -> Result<Status> {
        // Never overwrite an existing installer or touch the running executable.
        if self.check().await? != Status::Available(offer.clone()) {
            return Err(CHANGED);
        }
        let mut temp = tempfile::Builder::new()
            .suffix(".part")
            .tempfile_in(&self.directory)
            .map_err(|_| DISK)?;
        let mut hash = digest::Context::new(&digest::SHA256);
        let asset = format!("download/v{}/{}", offer.version, offer.filename);
        let size = self
            .read(&asset, offer.bytes, |chunk| {
                hash.update(chunk);
                temp.write_all(chunk).map_err(|_| DISK)
            })
            .await?;
        if size != offer.bytes || hash.finish().as_ref() != offer.hash {
            return Err(INVALID);
        }
        temp.as_file().sync_all().map_err(|_| DISK)?;
        let latest = self.check().await?;
        if latest != Status::Available(offer.clone()) {
            return if matches!(latest, Status::Withdrawn(..)) {
                Ok(latest)
            } else {
                Err(CHANGED)
            };
        }
        // An independent local folder per successful attempt also preserves the prior version.
        let folder = tempfile::Builder::new()
            .prefix("verified-")
            .tempdir_in(&self.directory)
            .map_err(|_| DISK)?;
        let file = folder.path().join(&offer.filename);
        temp.persist_noclobber(&file).map_err(|_| DISK)?;
        let _ = folder.keep();
        Ok(Status::Staged(offer, file))
    }
}

impl Store {
    pub(crate) fn show_update(&mut self, cx: &mut Context<Self>) {
        let Status::Staged(offer, path) = self.state.updates.clone() else {
            return;
        };
        self.update_task(
            Status::Checking,
            true,
            move |feed| async move { feed.revalidate(offer, path).await },
            cx,
        );
    }

    pub(crate) fn check_updates(&mut self, download: bool, cx: &mut Context<Self>) {
        let offer = match (&self.state.updates, download) {
            (Status::Checking | Status::Downloading, _) => return,
            (Status::Available(update), true) => Some(update.clone()),
            (_, true) => return,
            _ => None,
        };
        self.update_task(
            if download {
                Status::Downloading
            } else {
                Status::Checking
            },
            false,
            move |feed| async move {
                match offer {
                    Some(update) => feed.stage(update).await,
                    None => feed.check().await,
                }
            },
            cx,
        );
    }

    fn update_task<F: Future<Output = Result<Status>> + Send + 'static>(
        &mut self,
        pending: Status,
        reveal: bool,
        work: impl FnOnce(Feed) -> F + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(services) = self.services.as_ref() else {
            return;
        };
        let data = services.data_dir.clone();
        self.state.updates = pending;
        cx.notify();
        let task = services
            .runtime
            .spawn(async move { work(Feed::new(&data)?).await });
        cx.spawn(async move |this, cx| {
            let result = task
                .await
                .unwrap_or(Err(OFFLINE))
                .unwrap_or_else(Status::Failed);
            let _ = this.update(cx, |store, cx| {
                if reveal && let Status::Staged(_, path) = &result {
                    cx.reveal_path(path);
                }
                store.state.updates = result;
                cx.notify();
            });
        })
        .detach();
    }
}
