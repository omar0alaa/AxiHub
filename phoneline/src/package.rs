//! The identity package ("package with external location", also called a sparse package)
//! that gives `axihub-phoneline-host.exe` and `axihub-phoneline.exe` the package identity the
//! phone-line API needs, without changing how AxiHub is installed.
//!
//! The package holds only a manifest and three logos. Registering it names a folder (the
//! external location); an exe in that folder whose embedded application manifest carries a
//! matching `msix` element runs with the package's identity. See `package/` for the manifest,
//! the scripts that build, sign and register it, and README.md for why this design.
//!
//! [`status`] only reads. [`register`] and [`unregister`] change the user's package registrations
//! and are meant to run when the user turns calls on or off, never on their own.

use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// `Identity/@Name` in `package/AppxManifest.xml`.
pub const PACKAGE_NAME: &str = "AxiHub.PhoneLine";
/// `Application/@Id` of the helper the desktop app starts.
pub const HOST_APP_ID: &str = "PhoneLineHost";
/// `Application/@Id` of the command-line tool.
pub const CLI_APP_ID: &str = "PhoneLineCli";
/// The helper's file name, next to which the package's external location points.
pub const HOST_EXE: &str = "axihub-phoneline-host.exe";
pub const CLI_EXE: &str = "axihub-phoneline.exe";

/// One registration of the identity package for the current user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegisteredPackage {
    pub full_name: String,
    pub family_name: String,
    pub version: String,
    pub publisher: String,
    /// Where the package's own files (manifest, logos) are.
    pub installed_path: Option<String>,
    /// The folder whose exes get the identity.
    pub external_path: Option<String>,
    /// Registered from loose files with Developer Mode.
    pub development_mode: Option<bool>,
    /// `none`, `developer`, `enterprise`, `store` or `system`.
    pub signature: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageStatus {
    pub package_name: String,
    pub registrations: Vec<RegisteredPackage>,
    /// The folder this program runs from.
    pub this_exe_dir: Option<String>,
    /// Whether this program sits in a registered package's external location.
    pub this_exe_in_external_location: bool,
}

impl PackageStatus {
    /// What a person should do next, in words.
    pub fn advice(&self, has_identity: bool) -> String {
        if has_identity {
            return "This program runs with package identity.".to_string();
        }
        match self.registrations.first() {
            None => format!(
                "The {PACKAGE_NAME} package is not registered for this user. Build it with phoneline\\package\\build-package.ps1, then register it once: with Developer Mode on, phoneline\\package\\register-dev.ps1; otherwise a signed package with register.ps1 (see phoneline/README.md, \"One-time setup\")."
            ),
            Some(r) if !self.this_exe_in_external_location => format!(
                "The {PACKAGE_NAME} package is registered (version {}), but this program is not in its folder. Run the copy in {} instead.",
                r.version,
                r.external_path.as_deref().unwrap_or("the package's external location")
            ),
            Some(_) => "The package is registered and this program is in its folder, but Windows did not give it identity. The program's embedded manifest probably does not match the package (publisher, package name or application id differ), or it was not embedded: rebuild with phoneline\\package\\build-package.ps1.".to_string(),
        }
    }
}

fn same_dir(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| p.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase();
    norm(a) == norm(b)
}

fn this_exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf))
}

/// Find the identity package's registrations for the current user. Read-only.
pub fn status() -> Result<PackageStatus> {
    let registrations = imp::find()?;
    let dir = this_exe_dir();
    let inside = dir.as_ref().is_some_and(|d| {
        registrations.iter().any(|r| r.external_path.as_deref().is_some_and(|e| same_dir(Path::new(e), d)))
    });
    Ok(PackageStatus {
        package_name: PACKAGE_NAME.to_string(),
        registrations,
        this_exe_dir: dir.map(|d| d.display().to_string()),
        this_exe_in_external_location: inside,
    })
}

/// Register a signed identity package for the current user, pointing it at `external_dir`
/// (the folder with `axihub-phoneline-host.exe`). The signing certificate must be trusted on
/// this computer. Changes system state: call only when the user turns calls on.
pub fn register(msix: &Path, external_dir: &Path) -> Result<()> {
    if !msix.is_absolute() || !external_dir.is_absolute() {
        // Windows rejects relative paths here with "Invalid URI" (seen in spike S5).
        return Err(Error::InvalidArgument("The package path and the external location must be absolute paths.".into()));
    }
    if !msix.is_file() {
        return Err(Error::Package(format!("The identity package {} does not exist.", msix.display())));
    }
    if !external_dir.join(HOST_EXE).is_file() {
        return Err(Error::Package(format!("{} does not contain {HOST_EXE}; the external location must be the folder AxiHub's calls helper is in.", external_dir.display())));
    }
    imp::register(msix, external_dir)
}

/// Remove every registration of the identity package for the current user. This also drops
/// any phone's hands-free registration held by the package. Changes system state.
pub fn unregister() -> Result<usize> {
    imp::unregister()
}

/// Turn a deployment error code into advice. The codes are the ones Microsoft documents for
/// identity packages, plus the spike's own observations.
pub fn deployment_hint(code: u32) -> Option<&'static str> {
    Some(match code {
        0x800B0109 => "The package's signing certificate is not trusted on this computer (CERT_E_UNTRUSTEDROOT). Import the public certificate (.cer) into Trusted People for this user, or sign with a publicly trusted certificate.",
        0x800B010A => "The certificate chain could not be built (CERT_E_CHAINING). Import the public certificate into Trusted People, not Personal.",
        0x80073CF9 => "This exact package version is already registered. Remove it first, or build the package with a higher version.",
        0x80073CF6 => "The package manifest is invalid. Validate it with makeappx (build-package.ps1 does).",
        0x80073D2D => "The package is unsigned but its publisher is not in the unsigned namespace. For a Developer Mode registration use a plain publisher (build-package.ps1 -Dev).",
        0x80073CFF => "This computer does not allow installing this package. A loose (unsigned) registration needs Developer Mode; a signed package needs a trusted certificate.",
        0x80073D54 => "The program's embedded manifest does not match the package (publisher, package name or application id).",
        _ => return None,
    })
}

#[cfg(windows)]
mod imp {
    use super::*;
    use windows::ApplicationModel::{Package, PackageSignatureKind};
    use windows::Foundation::Uri;
    use windows::Management::Deployment::{AddPackageOptions, PackageManager};
    use windows::core::HSTRING;

    fn describe(p: &Package) -> Option<RegisteredPackage> {
        let id = p.Id().ok()?;
        let v = id.Version().ok()?;
        Some(RegisteredPackage {
            full_name: id.FullName().ok()?.to_string(),
            family_name: id.FamilyName().map(|s| s.to_string()).unwrap_or_default(),
            version: format!("{}.{}.{}.{}", v.Major, v.Minor, v.Build, v.Revision),
            publisher: id.Publisher().map(|s| s.to_string()).unwrap_or_default(),
            installed_path: p.InstalledPath().ok().map(|s| s.to_string()).filter(|s| !s.is_empty()),
            external_path: p.EffectiveExternalPath().ok().map(|s| s.to_string()).filter(|s| !s.is_empty()),
            development_mode: p.IsDevelopmentMode().ok(),
            signature: p.SignatureKind().ok().map(|k| {
                match k {
                    PackageSignatureKind::None => "none",
                    PackageSignatureKind::Developer => "developer",
                    PackageSignatureKind::Enterprise => "enterprise",
                    PackageSignatureKind::Store => "store",
                    PackageSignatureKind::System => "system",
                    _ => "unknown",
                }
                .to_string()
            }),
        })
    }

    pub fn find() -> Result<Vec<RegisteredPackage>> {
        let pm = PackageManager::new().map_err(|e| Error::Platform(format!("Could not open the package manager: {}", crate::win::hr_text(&e))))?;
        // An empty security id means the current user; this needs no elevation.
        let all = pm
            .FindPackagesByUserSecurityId(&HSTRING::new())
            .map_err(|e| Error::Platform(format!("Could not list this user's packages: {}", crate::win::hr_text(&e))))?;
        let mut out = Vec::new();
        for p in all {
            let is_ours = p.Id().and_then(|i| i.Name()).map(|n| n.to_string().eq_ignore_ascii_case(PACKAGE_NAME)).unwrap_or(false);
            if is_ours && let Some(r) = describe(&p) {
                out.push(r);
            }
        }
        Ok(out)
    }

    fn file_uri(p: &Path) -> Result<Uri> {
        // Uri wants file:///C:/... with forward slashes.
        let s = format!("file:///{}", p.display().to_string().replace('\\', "/"));
        Uri::CreateUri(&HSTRING::from(s)).map_err(|e| Error::InvalidArgument(format!("{} is not a usable path: {}", p.display(), crate::win::hr_text(&e))))
    }

    fn deployment_error(what: &str, code: u32, text: String) -> Error {
        let hint = deployment_hint(code).map(|h| format!(" {h}")).unwrap_or_default();
        Error::Package(format!("{what} failed (0x{code:08X}): {}.{hint}", text.trim().trim_end_matches('.')))
    }

    pub fn register(msix: &Path, external_dir: &Path) -> Result<()> {
        let pm = PackageManager::new().map_err(|e| Error::Platform(format!("Could not open the package manager: {}", crate::win::hr_text(&e))))?;
        let opts = AddPackageOptions::new().map_err(|e| Error::Platform(crate::win::hr_text(&e)))?;
        opts.SetExternalLocationUri(&file_uri(external_dir)?).map_err(|e| Error::Platform(crate::win::hr_text(&e)))?;
        let op = pm.AddPackageByUriAsync(&file_uri(msix)?, &opts).map_err(|e| deployment_error("Registering the calls package", e.code().0 as u32, e.message()))?;
        match op.join() {
            Ok(r) => {
                let code = r.ExtendedErrorCode().map(|h| h.0 as u32).unwrap_or(0);
                if code != 0 {
                    return Err(deployment_error("Registering the calls package", code, r.ErrorText().map(|s| s.to_string()).unwrap_or_default()));
                }
                Ok(())
            }
            Err(e) => Err(deployment_error("Registering the calls package", e.code().0 as u32, e.message())),
        }
    }

    pub fn unregister() -> Result<usize> {
        let pm = PackageManager::new().map_err(|e| Error::Platform(format!("Could not open the package manager: {}", crate::win::hr_text(&e))))?;
        let found = find()?;
        for r in &found {
            let op = pm
                .RemovePackageAsync(&HSTRING::from(r.full_name.as_str()))
                .map_err(|e| deployment_error("Removing the calls package", e.code().0 as u32, e.message()))?;
            let res = op.join().map_err(|e| deployment_error("Removing the calls package", e.code().0 as u32, e.message()))?;
            let code = res.ExtendedErrorCode().map(|h| h.0 as u32).unwrap_or(0);
            if code != 0 {
                return Err(deployment_error("Removing the calls package", code, res.ErrorText().map(|s| s.to_string()).unwrap_or_default()));
            }
        }
        Ok(found.len())
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;

    pub fn find() -> Result<Vec<RegisteredPackage>> {
        Ok(Vec::new())
    }
    pub fn register(_msix: &Path, _external_dir: &Path) -> Result<()> {
        Err(Error::Unsupported("Identity packages exist only on Windows.".into()))
    }
    pub fn unregister() -> Result<usize> {
        Err(Error::Unsupported("Identity packages exist only on Windows.".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reg(ext: &str) -> RegisteredPackage {
        RegisteredPackage {
            full_name: "AxiHub.PhoneLine_0.1.0.0_neutral__abc".into(),
            family_name: "AxiHub.PhoneLine_abc".into(),
            version: "0.1.0.0".into(),
            publisher: "CN=AxiHub Dev".into(),
            installed_path: None,
            external_path: Some(ext.into()),
            development_mode: Some(true),
            signature: Some("none".into()),
        }
    }

    #[test]
    fn advice_covers_each_case() {
        let none = PackageStatus { package_name: PACKAGE_NAME.into(), registrations: vec![], this_exe_dir: None, this_exe_in_external_location: false };
        assert!(none.advice(false).contains("not registered"));
        let elsewhere = PackageStatus { registrations: vec![reg("C:\\Apps\\AxiHub")], ..none.clone() };
        assert!(elsewhere.advice(false).contains("C:\\Apps\\AxiHub"));
        let inside = PackageStatus { this_exe_in_external_location: true, ..elsewhere.clone() };
        assert!(inside.advice(false).contains("embedded manifest"));
        assert!(inside.advice(true).contains("runs with package identity"));
    }

    #[test]
    fn compares_folders_loosely() {
        assert!(same_dir(Path::new("C:\\Apps\\AxiHub\\"), Path::new("c:\\apps\\axihub")));
        assert!(!same_dir(Path::new("C:\\Apps\\AxiHub"), Path::new("C:\\Apps\\Other")));
    }

    #[test]
    fn hints_for_known_codes() {
        assert!(deployment_hint(0x800B0109).unwrap().contains("Trusted People"));
        assert!(deployment_hint(0x1234).is_none());
    }
}
