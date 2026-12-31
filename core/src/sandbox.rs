//! What is different inside a Snap or Flatpak. Such a package sees only its own
//! part of the system and asks the desktop's portal for the rest.

use std::path::PathBuf;

pub fn inside() -> bool {
    // A terminal of another Snap hands its own name on, so the name counts.
    cfg!(target_os = "linux")
        && (std::env::var_os("SNAP_NAME").is_some_and(|name| name == "denlo-mail")
            || std::path::Path::new("/.flatpak-info").exists())
}

/// The person's own home folder. A Snap has another one for itself.
pub fn home() -> Option<PathBuf> {
    std::env::var_os("SNAP_REAL_HOME").filter(|_| inside()).map(PathBuf::from).or_else(dirs::home_dir)
}

pub fn downloads() -> Option<PathBuf> {
    if inside() { home().map(|home| home.join("Downloads")) } else { dirs::download_dir().or_else(dirs::home_dir) }
}

#[cfg(target_os = "linux")]
pub use portal::{PortalStore, open};

#[cfg(target_os = "linux")]
mod portal {
    use crate::error::{Error, Result};
    use crate::secrets::SecretStore;
    use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
    use sha2::{Digest, Sha256};
    use std::collections::{BTreeMap, HashMap};
    use std::fs::{File, OpenOptions};
    use std::io::{ErrorKind, Read, Write};
    use std::os::fd::OwnedFd;
    use std::os::unix::fs::OpenOptionsExt;
    use std::path::{Path, PathBuf};
    use std::sync::{Mutex, OnceLock, mpsc};
    use std::time::Duration;
    use zbus::{Fd, OwnedObjectPath, Variant};

    /// Kept open, because the portal drops a request when the one who asked is gone.
    fn connection() -> zbus::Result<&'static zbus::Connection> {
        static CONNECTION: OnceLock<zbus::Connection> = OnceLock::new();
        if let Some(connection) = CONNECTION.get() {
            return Ok(connection);
        }
        let new = zbus::block_on(zbus::Connection::session())?;
        Ok(CONNECTION.get_or_init(|| new))
    }

    fn ask<B>(interface: &str, method: &str, body: &B) -> zbus::Result<()>
    where
        B: serde::Serialize + zbus::DynamicType,
    {
        let portal = Some("org.freedesktop.portal.Desktop");
        let path = "/org/freedesktop/portal/desktop";
        let mut tries = 0;
        loop {
            match zbus::block_on(connection()?.call_method(portal, path, Some(interface), method, body)) {
                Ok(answer) => return answer.body().deserialize::<OwnedObjectPath>().map(|_| ()),
                // Asking wakes the portal, which needs a moment to know its parts.
                Err(e) if tries < 25 && e.to_string().contains("UnknownMethod") => {
                    tries += 1;
                    std::thread::sleep(Duration::from_millis(200));
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// Opens an address or a file with the program the person chose for it.
    pub fn open(address: &str) -> bool {
        let interface = "org.freedesktop.portal.OpenURI";
        let options = HashMap::<&str, Variant>::new();
        match File::open(address) {
            Ok(file) => ask(interface, "OpenFile", &("", Fd::from(OwnedFd::from(file)), options)).is_ok(),
            Err(_) => ask(interface, "OpenURI", &("", address, options)).is_ok(),
        }
    }

    /// Passwords in a file that only a key from the desktop's own key store
    /// opens. The desktop keeps one such key for each package.
    pub struct PortalStore {
        file: PathBuf,
        key: Mutex<Option<LessSafeKey>>,
    }

    const ABOUT: &[u8] = b"denlo mail secrets 1";

    fn failed(e: impl std::fmt::Display) -> Error {
        Error::Secrets(e.to_string())
    }

    fn key_from(secret: &[u8]) -> Result<LessSafeKey> {
        if secret.len() < 32 {
            return Err(failed("the desktop gave out no key. Is its password store unlocked?"));
        }
        UnboundKey::new(&AES_256_GCM, &Sha256::digest(secret)).map(LessSafeKey::new).map_err(failed)
    }

    fn desktop_key() -> Result<LessSafeKey> {
        let (mut from, to) = std::io::pipe()?;
        let options = HashMap::<&str, Variant>::new();
        ask("org.freedesktop.portal.Secret", "RetrieveSecret", &(Fd::from(OwnedFd::from(to)), options))
            .map_err(failed)?;
        // It may first ask the person to unlock the key store.
        let (tell, told) = mpsc::channel();
        std::thread::spawn(move || {
            let mut secret = Vec::new();
            let read = from.read_to_end(&mut secret);
            tell.send(read.map(|_| secret)).ok();
        });
        let secret = told.recv_timeout(Duration::from_secs(120)).map_err(|_| failed("the desktop didn't answer"))??;
        key_from(&secret)
    }

    impl PortalStore {
        pub fn new(folder: &Path) -> Self {
            PortalStore { file: folder.join("secrets"), key: Mutex::new(None) }
        }

        /// Reads all secrets, changes them if asked to, and gives back one.
        fn with<T>(&self, act: impl FnOnce(&mut BTreeMap<String, String>) -> (bool, T)) -> Result<T> {
            let mut key = self.key.lock().unwrap_or_else(|e| e.into_inner());
            if key.is_none() {
                *key = Some(desktop_key()?);
            }
            let key = key.as_ref().expect("it was just set");
            let mut all = match std::fs::read(&self.file) {
                Ok(content) => unlock(key, content)?,
                Err(e) if e.kind() == ErrorKind::NotFound => BTreeMap::new(),
                Err(e) => return Err(e.into()),
            };
            let (changed, result) = act(&mut all);
            if changed {
                let new = self.file.with_extension("new");
                let mut file = OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&new)?;
                file.write_all(&lock(key, &all)?)?;
                file.sync_all()?;
                std::fs::rename(&new, &self.file)?;
            }
            Ok(result)
        }
    }

    fn lock(key: &LessSafeKey, all: &BTreeMap<String, String>) -> Result<Vec<u8>> {
        let mut nonce = [0; NONCE_LEN];
        getrandom::fill(&mut nonce).map_err(failed)?;
        let mut content = serde_json::to_vec(all)?;
        key.seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(ABOUT), &mut content)
            .map_err(failed)?;
        Ok([&nonce, content.as_slice()].concat())
    }

    fn unlock(key: &LessSafeKey, mut content: Vec<u8>) -> Result<BTreeMap<String, String>> {
        let damaged = || failed("the stored passwords can't be read with the desktop's key");
        let nonce = content.first_chunk::<NONCE_LEN>().copied().ok_or_else(damaged)?;
        let open = key
            .open_in_place(Nonce::assume_unique_for_key(nonce), Aad::from(ABOUT), &mut content[NONCE_LEN..])
            .map_err(|_| damaged())?;
        Ok(serde_json::from_slice(open)?)
    }

    impl SecretStore for PortalStore {
        fn get(&self, account: &str) -> Result<Option<String>> {
            self.with(|all| (false, all.get(account).cloned()))
        }

        fn set(&self, account: &str, secret: &str) -> Result<()> {
            self.with(|all| (all.insert(account.into(), secret.into()).as_deref() != Some(secret), ()))
        }

        fn delete(&self, account: &str) -> Result<()> {
            self.with(|all| (all.remove(account).is_some(), ()))
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn store(folder: &Path, secret: &[u8]) -> PortalStore {
            let store = PortalStore::new(folder);
            *store.key.lock().unwrap() = Some(key_from(secret).unwrap());
            store
        }

        #[test]
        fn keeps_secrets_that_only_the_same_key_opens() {
            let folder = std::env::temp_dir().join(format!("denlomail-portal-{}", std::process::id()));
            std::fs::create_dir_all(&folder).unwrap();
            let first = store(&folder, &[7; 64]);
            assert_eq!(first.get("a@example.com").unwrap(), None);
            first.set("a@example.com", "p\u{e4}ss").unwrap();
            first.set("b@example.com", &"x".repeat(5000)).unwrap();
            assert_eq!(store(&folder, &[7; 64]).get("a@example.com").unwrap().as_deref(), Some("p\u{e4}ss"));
            let content = std::fs::read(folder.join("secrets")).unwrap();
            assert!(!content.windows(7).any(|part| part == b"example"), "the file shows an address");

            assert!(store(&folder, &[8; 64]).get("a@example.com").is_err());
            first.delete("a@example.com").unwrap();
            assert_eq!(first.get("a@example.com").unwrap(), None);
            assert_eq!(first.get("b@example.com").unwrap().map(|s| s.len()), Some(5000));

            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(folder.join("secrets")).unwrap().permissions().mode() & 0o777, 0o600);
            std::fs::remove_dir_all(&folder).unwrap();
            assert!(key_from(b"short").is_err());
        }

        /// Asks the desktop of the person running it for a key.
        #[test]
        #[ignore = "uses the desktop's key store"]
        fn the_desktop_gives_the_same_key_again() {
            let folder = std::env::temp_dir().join(format!("denlomail-desktop-{}", std::process::id()));
            std::fs::create_dir_all(&folder).unwrap();
            PortalStore::new(&folder).set("a@example.com", "secret").unwrap();
            assert_eq!(PortalStore::new(&folder).get("a@example.com").unwrap().as_deref(), Some("secret"));
            std::fs::remove_dir_all(&folder).unwrap();
        }
    }
}
