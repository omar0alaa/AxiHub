//! Which clipboard content its source marked as private, and which AxiHub wrote itself.
//!
//! Windows has registered clipboard formats for this, set by password managers (KeePass,
//! KeePassXC, 1Password, Bitwarden) and by Windows itself:
//!
//! - `ExcludeClipboardContentFromMonitorProcessing`: present means "monitors must ignore this".
//! - `CanIncludeInClipboardHistory`: a DWORD; 0 means "keep out of clipboard history".
//! - `CanUploadToCloudClipboard`: a DWORD; 0 means "do not sync to other devices". This one is
//!   exactly AxiHub's case.
//! - `Clipboard Viewer Ignore`: an older convention with the same meaning as the first.
//!
//! On Linux, KDE's convention (also used by KeePassXC) is the MIME type
//! `x-kde-passwordManagerHint` with the value `secret`.
//!
//! AxiHub marks what it writes with its own format, [`OWN_MARKER`].

pub const EXCLUDE_FROM_MONITORING: &str = "ExcludeClipboardContentFromMonitorProcessing";
pub const CAN_INCLUDE_IN_HISTORY: &str = "CanIncludeInClipboardHistory";
pub const CAN_UPLOAD_TO_CLOUD: &str = "CanUploadToCloudClipboard";
pub const VIEWER_IGNORE: &str = "Clipboard Viewer Ignore";
pub const KDE_PASSWORD_HINT: &str = "x-kde-passwordManagerHint";
/// Written next to every piece of content AxiHub puts on the clipboard.
pub const OWN_MARKER: &str = "AxiHub.AppliedContent";

/// Formats whose data the reader must fetch for [`classify`] (the others only need to be present).
pub const FLAG_FORMATS_WITH_DATA: [&str; 3] = [CAN_INCLUDE_IN_HISTORY, CAN_UPLOAD_TO_CLOUD, KDE_PASSWORD_HINT];

/// A format on the clipboard, with its data when it is one of [`FLAG_FORMATS_WITH_DATA`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormatFlag {
    pub name: String,
    pub data: Option<Vec<u8>>,
}

impl FormatFlag {
    pub fn present(name: &str) -> Self {
        Self { name: name.to_string(), data: None }
    }

    #[cfg(test)]
    pub fn with_data(name: &str, data: &[u8]) -> Self {
        Self { name: name.to_string(), data: Some(data.to_vec()) }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Classification {
    pub sensitive: bool,
    pub own: bool,
}

/// A DWORD flag set to zero. Missing or short data is not "zero": the flag is then not set.
fn dword_is_zero(data: Option<&Vec<u8>>) -> bool {
    match data {
        Some(d) if d.len() >= 4 => u32::from_le_bytes([d[0], d[1], d[2], d[3]]) == 0,
        _ => false,
    }
}

pub fn classify(formats: &[FormatFlag]) -> Classification {
    let mut c = Classification::default();
    for f in formats {
        match f.name.as_str() {
            EXCLUDE_FROM_MONITORING | VIEWER_IGNORE => c.sensitive = true,
            CAN_INCLUDE_IN_HISTORY | CAN_UPLOAD_TO_CLOUD if dword_is_zero(f.data.as_ref()) => c.sensitive = true,
            KDE_PASSWORD_HINT => {
                if f.data.as_deref().map(|d| String::from_utf8_lossy(d).trim().eq_ignore_ascii_case("secret")).unwrap_or(false) {
                    c.sensitive = true;
                }
            }
            OWN_MARKER => c.own = true,
            _ => {}
        }
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_content_is_not_sensitive() {
        let c = classify(&[FormatFlag::present("CF_UNICODETEXT"), FormatFlag::present("CF_LOCALE")]);
        assert_eq!(c, Classification { sensitive: false, own: false });
    }

    #[test]
    fn password_manager_formats_mark_content_sensitive() {
        assert!(classify(&[FormatFlag::present(EXCLUDE_FROM_MONITORING)]).sensitive);
        assert!(classify(&[FormatFlag::present(VIEWER_IGNORE)]).sensitive);
        assert!(classify(&[FormatFlag::with_data(CAN_INCLUDE_IN_HISTORY, &0u32.to_le_bytes())]).sensitive);
        assert!(classify(&[FormatFlag::with_data(CAN_UPLOAD_TO_CLOUD, &0u32.to_le_bytes())]).sensitive);
        assert!(classify(&[FormatFlag::with_data(KDE_PASSWORD_HINT, b"secret")]).sensitive);
    }

    #[test]
    fn flags_that_allow_history_do_not() {
        assert!(!classify(&[FormatFlag::with_data(CAN_INCLUDE_IN_HISTORY, &1u32.to_le_bytes())]).sensitive);
        assert!(!classify(&[FormatFlag::with_data(CAN_UPLOAD_TO_CLOUD, &1u32.to_le_bytes())]).sensitive);
        // Present without readable data: not treated as set.
        assert!(!classify(&[FormatFlag::present(CAN_UPLOAD_TO_CLOUD)]).sensitive);
        assert!(!classify(&[FormatFlag::with_data(CAN_UPLOAD_TO_CLOUD, &[0, 0])]).sensitive);
        assert!(!classify(&[FormatFlag::with_data(KDE_PASSWORD_HINT, b"public")]).sensitive);
    }

    #[test]
    fn recognises_its_own_writes() {
        let c = classify(&[FormatFlag::present("CF_UNICODETEXT"), FormatFlag::present(OWN_MARKER)]);
        assert!(c.own);
        assert!(!c.sensitive);
    }
}
