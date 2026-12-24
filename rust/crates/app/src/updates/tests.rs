use super::*;
use ring::signature::{Ed25519KeyPair, KeyPair};
use serde_json::{Value, json};

fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

fn signed(key: &Ed25519KeyPair, value: &Value) -> Vec<u8> {
    let payload = value.to_string();
    let signature = hex(key.sign(payload.as_bytes()).as_ref());
    json!({"payload":payload,"signature":signature})
        .to_string()
        .into_bytes()
}

fn manifest(version: &str, seq: u64, now: u64, data: &[u8]) -> Value {
    json!({"sequence":seq,"expires":now+3600,"version":version,"notes":"Test notes","withdrawn":false,
        "assets":[{"target":target(),"bytes":data.len(),"sha256":hex(digest::digest(&digest::SHA256,data).as_ref())}]})
}

#[test]
fn signed_metadata_binds_the_platform_and_blocks_rollback() {
    let root = tempfile::tempdir().unwrap();
    let key = Ed25519KeyPair::from_seed_unchecked(&[13; 32]).unwrap();
    let pin = key.public_key().as_ref().try_into().unwrap();
    let check = |m: &Value, t: &str| catalog::verify(&signed(&key, m), &pin, t, root.path(), 100);
    let mut m = manifest(VERSION, 1, 100, b"test");
    assert!(matches!(check(&m, &target()), Ok(Status::Current(..))));
    m["sequence"] = 2.into();
    m["version"] = "99.0.0".into();
    assert!(check(&m, "wrong-cpu").is_err());
    for (i, (cpu, filename)) in [
        ("windows-x86_64", "CommitBird-99.0.0-Setup.exe"),
        ("macos-aarch64", "CommitBird-99.0.0-macos-aarch64.zip"),
        ("macos-x86_64", "CommitBird-99.0.0-macos-x86_64.zip"),
    ].into_iter().enumerate() {
        m["sequence"] = (i + 3).into();
        m["assets"][0]["target"] = json!(cpu);
        let Ok(Status::Available(update)) = check(&m, cpu) else {
            panic!("missing offer for {cpu}");
        };
        assert_eq!(update.filename, filename);
        let mut changed = m.clone();
        changed["notes"] = "changed".into();
        assert_eq!(check(&changed, cpu), Err(INVALID));
    }
    let mut tampered = signed(&key, &m);
    let pos = tampered.windows(4).position(|s| s == b"Test").unwrap();
    tampered[pos] = b'X';
    assert_eq!(
        catalog::verify(&tampered, &pin, &target(), root.path(), 100),
        Err(INVALID)
    );
    assert!(catalog::verify(&signed(&key, &m), &[1; 32], &target(), root.path(), 100).is_err());
    assert!(catalog::verify(&signed(&key, &m), &pin, &target(), root.path(), 4000).is_err());
    let old = m.clone();
    m["sequence"] = 6.into();
    m["withdrawn"] = true.into();
    m["assets"] = json!([]);
    assert!(matches!(check(&m, &target()), Ok(Status::Withdrawn(..))));
    assert_eq!(check(&old, &target()), Err(INVALID));
}

#[cfg(debug_assertions)]
#[tokio::test]
async fn interrupted_or_tampered_download_is_never_promoted_and_retry_keeps_prior_files() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let old = dir.join("old-installer");
    std::fs::write(&old, b"old").unwrap();
    let key = Ed25519KeyPair::from_seed_unchecked(&[29; 32]).unwrap();
    let feed = Feed {
        directory: dir.into(),
        key: key.public_key().as_ref().try_into().unwrap(),
        client: reqwest::Client::new(),
        fixture: Some(dir.into()),
    };
    assert_eq!(feed.check().await, Err(OFFLINE));
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let mut m = manifest("99.0.0", 1, now, b"good");
    std::fs::write(dir.join("desktop.json"), signed(&key, &m)).unwrap();
    let Status::Available(offer) = feed.check().await.unwrap() else {
        panic!("missing offer")
    };
    for content in ["go", "evil", "good extra"] {
        std::fs::write(dir.join(&offer.filename), content).unwrap();
        assert_eq!(feed.stage(offer.clone()).await, Err(INVALID));
        assert!(
            !std::fs::read_dir(dir)
                .unwrap()
                .flatten()
                .any(|f| f.file_type().unwrap().is_dir()
                    || f.file_name().to_string_lossy().ends_with(".part"))
        );
    }
    std::fs::write(dir.join(&offer.filename), b"good").unwrap();
    let Status::Staged(_, file) = feed.stage(offer.clone()).await.unwrap() else {
        panic!("not staged")
    };
    assert_eq!(std::fs::read(&file).unwrap(), b"good");
    assert_eq!(std::fs::read(&old).unwrap(), b"old");
    assert!(matches!(
        feed.revalidate(offer.clone(), file.clone()).await,
        Ok(Status::Staged(..))
    ));
    std::fs::write(&file, b"evil").unwrap();
    assert_eq!(
        feed.revalidate(offer.clone(), file.clone()).await,
        Err(INVALID)
    );
    std::fs::write(&file, b"good").unwrap();
    m["sequence"] = 2.into();
    m["withdrawn"] = true.into();
    std::fs::write(dir.join("desktop.json"), signed(&key, &m)).unwrap();
    assert!(matches!(
        feed.revalidate(offer.clone(), file).await,
        Ok(Status::Withdrawn(..))
    ));
    assert_eq!(feed.stage(offer).await, Err(CHANGED));
}
