//! Passwords and sign-in tokens live in the system's key store, never in the
//! mail database or a file of ours.

use crate::error::{Error, Result};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

pub trait SecretStore: Send + Sync {
    fn get(&self, account: &str) -> Result<Option<String>>;
    fn set(&self, account: &str, secret: &str) -> Result<()>;
    fn delete(&self, account: &str) -> Result<()>;
}

/// Where this person's passwords are kept. The folder is only for a package that
/// can't reach the system's key store itself.
pub fn open(data: &std::path::Path) -> Result<Box<dyn SecretStore>> {
    #[cfg(target_os = "linux")]
    if crate::sandbox::inside() {
        return Ok(Box::new(crate::sandbox::PortalStore::new(data)));
    }
    let _ = data;
    Ok(Box::new(SystemStore::open()?))
}

const SERVICE: &str = "denlomail";

pub struct SystemStore(Arc<keyring_core::CredentialStore>);

impl SystemStore {
    /// Android's store needs the app to be running, so open it from there.
    pub fn open() -> Result<Self> {
        #[cfg(target_os = "android")]
        use android_native_keyring_store::Store;
        #[cfg(windows)]
        use windows_native_keyring_store::Store;
        #[cfg(target_os = "linux")]
        use zbus_secret_service_keyring_store::Store;
        #[cfg(any(target_os = "linux", target_os = "android", windows))]
        return Ok(SystemStore(Store::new().map_err(failed)?));
        #[cfg(not(any(target_os = "linux", target_os = "android", windows)))]
        return Err(Error::Secrets("this system's key store isn't connected yet".into()));
    }

    fn entry(&self, account: &str) -> Result<keyring_core::Entry> {
        keyring_core::Entry::new_in_store(&self.0, SERVICE, account).map_err(failed)
    }
}

fn failed(e: keyring_core::Error) -> Error {
    Error::Secrets(e.to_string())
}

/// Windows takes at most 2560 bytes at a time, and Microsoft's sign-in tokens
/// can be longer, so a secret is stored in as many pieces as it needs.
const PIECE: usize = 2400;

fn piece(account: &str, number: usize) -> String {
    if number == 0 { account.to_owned() } else { format!("{account}#{number}") }
}

impl SystemStore {
    fn get_piece(&self, name: &str) -> Result<Option<Vec<u8>>> {
        match self.entry(name)?.get_secret() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring_core::Error::NoEntry) => Ok(None),
            Err(e) => Err(failed(e)),
        }
    }
}

impl SecretStore for SystemStore {
    fn get(&self, account: &str) -> Result<Option<String>> {
        let Some(mut secret) = self.get_piece(account)? else { return Ok(None) };
        let mut last = secret.len();
        for number in 1.. {
            // Only a full piece can have another one after it.
            if last < PIECE {
                break;
            }
            let Some(more) = self.get_piece(&piece(account, number))? else { break };
            last = more.len();
            secret.extend(more);
        }
        String::from_utf8(secret).map(Some).map_err(|_| Error::Secrets("the stored password is damaged".into()))
    }

    fn set(&self, account: &str, secret: &str) -> Result<()> {
        // Nothing of a longer, older secret may be left behind.
        self.delete(account)?;
        let bytes = secret.as_bytes();
        let count = bytes.len() / PIECE + 1;
        for number in 0..count {
            let part = &bytes[number * PIECE..bytes.len().min((number + 1) * PIECE)];
            if number == 0 || !part.is_empty() {
                self.entry(&piece(account, number))?.set_secret(part).map_err(failed)?;
            }
        }
        Ok(())
    }

    fn delete(&self, account: &str) -> Result<()> {
        for number in 0.. {
            match self.entry(&piece(account, number))?.delete_credential() {
                Ok(()) => {}
                Err(keyring_core::Error::NoEntry) => break,
                Err(e) => return Err(failed(e)),
            }
        }
        Ok(())
    }
}

/// Forgets everything when the program ends. For tests.
#[derive(Default)]
pub struct MemoryStore(Mutex<HashMap<String, String>>);

impl MemoryStore {
    fn map(&self) -> std::sync::MutexGuard<'_, HashMap<String, String>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl SecretStore for MemoryStore {
    fn get(&self, account: &str) -> Result<Option<String>> {
        Ok(self.map().get(account).cloned())
    }

    fn set(&self, account: &str, secret: &str) -> Result<()> {
        self.map().insert(account.into(), secret.into());
        Ok(())
    }

    fn delete(&self, account: &str) -> Result<()> {
        self.map().remove(account);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Run in a session of its own, or it asks to unlock the person's key store.
    #[test]
    #[ignore = "uses the system's key store"]
    fn keeps_secrets_of_any_length() {
        let store = SystemStore::open().unwrap();
        let account = "denlomail-test@example.com";
        for length in [5, PIECE - 1, PIECE, PIECE + 1, 3 * PIECE, 7] {
            let secret: String = "p\u{e4}ss-w\"rd".chars().cycle().take(length).collect();
            store.set(account, &secret).unwrap();
            assert_eq!(store.get(account).unwrap().as_deref(), Some(secret.as_str()), "{length}");
        }
        store.delete(account).unwrap();
        for number in 0..4 {
            assert_eq!(store.get(&piece(account, number)).unwrap(), None);
        }
    }
}
