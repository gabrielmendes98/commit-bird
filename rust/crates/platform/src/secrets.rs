//! API key storage: the replacement for Electron `safeStorage` (`src/settings.ts`).
//!
//! On Windows each key is a generic credential in the Windows Credential Manager with target
//! name `{key}.{service}` (keyring's default), e.g. `AGENT_API_KEY.Meeting Copilot`.
//! macOS uses a generic password in Keychain identified by service and account (key).

use commit_bird_core::SecretStore;

/// [`SecretStore`] backed by the OS credential store, service [`crate::APP_NAME`] by default.
#[derive(Clone, Debug)]
pub struct KeyringSecretStore {
    service: String,
}

impl Default for KeyringSecretStore {
    fn default() -> Self {
        Self::new()
    }
}

impl KeyringSecretStore {
    /// The app's store (service `Meeting Copilot`).
    pub fn new() -> Self {
        Self::with_service(crate::APP_NAME)
    }

    /// A store under another service name (tests and probes).
    pub fn with_service(service: &str) -> Self {
        Self { service: service.to_string() }
    }

    pub fn service(&self) -> &str {
        &self.service
    }
}

#[cfg(any(windows, target_os = "macos"))]
mod imp {
    use keyring::{Entry, Error};

    #[cfg(windows)]
    const STORE: &str = "Windows Credential Manager";
    #[cfg(target_os = "macos")]
    const STORE: &str = "macOS Keychain";

    fn unavailable(error: Error) -> String {
        format!("{STORE} is unavailable ({error}). Settings were not saved.")
    }

    fn entry(service: &str, key: &str) -> Result<Entry, String> {
        Entry::new(service, key).map_err(unavailable)
    }

    pub fn get(service: &str, key: &str) -> Result<Option<String>, String> {
        match entry(service, key)?.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(Error::NoEntry) => Ok(None),
            Err(error) => Err(format!("Could not read {key} from {STORE}: {error}")),
        }
    }

    pub fn set(service: &str, key: &str, value: &str) -> Result<(), String> {
        entry(service, key)?.set_password(value).map_err(unavailable)
    }

    pub fn delete(service: &str, key: &str) -> Result<(), String> {
        match entry(service, key)?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(error) => Err(format!("Could not delete {key} from {STORE}: {error}")),
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod imp {
    fn unsupported<T>() -> Result<T, String> {
        Err(crate::not_supported("Secure key storage"))
    }
    pub fn get(_service: &str, _key: &str) -> Result<Option<String>, String> {
        unsupported()
    }
    pub fn set(_service: &str, _key: &str, _value: &str) -> Result<(), String> {
        unsupported()
    }
    pub fn delete(_service: &str, _key: &str) -> Result<(), String> {
        unsupported()
    }
}

impl SecretStore for KeyringSecretStore {
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        imp::get(&self.service, key)
    }

    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        imp::set(&self.service, key, value)
    }

    /// Deleting a key that is not stored succeeds.
    fn delete(&self, key: &str) -> Result<(), String> {
        imp::delete(&self.service, key)
    }
}
