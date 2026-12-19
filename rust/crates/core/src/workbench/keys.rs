//! The keys of the features the original does not have. They are kept like its API keys (the
//! Credential Manager of Windows), but in a list of their own, because its list is compared with the
//! original. They are never in a settings file, a log or what the app says about its state.
use std::collections::BTreeMap;

use crate::text::js_trim;
use crate::{Env, SecretStore};

pub const MEETING_AGENT_KEY: &str = "MEETING_AGENT_API_KEY";
/// Every service has its own key, so that choosing another one sends it no key of the first.
pub const MEETING_AGENT_VEXA_KEY: &str = "MEETING_AGENT_VEXA_API_KEY";
pub const ROOMS_KEY: &str = "ROOMS_API_SECRET";
pub const ROOMS_PASSPHRASE: &str = "ROOMS_PASSPHRASE";
pub const WORKBENCH_KEYS: [&str; 4] = [MEETING_AGENT_KEY, MEETING_AGENT_VEXA_KEY, ROOMS_KEY, ROOMS_PASSPHRASE];
const KEY_MAX: usize = 2_000;

/// Text that no output may show: a key, a link with a passcode.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secret(pub String);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Secret")
    }
}

#[derive(Clone, Default)]
pub struct WorkbenchKeys(BTreeMap<&'static str, String>);

/// Says only which keys there are.
impl std::fmt::Debug for WorkbenchKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.debug_set().entries(self.0.keys()).finish()
    }
}

impl WorkbenchKeys {
    /// A stored key counts more than one from the environment or a `.env` file.
    pub fn load(store: &dyn SecretStore, env: &Env) -> Self {
        let one = |key: &'static str| {
            let value = store.get(key).ok().flatten().or_else(|| env.get(key).cloned())?;
            let value = js_trim(&value).to_string();
            (!value.is_empty()).then_some((key, value))
        };
        Self(WORKBENCH_KEYS.into_iter().filter_map(one).collect())
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str)
    }

    /// Stores a new value; an empty one removes the key.
    pub fn set(&mut self, store: &dyn SecretStore, key: &str, value: &str) -> Result<(), String> {
        let Some(key) = WORKBENCH_KEYS.into_iter().find(|k| *k == key) else { return Err("This key is not known.".into()) };
        let value = js_trim(value);
        if value.chars().count() > KEY_MAX || value.chars().any(char::is_control) {
            return Err("This key is not valid.".into());
        }
        let unavailable = |e: String| format!("Credential storage is unavailable. The key was not saved. ({e})");
        if value.is_empty() {
            store.delete(key).map_err(unavailable)?;
            self.0.remove(key);
        } else {
            store.set(key, value).map_err(unavailable)?;
            self.0.insert(key, value.to_string());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MemorySecretStore;

    #[test]
    fn keys_are_in_the_store_and_never_in_words() {
        let store = MemorySecretStore::default();
        let env: Env = [(MEETING_AGENT_KEY.to_string(), " from-env ".to_string())].into();
        let mut keys = WorkbenchKeys::load(&store, &env);
        assert_eq!(keys.get(MEETING_AGENT_KEY), Some("from-env"));
        keys.set(&store, MEETING_AGENT_KEY, " s3cret\n").unwrap();
        keys.set(&store, ROOMS_KEY, "other").unwrap();
        let again = WorkbenchKeys::load(&store, &env);
        assert_eq!((again.get(MEETING_AGENT_KEY), again.get(ROOMS_PASSPHRASE)), (Some("s3cret"), None));
        assert!(!format!("{again:?}").contains("s3cret"));
        keys.set(&store, MEETING_AGENT_KEY, "").unwrap();
        assert_eq!(WorkbenchKeys::load(&store, &Env::new()).get(MEETING_AGENT_KEY), None);
        assert!(keys.set(&store, "AGENT_API_KEY", "x").is_err() && keys.set(&store, ROOMS_KEY, "a\nb").is_err());
        // The list of the original stays its own.
        assert!(WORKBENCH_KEYS.iter().all(|k| !crate::settings::SECRET_KEYS.contains(k)));
    }
}
