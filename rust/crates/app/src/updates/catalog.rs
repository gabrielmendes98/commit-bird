//! Signed metadata, shared by discovery and the final pre-handoff check.
//! URLs and filenames are derived locally. No commands or links come from the feed.
use super::{Status, Update, VERSION};
use copilot_core::paths::write_file_atomic;
use ring::{digest, signature};
use semver::Version;
use serde::Deserialize;
use std::path::Path;

pub const INVALID: &str = "Update verification failed. Your installed app is unchanged.";
pub const DISK: &str =
    "Could not save update files. Check free space and folder permissions, then try again.";
pub const CHANGED: &str = "This release changed during download. Check for updates again.";
pub const MAX_CATALOG: usize = 64 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    payload: String,
    signature: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Catalog {
    sequence: u64,
    expires: u64,
    version: String,
    withdrawn: bool,
    notes: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Asset {
    target: String,
    bytes: u64,
    sha256: String,
}

pub fn unhex<const N: usize>(s: &str) -> Result<[u8; N], &'static str> {
    if s.len() != N * 2 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(INVALID);
    }
    let mut bytes = [0; N];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&s[index * 2..index * 2 + 2], 16).map_err(|_| INVALID)?;
    }
    Ok(bytes)
}

pub fn verify(
    raw: &[u8],
    key: &[u8; 32],
    target: &str,
    directory: &Path,
    now: u64,
) -> Result<Status, &'static str> {
    if raw.len() > MAX_CATALOG {
        return Err(INVALID);
    }
    let signed: Envelope = serde_json::from_slice(raw).map_err(|_| INVALID)?;
    let payload = signed.payload.as_bytes();
    signature::UnparsedPublicKey::new(&signature::ED25519, key)
        .verify(payload, &unhex::<64>(&signed.signature)?)
        .map_err(|_| INVALID)?;
    let info: Catalog = serde_json::from_slice(payload).map_err(|_| INVALID)?;
    let version = Version::parse(&info.version).map_err(|_| INVALID)?;
    if !version.pre.is_empty()
        || !version.build.is_empty()
        || info.sequence == 0
        || info.notes.trim().is_empty()
        || info.notes.chars().count() > 2000
        || info.assets.len() > 3
    {
        return Err(INVALID);
    }
    if info.expires <= now || info.expires - now > 31 * 86400 {
        return Err(
            "Update information expired or the clock is incorrect. Check the date and try again.",
        );
    }
    // Reject older snapshots and a second payload claiming an already accepted sequence.
    let file = directory.join("last-release.json");
    let fingerprint = digest::digest(&digest::SHA256, payload).as_ref().to_vec();
    let next = (info.sequence, fingerprint);
    match std::fs::read(&file) {
        Ok(bytes) => {
            let previous: (u64, Vec<u8>) = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
            if previous.0 > next.0 || (previous.0 == next.0 && previous != next) {
                return Err(INVALID);
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(_) => return Err(DISK),
    }
    write_file_atomic(&file, &serde_json::to_vec(&next).map_err(|_| DISK)?).map_err(|_| DISK)?;
    if info.withdrawn {
        return Ok(Status::Withdrawn(info.version, info.notes));
    }
    if version <= Version::parse(VERSION).map_err(|_| INVALID)? {
        return Ok(Status::Current(info.version, info.notes));
    }
    let mut matches = info.assets.iter().filter(|a| a.target == target);
    let asset = matches
        .next()
        .ok_or("There is no verified download for this platform yet.")?;
    if matches.next().is_some() || !(1..=1024 * 1024 * 1024).contains(&asset.bytes) {
        return Err(INVALID);
    }
    let filename = match target {
        "windows-x86_64" => format!("MeetingCopilot-{version}-Setup.exe"),
        "macos-aarch64" | "macos-x86_64" => format!("MeetingCopilot-{version}-{target}.zip"),
        _ => return Err("This platform does not support desktop updates."),
    };
    Ok(Status::Available(Update {
        version: info.version,
        notes: info.notes,
        sequence: info.sequence,
        filename,
        bytes: asset.bytes,
        hash: unhex(&asset.sha256)?,
    }))
}
