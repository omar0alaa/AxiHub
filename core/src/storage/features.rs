//! `features.json`: the phase 2 and 3 settings (clipboard, notifications, files, SMS).

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::types::{
    ClipboardSettings, ClipboardSettingsPatch, FileSettings, FileSettingsPatch, NotificationSettings,
    NotificationSettingsPatch, SharedFolder, SmsSettings, SmsSettingsPatch, StorageSettings, StorageSettingsPatch,
};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct FeaturesFile {
    #[serde(default)]
    clipboard: ClipboardFile,
    #[serde(default)]
    notifications: NotificationsFile,
    #[serde(default)]
    files: FilesFile,
    #[serde(default)]
    sms: SmsFile,
    #[serde(default)]
    storage: StorageFile,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct StorageFile {
    /// `None`: the default (the receive folder).
    #[serde(default)]
    shared_folders: Option<Vec<SharedFolder>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SmsFile {
    #[serde(default = "yes")]
    show_from_others: bool,
    #[serde(default)]
    keep_days: u32,
}

impl Default for SmsFile {
    fn default() -> Self {
        let d = SmsSettings::default();
        SmsFile { show_from_others: d.show_from_others, keep_days: d.keep_days }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ClipboardFile {
    #[serde(default = "yes")]
    auto_send: bool,
    #[serde(default = "yes")]
    auto_apply: bool,
    #[serde(default = "default_max_image")]
    max_image_bytes: u64,
}

impl Default for ClipboardFile {
    fn default() -> Self {
        let d = ClipboardSettings::default();
        ClipboardFile { auto_send: d.auto_send, auto_apply: d.auto_apply, max_image_bytes: d.max_image_bytes }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct NotificationsFile {
    #[serde(default = "yes")]
    show_from_others: bool,
    #[serde(default = "default_days")]
    history_days: u32,
    #[serde(default)]
    silent_devices: Vec<String>,
    #[serde(default = "yes")]
    allow_remote_app_modes: bool,
}

impl Default for NotificationsFile {
    fn default() -> Self {
        let d = NotificationSettings::default();
        NotificationsFile {
            show_from_others: d.show_from_others,
            history_days: d.history_days,
            silent_devices: vec![],
            allow_remote_app_modes: d.allow_remote_app_modes,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct FilesFile {
    /// `None`: the platform default, resolved when read.
    #[serde(default)]
    receive_dir: Option<String>,
    #[serde(default = "yes")]
    auto_accept: bool,
    #[serde(default)]
    open_links: bool,
}

impl Default for FilesFile {
    fn default() -> Self {
        FilesFile { receive_dir: None, auto_accept: true, open_links: false }
    }
}

fn yes() -> bool {
    true
}
fn default_max_image() -> u64 {
    ClipboardSettings::default().max_image_bytes
}
fn default_days() -> u32 {
    NotificationSettings::default().history_days
}

pub const MAX_HISTORY_DAYS: u32 = 3650;
/// `SmsSettings.keep_days` above this is refused (0 means keep everything).
pub const MAX_SMS_KEEP_DAYS: u32 = 36500;
/// At most this many folders are shared by the built-in storage provider.
pub const MAX_SHARED_FOLDERS: usize = 32;
/// Images and long text above this are never sent, whatever the setting says.
pub const MAX_CLIPBOARD_BYTES: u64 = 64 * 1024 * 1024;

pub(crate) struct FeatureStore {
    path: PathBuf,
    file: FeaturesFile,
    default_receive_dir: PathBuf,
}

impl FeatureStore {
    pub fn load(dir: &Path, default_receive_dir: PathBuf) -> Result<Self> {
        let path = dir.join("features.json");
        let file = super::read_json::<FeaturesFile>(&path)?.unwrap_or_default();
        Ok(FeatureStore { path, file, default_receive_dir })
    }

    pub fn clipboard(&self) -> ClipboardSettings {
        let c = &self.file.clipboard;
        ClipboardSettings { auto_send: c.auto_send, auto_apply: c.auto_apply, max_image_bytes: c.max_image_bytes }
    }

    pub fn update_clipboard(&mut self, p: &ClipboardSettingsPatch) -> Result<ClipboardSettings, String> {
        if let Some(m) = p.max_image_bytes
            && (m == 0 || m > MAX_CLIPBOARD_BYTES)
        {
            return Err(format!("max_image_bytes must be between 1 and {MAX_CLIPBOARD_BYTES}"));
        }
        let c = &mut self.file.clipboard;
        if let Some(v) = p.auto_send {
            c.auto_send = v;
        }
        if let Some(v) = p.auto_apply {
            c.auto_apply = v;
        }
        if let Some(v) = p.max_image_bytes {
            c.max_image_bytes = v;
        }
        self.save().map_err(|e| format!("{e:#}"))?;
        Ok(self.clipboard())
    }

    pub fn notifications(&self) -> NotificationSettings {
        let n = &self.file.notifications;
        NotificationSettings {
            show_from_others: n.show_from_others,
            history_days: n.history_days.clamp(1, MAX_HISTORY_DAYS),
            silent_devices: n.silent_devices.clone(),
            allow_remote_app_modes: n.allow_remote_app_modes,
        }
    }

    pub fn update_notifications(&mut self, p: &NotificationSettingsPatch) -> Result<NotificationSettings, String> {
        if let Some(d) = p.history_days
            && !(1..=MAX_HISTORY_DAYS).contains(&d)
        {
            return Err(format!("history_days must be between 1 and {MAX_HISTORY_DAYS}"));
        }
        if let Some(list) = &p.silent_devices
            && let Some(bad) = list.iter().find(|d| !super::trust::is_device_id(d))
        {
            return Err(format!("not a device ID: {bad}"));
        }
        let n = &mut self.file.notifications;
        if let Some(list) = &p.silent_devices {
            let mut list = list.clone();
            list.sort();
            list.dedup();
            n.silent_devices = list;
        }
        if let Some(v) = p.show_from_others {
            n.show_from_others = v;
        }
        if let Some(v) = p.history_days {
            n.history_days = v;
        }
        if let Some(v) = p.allow_remote_app_modes {
            n.allow_remote_app_modes = v;
        }
        self.save().map_err(|e| format!("{e:#}"))?;
        Ok(self.notifications())
    }

    pub fn sms(&self) -> SmsSettings {
        let s = &self.file.sms;
        SmsSettings { show_from_others: s.show_from_others, keep_days: s.keep_days.min(MAX_SMS_KEEP_DAYS) }
    }

    pub fn update_sms(&mut self, p: &SmsSettingsPatch) -> Result<SmsSettings, String> {
        if let Some(d) = p.keep_days
            && d > MAX_SMS_KEEP_DAYS
        {
            return Err(format!("keep_days must be between 0 (keep everything) and {MAX_SMS_KEEP_DAYS}"));
        }
        if let Some(v) = p.show_from_others {
            self.file.sms.show_from_others = v;
        }
        if let Some(v) = p.keep_days {
            self.file.sms.keep_days = v;
        }
        self.save().map_err(|e| format!("{e:#}"))?;
        Ok(self.sms())
    }

    pub fn files(&self) -> FileSettings {
        let f = &self.file.files;
        FileSettings {
            receive_dir: f.receive_dir.clone().unwrap_or_else(|| self.default_receive_dir.display().to_string()),
            auto_accept: f.auto_accept,
            open_links: f.open_links,
        }
    }

    pub fn update_files(&mut self, p: &FileSettingsPatch) -> Result<FileSettings, String> {
        if let Some(d) = &p.receive_dir {
            let d = d.trim();
            if d.is_empty() {
                self.file.files.receive_dir = None;
            } else if !Path::new(d).is_absolute() {
                return Err("receive_dir must be an absolute path".into());
            } else {
                self.file.files.receive_dir = Some(d.to_string());
            }
        }
        if let Some(v) = p.auto_accept {
            self.file.files.auto_accept = v;
        }
        if let Some(v) = p.open_links {
            self.file.files.open_links = v;
        }
        self.save().map_err(|e| format!("{e:#}"))?;
        Ok(self.files())
    }

    /// The shared folders: the stored list, or by default the receive folder (writable).
    pub fn storage(&self) -> StorageSettings {
        let shared_folders = match &self.file.storage.shared_folders {
            Some(list) => list.clone(),
            None => vec![SharedFolder {
                id: "received".into(),
                name: "Received files".into(),
                path: self.files().receive_dir,
                writable: true,
            }],
        };
        StorageSettings { shared_folders }
    }

    pub fn update_storage(&mut self, p: &StorageSettingsPatch) -> Result<StorageSettings, String> {
        if let Some(list) = &p.shared_folders {
            if list.len() > MAX_SHARED_FOLDERS {
                return Err(format!("at most {MAX_SHARED_FOLDERS} shared folders"));
            }
            let mut ids = std::collections::HashSet::new();
            for f in list {
                let id_ok = !f.id.is_empty() && f.id.len() <= 64 && f.id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
                if !id_ok || !ids.insert(f.id.clone()) {
                    return Err(format!("bad or repeated folder id '{}' (1 to 64 of A-Z, a-z, 0-9, - and _)", f.id));
                }
                if f.name.trim().is_empty() || f.name.len() > 200 {
                    return Err("a folder name must be 1 to 200 bytes".into());
                }
                if !Path::new(&f.path).is_absolute() {
                    return Err(format!("'{}' is not an absolute path", f.path));
                }
            }
            self.file.storage.shared_folders = Some(list.clone());
        }
        self.save().map_err(|e| format!("{e:#}"))?;
        Ok(self.storage())
    }

    fn save(&self) -> Result<()> {
        super::write_json(&self.path, &self.file)
    }
}

/// The shell's default (`HubConfig.default_receive_dir`) when it gave an absolute path; else
/// `Downloads/AxiHub` on desktops (`XDG_DOWNLOAD_DIR` when set on Linux), `<data_dir>/received`
/// on Android, where received files go through the shell's `TransferWriter`.
pub fn default_receive_dir(data_dir: &Path, from_shell: &str) -> PathBuf {
    let from_shell = from_shell.trim();
    if !from_shell.is_empty() && Path::new(from_shell).is_absolute() {
        return PathBuf::from(from_shell);
    }
    if cfg!(target_os = "android") {
        return data_dir.join("received");
    }
    if let Ok(x) = std::env::var("XDG_DOWNLOAD_DIR")
        && Path::new(&x).is_absolute()
    {
        return PathBuf::from(x).join("AxiHub");
    }
    let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME"));
    match home {
        Ok(h) if !h.trim().is_empty() => PathBuf::from(h).join("Downloads").join("AxiHub"),
        _ => data_dir.join("received"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_patches_and_persistence() {
        let dir = crate::storage::test_dir("features");
        let mut s = FeatureStore::load(&dir, dir.join("rx")).unwrap();
        assert_eq!(s.clipboard(), ClipboardSettings::default());
        assert_eq!(s.notifications().history_days, 30);
        assert!(s.files().auto_accept);
        assert_eq!(s.files().receive_dir, dir.join("rx").display().to_string());
        assert!(s.update_notifications(&NotificationSettingsPatch { history_days: Some(0), ..Default::default() }).is_err());
        s.update_notifications(&NotificationSettingsPatch { history_days: Some(7), ..Default::default() }).unwrap();
        s.update_clipboard(&ClipboardSettingsPatch { auto_apply: Some(false), ..Default::default() }).unwrap();
        assert!(s.update_files(&FileSettingsPatch { receive_dir: Some("relative/dir".into()), ..Default::default() }).is_err());
        let abs = dir.join("elsewhere").display().to_string();
        s.update_files(&FileSettingsPatch { receive_dir: Some(abs.clone()), auto_accept: Some(false), open_links: Some(true) })
            .unwrap();
        assert!(s.update_notifications(&NotificationSettingsPatch { silent_devices: Some(vec!["x".into()]), ..Default::default() }).is_err());
        let dev = "ab".repeat(32);
        s.update_notifications(&NotificationSettingsPatch { silent_devices: Some(vec![dev.clone(), dev.clone()]), ..Default::default() })
            .unwrap();
        let s2 = FeatureStore::load(&dir, dir.join("rx")).unwrap();
        assert_eq!(s2.notifications().history_days, 7);
        assert!(!s2.clipboard().auto_apply);
        assert_eq!(s2.files(), FileSettings { receive_dir: abs, auto_accept: false, open_links: true });
        assert_eq!(s2.notifications().silent_devices, vec![dev]);
        assert!(s2.notifications().allow_remote_app_modes, "default true");
        let mut s3 = s2;
        assert_eq!(s3.sms(), SmsSettings::default());
        assert!(s3.update_sms(&SmsSettingsPatch { keep_days: Some(MAX_SMS_KEEP_DAYS + 1), ..Default::default() }).is_err());
        s3.update_sms(&SmsSettingsPatch { keep_days: Some(90), show_from_others: Some(false) }).unwrap();
        s3.update_notifications(&NotificationSettingsPatch { allow_remote_app_modes: Some(false), ..Default::default() }).unwrap();
        let s4 = FeatureStore::load(&dir, dir.join("rx")).unwrap();
        assert_eq!(s4.sms(), SmsSettings { show_from_others: false, keep_days: 90 });
        assert!(!s4.notifications().allow_remote_app_modes);
        // A features.json written by an older core (no sms section, no new field) reads with defaults.
        std::fs::write(dir.join("features.json"), r#"{"notifications":{"show_from_others":true,"history_days":5}}"#).unwrap();
        let old = FeatureStore::load(&dir, dir.join("rx")).unwrap();
        assert!(old.notifications().allow_remote_app_modes);
        assert_eq!(old.sms(), SmsSettings::default());
        assert_eq!(default_receive_dir(&dir, &dir.join("shell").display().to_string()), dir.join("shell"));
        assert_ne!(default_receive_dir(&dir, "relative"), PathBuf::from("relative"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
