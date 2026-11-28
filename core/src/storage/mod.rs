//! What the core keeps in its data directory.
//!
//! | File | Content |
//! |---|---|
//! | `secret_key.dpapi` / `secret_key.hex` | The secret key, through a `SecretStore` |
//! | `settings.json` | `Settings` plus the last UDP port |
//! | `paired.json` | The trust list: paired devices, their last hello, disabled capabilities |
//! | `features.json` | Phase 2 and 3 settings: clipboard, notifications, files, SMS, shared folders |
//! | `history.db` | Notification, SMS and call history and the activity record (SQLite, bodies encrypted; see `history`) |
//! | `icons/` | Notification icons by content hash |
//! | `art/` | Media pictures by content hash (the newest 64) |
//! | `thumbs/` | Thumbnails of other devices' files (at most 200 MiB) |
//! | `open/` | Quick-look copies of other devices' files; emptied at start |
//! | `clipboard/` | The last few clipboard images and long texts, by content hash |
//! | `logs/` | Files written by `export_logs` |
//!
//! Data directories from spike S2 (`identity.json`, `trusted.json`) are imported once.

pub mod features;
pub mod secret_store;
pub mod settings;
pub mod trust;

use std::path::Path;

use anyhow::{Context, Result};
use serde::{Serialize, de::DeserializeOwned};

/// Writes JSON atomically: to a temporary file, then renamed over the target.
pub(crate) fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(value)?).with_context(|| format!("writing {}", tmp.display()))?;
    std::fs::rename(&tmp, path).with_context(|| format!("replacing {}", path.display()))?;
    Ok(())
}

/// Reads JSON, or `None` if the file does not exist.
pub(crate) fn read_json<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes).with_context(|| format!("parsing {}", path.display()))?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
    }
}

#[cfg(test)]
pub(crate) fn test_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("axihub-unit-{tag}-{}", rand::random::<u64>()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
