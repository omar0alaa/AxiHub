//! Where the device's secret key lives.
//!
//! iroh needs the raw 32-byte key in memory, so a hardware keystore cannot hold it. Instead each
//! platform protects the key at rest through a `SecretStore`:
//!
//! - Windows: `DpapiSecretStore` (built in, the default on Windows): the key is encrypted with
//!   DPAPI for the current user and stored as `secret_key.dpapi`.
//! - Android: the app implements `SecretStore` in Kotlin with an Android Keystore key and passes
//!   it to `AxiHub.start`.
//! - Linux: KWallet or the Secret Service, to be written in the desktop shell.
//! - `PlainFileSecretStore`: **the insecure fallback.** The key is stored unencrypted as
//!   `secret_key.hex`. It is the default on platforms without a built-in store (Linux, Android
//!   when the app passes nothing).

use std::path::{Path, PathBuf};

use iroh::SecretKey;

use crate::{
    error::{CoreError, Result},
    events::Events,
};

/// What a `SecretStore` reports when it fails. Unlike `CoreError` (a flat error, whose message
/// cannot cross from Kotlin into Rust) this carries its reason across the UniFFI boundary, so a
/// Kotlin store can throw, for example, `SecretStoreException.KeyLost("...")` and the core logs
/// and returns exactly that. The core turns it into `CoreError::Storage` with the same text.
///
/// Any other exception a Kotlin store throws arrives as `Failed` with the exception's text.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum SecretStoreError {
    /// The store cannot be used right now (for example the platform keystore is unavailable).
    /// Starting again later may work.
    #[error("the secret store is unavailable: {reason}")]
    Unavailable { reason: String },
    /// A key is stored but cannot be recovered (the wrapping key is gone, or the stored data is
    /// damaged). The device identity is lost; the core does not replace it by itself.
    #[error("the stored secret key cannot be recovered: {reason}")]
    KeyLost { reason: String },
    /// Reading or writing the store failed.
    #[error("the secret store failed: {reason}")]
    Failed { reason: String },
}

impl SecretStoreError {
    pub fn failed(reason: impl std::fmt::Display) -> Self {
        SecretStoreError::Failed { reason: reason.to_string() }
    }
}

impl From<SecretStoreError> for CoreError {
    fn from(e: SecretStoreError) -> Self {
        CoreError::Storage(e.to_string())
    }
}

impl From<std::io::Error> for SecretStoreError {
    fn from(e: std::io::Error) -> Self {
        SecretStoreError::failed(e)
    }
}

/// A Kotlin store that throws something other than `SecretStoreException`.
impl From<uniffi::UnexpectedUniFFICallbackError> for SecretStoreError {
    fn from(e: uniffi::UnexpectedUniFFICallbackError) -> Self {
        SecretStoreError::failed(e.reason)
    }
}

/// Keeps the 32-byte secret key. Implemented in Rust for each desktop platform and in Kotlin on
/// Android. Calls are rare (once at start, once on first run) and may block.
#[uniffi::export(foreign)]
pub trait SecretStore: Send + Sync {
    /// The stored key, or `None` if none was stored yet.
    fn load_secret_key(&self) -> Result<Option<Vec<u8>>, SecretStoreError>;
    /// Stores the key, replacing any previous one.
    fn store_secret_key(&self, key: Vec<u8>) -> Result<(), SecretStoreError>;
    /// Short description for the log, for example `"DPAPI (current user)"`.
    fn describe(&self) -> String;
}

/// **Insecure fallback.** Stores the key unencrypted in `<data_dir>/secret_key.hex`. Anyone who
/// can read the data directory can impersonate this device.
#[derive(Debug, Clone)]
pub struct PlainFileSecretStore {
    path: PathBuf,
}

impl PlainFileSecretStore {
    pub const FILE: &'static str = "secret_key.hex";

    pub fn new(data_dir: impl AsRef<Path>) -> Self {
        PlainFileSecretStore { path: data_dir.as_ref().join(Self::FILE) }
    }
}

impl SecretStore for PlainFileSecretStore {
    fn load_secret_key(&self) -> Result<Option<Vec<u8>>, SecretStoreError> {
        match std::fs::read_to_string(&self.path) {
            Ok(text) => {
                let bytes = data_encoding::HEXLOWER
                    .decode(text.trim().as_bytes())
                    .map_err(|e| SecretStoreError::KeyLost { reason: format!("{}: {e}", self.path.display()) })?;
                Ok(Some(bytes))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(SecretStoreError::failed(format!("{}: {e}", self.path.display()))),
        }
    }

    fn store_secret_key(&self, key: Vec<u8>) -> Result<(), SecretStoreError> {
        let tmp = self.path.with_extension("tmp");
        std::fs::write(&tmp, data_encoding::HEXLOWER.encode(&key))?;
        std::fs::rename(&tmp, &self.path)?;
        Ok(())
    }

    fn describe(&self) -> String {
        format!("plain file {} (INSECURE fallback)", self.path.display())
    }
}

/// Windows: the key encrypted with DPAPI for the current user, in `<data_dir>/secret_key.dpapi`.
/// Only this Windows user on this machine can decrypt it.
#[cfg(windows)]
#[derive(Debug, Clone)]
pub struct DpapiSecretStore {
    path: PathBuf,
}

#[cfg(windows)]
impl DpapiSecretStore {
    pub const FILE: &'static str = "secret_key.dpapi";

    pub fn new(data_dir: impl AsRef<Path>) -> Self {
        DpapiSecretStore { path: data_dir.as_ref().join(Self::FILE) }
    }
}

#[cfg(windows)]
impl SecretStore for DpapiSecretStore {
    fn load_secret_key(&self) -> Result<Option<Vec<u8>>, SecretStoreError> {
        match std::fs::read(&self.path) {
            Ok(blob) => Ok(Some(dpapi::unprotect(&blob).map_err(|reason| SecretStoreError::KeyLost { reason })?)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(SecretStoreError::failed(format!("{}: {e}", self.path.display()))),
        }
    }

    fn store_secret_key(&self, key: Vec<u8>) -> Result<(), SecretStoreError> {
        let blob = dpapi::protect(&key).map_err(SecretStoreError::failed)?;
        let tmp = self.path.with_extension("tmp");
        std::fs::write(&tmp, blob)?;
        std::fs::rename(&tmp, &self.path)?;
        Ok(())
    }

    fn describe(&self) -> String {
        format!("DPAPI, current user ({})", self.path.display())
    }
}

#[cfg(windows)]
mod dpapi {
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData},
    };

    /// Extra entropy so other programs using DPAPI for this user cannot decrypt the blob by
    /// accident (they still can on purpose: DPAPI protects against other users and machines).
    const ENTROPY: &[u8] = b"AxiHub device secret key v1";

    fn blob(data: &[u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 }
    }

    pub fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
        let input = blob(data);
        let entropy = blob(ENTROPY);
        let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
        // SAFETY: all pointers are valid for the duration of the call; the output buffer is
        // allocated by the system and freed with LocalFree below.
        let ok = unsafe {
            CryptProtectData(
                &input,
                std::ptr::null(),
                &entropy,
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        take(ok, out, "CryptProtectData")
    }

    pub fn unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
        let input = blob(data);
        let entropy = blob(ENTROPY);
        let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
        // SAFETY: as in `protect`.
        let ok = unsafe {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                &entropy,
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        take(ok, out, "CryptUnprotectData")
    }

    fn take(ok: i32, out: CRYPT_INTEGER_BLOB, what: &str) -> Result<Vec<u8>, String> {
        if ok == 0 || out.pbData.is_null() {
            return Err(format!("{what} failed: {}", std::io::Error::last_os_error()));
        }
        // SAFETY: on success the system returned `cbData` bytes at `pbData`.
        let bytes = unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec() };
        // SAFETY: the buffer was allocated by the system with LocalAlloc.
        unsafe { LocalFree(out.pbData as _) };
        Ok(bytes)
    }
}

/// The best built-in store for this platform: DPAPI on Windows, the plain file elsewhere.
pub fn default_secret_store(data_dir: &Path) -> std::sync::Arc<dyn SecretStore> {
    #[cfg(windows)]
    {
        std::sync::Arc::new(DpapiSecretStore::new(data_dir))
    }
    #[cfg(not(windows))]
    {
        std::sync::Arc::new(PlainFileSecretStore::new(data_dir))
    }
}

/// Spike S1/S2 data directories kept the key in plain text in `identity.json`.
#[derive(serde::Deserialize)]
pub(crate) struct LegacyIdentity {
    pub secret_key: String,
    pub name: String,
    #[allow(dead_code)]
    pub device_type: String,
}

pub(crate) const LEGACY_IDENTITY: &str = "identity.json";

/// Loads the key from `store`, importing it from older files once, or generates a new one.
///
/// Import order: the plain-file fallback (when `store` is something else), then a spike
/// `identity.json`. An imported plain-text copy is deleted once the store holds the key.
/// Returns the key and, if one was imported from a spike directory, that directory's name.
pub(crate) fn load_or_create_key(
    store: &dyn SecretStore,
    data_dir: &Path,
    ev: &Events,
) -> Result<(SecretKey, Option<String>)> {
    if let Some(bytes) = store.load_secret_key()? {
        return Ok((key_from_bytes(&bytes)?, None));
    }
    let plain = PlainFileSecretStore::new(data_dir);
    let plain_path = data_dir.join(PlainFileSecretStore::FILE);
    let legacy_path = data_dir.join(LEGACY_IDENTITY);

    let mut legacy_name = None;
    let (key, delete): (SecretKey, Option<PathBuf>) = if store.describe() != plain.describe()
        && let Some(bytes) = plain.load_secret_key()?
    {
        ev.info(format!("importing the secret key from {} into {}", plain_path.display(), store.describe()));
        (key_from_bytes(&bytes)?, Some(plain_path))
    } else if let Some(legacy) = crate::storage::read_json::<LegacyIdentity>(&legacy_path).map_err(CoreError::from)? {
        ev.info(format!("importing the identity of a spike data directory ({})", legacy_path.display()));
        let bytes = data_encoding::HEXLOWER
            .decode(legacy.secret_key.as_bytes())
            .map_err(|e| CoreError::storage(format!("identity.json: {e}")))?;
        legacy_name = Some(legacy.name);
        (key_from_bytes(&bytes)?, Some(legacy_path))
    } else {
        ev.info("first run: generated a new device key");
        (SecretKey::generate(), None)
    };
    store.store_secret_key(key.to_bytes().to_vec())?;
    // Check the store really holds it before deleting anything.
    let back = store.load_secret_key()?.ok_or_else(|| CoreError::storage("the secret store did not keep the key"))?;
    if back != key.to_bytes() {
        return Err(CoreError::storage("the secret store returned a different key"));
    }
    if let Some(path) = delete
        && let Err(e) = std::fs::remove_file(&path)
    {
        ev.warn(format!("could not delete the plain-text key in {}: {e}", path.display()));
    }
    Ok((key, legacy_name))
}

fn key_from_bytes(bytes: &[u8]) -> Result<SecretKey> {
    let arr: [u8; 32] = bytes.try_into().map_err(|_| CoreError::storage("the stored secret key is not 32 bytes"))?;
    Ok(SecretKey::from_bytes(&arr))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::LogLevel;

    #[test]
    fn plain_store_roundtrip_and_creation() {
        let dir = crate::storage::test_dir("secret");
        let ev = Events::new(LogLevel::Debug);
        let store = PlainFileSecretStore::new(&dir);
        let (k1, _) = load_or_create_key(&store, &dir, &ev).unwrap();
        let (k2, _) = load_or_create_key(&store, &dir, &ev).unwrap();
        assert_eq!(k1.to_bytes(), k2.to_bytes());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn imports_a_spike_identity_and_deletes_it() {
        let dir = crate::storage::test_dir("legacy");
        let key = SecretKey::generate();
        let legacy = serde_json::json!({
            "secret_key": data_encoding::HEXLOWER.encode(&key.to_bytes()),
            "name": "Old name",
            "device_type": "desktop",
        });
        std::fs::write(dir.join(LEGACY_IDENTITY), legacy.to_string()).unwrap();
        let ev = Events::new(LogLevel::Debug);
        let store = default_secret_store(&dir);
        let (k, name) = load_or_create_key(store.as_ref(), &dir, &ev).unwrap();
        assert_eq!(k.to_bytes(), key.to_bytes());
        assert_eq!(name.as_deref(), Some("Old name"));
        assert!(!dir.join(LEGACY_IDENTITY).exists());
        let (again, _) = load_or_create_key(store.as_ref(), &dir, &ev).unwrap();
        assert_eq!(again.to_bytes(), key.to_bytes());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A store that fails the way a Kotlin store throws `SecretStoreException.KeyLost`.
    struct LostStore;

    impl SecretStore for LostStore {
        fn load_secret_key(&self) -> Result<Option<Vec<u8>>, SecretStoreError> {
            Err(SecretStoreError::KeyLost { reason: "the Keystore key is gone".into() })
        }
        fn store_secret_key(&self, _key: Vec<u8>) -> Result<(), SecretStoreError> {
            unreachable!("a lost key must not be replaced")
        }
        fn describe(&self) -> String {
            "lost".into()
        }
    }

    #[test]
    fn a_typed_store_error_keeps_its_reason_and_stops_the_start() {
        let dir = crate::storage::test_dir("lost");
        let ev = Events::new(LogLevel::Debug);
        let err = load_or_create_key(&LostStore, &dir, &ev).unwrap_err();
        assert_eq!(
            err,
            CoreError::Storage("the stored secret key cannot be recovered: the Keystore key is gone".into())
        );
        let unexpected: SecretStoreError = uniffi::UnexpectedUniFFICallbackError::new("IllegalStateException: boom").into();
        assert_eq!(unexpected, SecretStoreError::Failed { reason: "IllegalStateException: boom".into() });
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(windows)]
    #[test]
    fn dpapi_roundtrip() {
        let dir = crate::storage::test_dir("dpapi");
        let store = DpapiSecretStore::new(&dir);
        assert_eq!(store.load_secret_key().unwrap(), None);
        store.store_secret_key(vec![7u8; 32]).unwrap();
        let raw = std::fs::read(dir.join(DpapiSecretStore::FILE)).unwrap();
        assert!(!raw.windows(32).any(|w| w == [7u8; 32]), "the key must not be stored in clear");
        assert_eq!(store.load_secret_key().unwrap(), Some(vec![7u8; 32]));
        let _ = std::fs::remove_dir_all(dir);
    }
}
