//! Sets, reads back and deletes a test key under a test service name in Windows Credential
//! Manager (target `PROBE_KEY.Commit Bird Probe`), leaving nothing behind.
#[path = "common/mod.rs"]
mod common;

#[cfg(not(windows))]
fn main() {
    println!("SKIP probe_secrets: Windows only");
}

#[cfg(windows)]
fn main() {
    use commit_bird_core::SecretStore;
    use commit_bird_platform::secrets::KeyringSecretStore;

    let store = KeyringSecretStore::with_service("Commit Bird Probe");
    let key = "PROBE_KEY";
    let value = "sk-probe-1234 ✓ ünïcødé";
    let missing_before = store.get(key);
    let set = store.set(key, value);
    let read = store.get(key);
    let overwrite = store.set(key, "second");
    let read2 = store.get(key);
    let delete = store.delete(key);
    let after = store.get(key);
    let delete_again = store.delete(key);
    println!("before: {missing_before:?}\nset: {set:?}\nread: {read:?}\noverwrite: {overwrite:?} -> {read2:?}\ndelete: {delete:?}\nafter: {after:?}\ndelete again: {delete_again:?}");
    let ok = matches!(missing_before, Ok(None))
        && set.is_ok()
        && read.as_ref().ok().and_then(|v| v.as_deref()) == Some(value)
        && read2.as_ref().ok().and_then(|v| v.as_deref()) == Some("second")
        && delete.is_ok()
        && matches!(after, Ok(None))
        && delete_again.is_ok();
    common::verdict("probe_secrets", ok, "set, read back, overwrite, delete and idempotent delete under service \"Commit Bird Probe\"");
}
