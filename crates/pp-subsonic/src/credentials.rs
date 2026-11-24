use std::{collections::HashMap, sync::Mutex};
use zeroize::Zeroizing;

use crate::{Error, Result};

/// Contains a password or a server-issued API key. Debug and Serialize are deliberately absent.
#[derive(Clone)]
pub struct Secret(pub(crate) Zeroizing<String>);
impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(Zeroizing::new(value.into()))
    }
}

/// Blocking Secret Service calls belong on the shell's blocking pool.
pub trait CredentialStore: Send + Sync {
    fn save(&self, account: &str, value: &Secret) -> Result<()>;
    fn load(&self, account: &str) -> Result<Secret>;
    fn remove(&self, account: &str) -> Result<()>;
}
pub struct SecretService;
impl SecretService {
    fn entry(account: &str) -> Result<keyring::Entry> {
        keyring::Entry::new("org.patina.Player.subsonic", account).map_err(|_| Error::Keyring)
    }
}
impl CredentialStore for SecretService {
    fn save(&self, account: &str, value: &Secret) -> Result<()> {
        Self::entry(account)?
            .set_password(&value.0)
            .map_err(|_| Error::Keyring)
    }
    fn load(&self, account: &str) -> Result<Secret> {
        Self::entry(account)?
            .get_password()
            .map(Secret::new)
            .map_err(|_| Error::Keyring)
    }
    fn remove(&self, account: &str) -> Result<()> {
        Self::entry(account)?
            .delete_credential()
            .map_err(|_| Error::Keyring)
    }
}
#[derive(Default)]
pub struct MemoryStore(Mutex<HashMap<String, Secret>>);
impl CredentialStore for MemoryStore {
    fn save(&self, account: &str, value: &Secret) -> Result<()> {
        self.0
            .lock()
            .map_err(|_| Error::Keyring)?
            .insert(account.into(), value.clone());
        Ok(())
    }
    fn load(&self, account: &str) -> Result<Secret> {
        self.0
            .lock()
            .map_err(|_| Error::Keyring)?
            .get(account)
            .cloned()
            .ok_or(Error::Keyring)
    }
    fn remove(&self, account: &str) -> Result<()> {
        self.0.lock().map_err(|_| Error::Keyring)?.remove(account);
        Ok(())
    }
}
