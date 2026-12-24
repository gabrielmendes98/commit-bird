//! Public GitHub pictures. Only explicitly marked GitHub logins reach this cache.
//! The account and organization share a namespace on GitHub's avatar CDN.
use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::{App, Global, Image, ImageFormat};
use reqwest::Client;
use tokio::runtime::Handle;
use tokio::sync::Semaphore;

const FRESH: Duration = Duration::from_secs(24 * 3600);
const RETRY: Duration = Duration::from_secs(5 * 60);
const MAX_BYTES: usize = 1024 * 1024;
const SIZE: u32 = 96;
const CACHE_LIMIT: usize = 512;

struct Entry {
    image: Option<Arc<Image>>,
    last_used: Instant,
    // None while a lookup is running, including when displaying a stale image.
    next: Option<Instant>,
}

#[derive(Clone)]
struct Network {
    runtime: Handle,
    client: Client,
    slots: Arc<Semaphore>,
}

struct Cache {
    dir: PathBuf,
    network: Option<Network>,
    entries: HashMap<String, Entry>,
}
impl Global for Cache {}

pub fn init(data: &Path, runtime: Option<Handle>, cx: &mut App) {
    let dir = data.join("github-avatars");
    let network = runtime.and_then(|runtime| {
        let folder = dir.clone();
        runtime.spawn_blocking(move || prune(&folder));
        let client = Client::builder().https_only(true).redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(8)).build().ok()?;
        Some(Network { runtime, client, slots: Arc::new(Semaphore::new(4)) })
    });
    cx.set_global(Cache { dir, network, entries: HashMap::new() });
}

fn key(login: &str) -> Option<String> {
    commit_bird_core::workbench::valid_login(login).then(|| login.to_ascii_lowercase())
}

fn path(dir: &Path, login: &str) -> PathBuf {
    dir.join(format!("gh-{login}.png"))
}

/// Called from render. No file access, image decoding or waiting on the UI thread.
pub fn picture(login: &str, cx: &mut App) -> Option<Arc<Image>> {
    if !cx.has_global::<Cache>() { return None; }
    let cache = cx.global_mut::<Cache>();
    let login = key(login)?;
    let now = Instant::now();
    if let Some(entry) = cache.entries.get_mut(&login) {
        entry.last_used = now;
        if entry.next.is_none_or(|at| at > now) {
            return entry.image.clone();
        }
    } else if cache.entries.len() >= CACHE_LIMIT {
        // Keep visible and in-flight entries even for a very large list.
        cache.entries.retain(|_, e| e.next.is_none() || e.last_used.elapsed() < Duration::from_secs(60));
    }
    let entry = cache.entries.entry(login.clone()).or_insert(Entry { image: None, next: None, last_used: now });
    entry.next = None;
    let current = entry.image.clone();
    let file = path(&cache.dir, &login);
    let network = cache.network.clone();
    cx.spawn(async move |cx| {
        let source = file.clone();
        let cached = cx.background_executor().spawn(async move { read(&source) }).await;
        if let Some((png, remaining)) = cached {
            let fresh = !remaining.is_zero();
            cx.update(|cx| publish(&login, Some(png), fresh.then_some(remaining), cx));
            if fresh { return; }
        }
        let Some(Network { runtime, client, slots }) = network else {
            cx.update(|cx| publish(&login, None, Some(RETRY), cx));
            return;
        };
        let name = login.clone();
        let png = runtime.spawn(async move {
            let _slot = slots.acquire().await.ok()?;
            let bytes = download(&client, &name).await?;
            tokio::task::spawn_blocking(move || save(&file, &bytes)).await.ok().flatten()
        }).await.ok().flatten();
        let delay = if png.is_some() { FRESH } else { RETRY };
        cx.update(|cx| publish(&login, png, Some(delay), cx));
    }).detach();
    current
}

fn publish(login: &str, png: Option<Vec<u8>>, delay: Option<Duration>, cx: &mut App) {
    let cache = cx.global_mut::<Cache>();
    let Some(entry) = cache.entries.get_mut(login) else { return };
    entry.next = delay.map(|d| Instant::now() + d);
    if let Some(bytes) = png {
        entry.image = Some(Arc::new(Image::from_bytes(ImageFormat::Png, bytes)));
        cx.refresh_windows();
    }
}

async fn download(client: &Client, login: &str) -> Option<Vec<u8>> {
    // Use the login on the fixed public CDN, even for saved workspaces without a profile response.
    // No gh credentials, redirects, arbitrary profile URLs or extra GitHub API calls.
    let url = format!("https://avatars.githubusercontent.com/{login}?s={SIZE}");
    let mut response = client.get(url).send().await.ok()?;
    if !response.status().is_success() || response.content_length().is_some_and(|n| n > MAX_BYTES as u64) {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > MAX_BYTES { return None; }
        bytes.extend_from_slice(&chunk);
    }
    Some(bytes)
}

/// Validate cached files too. Decode only a bounded first frame and store a small static PNG.
fn normalize(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.len() > MAX_BYTES { return None; }
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(1024);
    limits.max_image_height = Some(1024);
    limits.max_alloc = Some(16 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?.thumbnail(SIZE, SIZE);
    let mut png = Cursor::new(Vec::new());
    image.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

fn read(file: &Path) -> Option<(Vec<u8>, Duration)> {
    let input = std::fs::File::open(file).ok()?;
    let age = input.metadata().ok()?.modified().ok()?.elapsed().unwrap_or(FRESH);
    let mut bytes = Vec::new();
    input.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes).ok()?;
    Some((normalize(&bytes)?, FRESH.saturating_sub(age)))
}

fn save(file: &Path, bytes: &[u8]) -> Option<Vec<u8>> {
    let png = normalize(bytes)?;
    // A read-only data folder should still allow pictures for the current run.
    let tmp = file.with_extension("tmp");
    if std::fs::create_dir_all(file.parent()?).is_ok() && std::fs::write(&tmp, &png).is_ok() {
        if std::fs::rename(&tmp, file).is_err() {
            let _ = std::fs::remove_file(tmp);
        }
    }
    Some(png)
}

fn prune(dir: &Path) {
    let Ok(files) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<_> = files.flatten().filter_map(|file| {
        let name = file.file_name();
        let login = name.to_str()?.strip_prefix("gh-")?.strip_suffix(".png")?;
        key(login)?;
        Some((file.metadata().ok()?.modified().ok()?, file.path()))
    }).collect();
    files.sort_unstable_by(|a, b| b.0.cmp(&a.0));
    for (_, file) in files.into_iter().skip(CACHE_LIMIT) {
        let _ = std::fs::remove_file(file);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(format: image::ImageFormat) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(200, 200).write_to(&mut out, format).unwrap();
        out.into_inner()
    }

    #[test]
    fn cache_keys_are_github_logins_only() {
        assert_eq!(key("Acme-Tools"), key("acme-tools"));
        assert_eq!(key("Some_User").as_deref(), Some("some_user"));
        for name in ["", "a@example.org", "../user", "owner/repo", "This PC", "https://example.org", "name?s=2"] {
            assert!(key(name).is_none(), "{name}");
        }
        assert_eq!(path(Path::new("cache"), "aux"), Path::new("cache").join("gh-aux.png"));
    }

    #[test]
    fn cached_picture_survives_restart_expiry_and_bad_refresh() {
        let dir = tempfile::tempdir().unwrap();
        let file = path(dir.path(), "team");
        assert!(read(&file).is_none());
        let png = save(&file, &sample(image::ImageFormat::Jpeg)).unwrap();
        assert_eq!(image::guess_format(&png).unwrap(), image::ImageFormat::Png);
        let decoded = image::load_from_memory(&png).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (SIZE, SIZE));
        assert!(read(&file).unwrap().1 > Duration::ZERO);
        let old = std::time::SystemTime::now() - FRESH - Duration::from_secs(10);
        std::fs::File::options().write(true).open(&file).unwrap().set_modified(old).unwrap();
        assert!(save(&file, b"not an image").is_none());
        let (still_usable, remaining) = read(&file).unwrap();
        assert!(remaining.is_zero());
        assert_eq!(still_usable, png);
        assert!(save(&file, &sample(image::ImageFormat::Png)).is_some());
        assert!(read(&file).unwrap().1 > Duration::ZERO);
    }

    #[test]
    fn invalid_images_miss_and_read_only_cache_does_not_block_display() {
        let dir = tempfile::tempdir().unwrap();
        let file = path(dir.path(), "user");
        std::fs::write(&file, b"broken").unwrap();
        assert!(read(&file).is_none());
        assert!(save(&file.join("child"), &sample(image::ImageFormat::Png)).is_some());
        assert!(normalize(&vec![0; MAX_BYTES + 1]).is_none());
        let mut oversized = Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(1025, 1).write_to(&mut oversized, image::ImageFormat::Png).unwrap();
        assert!(normalize(oversized.get_ref()).is_none());
    }

    #[test]
    fn pruning_only_removes_old_github_images() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("other.png"), b"keep").unwrap();
        for n in 0..=CACHE_LIMIT {
            std::fs::write(path(dir.path(), &n.to_string()), []).unwrap();
        }
        let first = path(dir.path(), "0");
        std::fs::File::options().write(true).open(&first).unwrap().set_modified(std::time::UNIX_EPOCH).unwrap();
        prune(dir.path());
        assert!(!first.exists());
        assert!(dir.path().join("other.png").exists());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), CACHE_LIMIT + 1);
    }

    #[tokio::test]
    #[ignore = "opt-in smoke test against GitHub's public avatar CDN"]
    async fn public_user_and_organization() {
        let client = Client::builder().https_only(true).redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(8)).build().unwrap();
        for login in ["octocat", "github"] {
            let bytes = download(&client, login).await.expect("CDN response");
            assert!(normalize(&bytes).is_some(), "{login}");
        }
    }
}
