//! Whether this process runs with Windows package identity, which the phone-line API needs.
//!
//! An exe gets identity in one of two ways: it is inside a full MSIX package, or it carries an
//! embedded application manifest whose `msix` element names a registered "package with
//! external location" (sparse package) whose external location is the exe's folder. Nothing
//! here changes any state; it only asks.

use crate::model::PackageIdentity;

/// The process's package identity, or `None` when it has none (or this is not Windows).
pub fn current() -> Option<PackageIdentity> {
    imp::current()
}

/// Whether Windows started this process because of a phone call (the package declares the
/// `windows.phoneCallActivation` extension). Always false without identity.
pub fn launched_for_phone_call() -> bool {
    imp::launched_for_phone_call()
}

#[cfg(windows)]
mod imp {
    use crate::model::PackageIdentity;
    use windows::Win32::Foundation::WIN32_ERROR;
    use windows::Win32::Storage::Packaging::Appx::{
        GetCurrentApplicationUserModelId, GetCurrentPackageFamilyName, GetCurrentPackageFullName,
    };
    use windows::core::PWSTR;

    const ERROR_INSUFFICIENT_BUFFER: u32 = 122;

    type PkgFn = fn(*mut u32, Option<PWSTR>) -> WIN32_ERROR;

    /// Call one of the GetCurrentPackage* functions: size query, then the real call.
    fn pkg_string(f: PkgFn) -> Option<String> {
        let mut len = 0u32;
        if f(&mut len, None).0 != ERROR_INSUFFICIENT_BUFFER || len == 0 {
            // APPMODEL_ERROR_NO_PACKAGE (15700) when the process has no identity.
            return None;
        }
        let mut buf = vec![0u16; len as usize];
        if f(&mut len, Some(PWSTR(buf.as_mut_ptr()))).0 != 0 {
            return None;
        }
        let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..n]))
    }

    pub fn current() -> Option<PackageIdentity> {
        let full_name = pkg_string(|l, b| unsafe { GetCurrentPackageFullName(l, b) })?;
        Some(PackageIdentity {
            full_name,
            family_name: pkg_string(|l, b| unsafe { GetCurrentPackageFamilyName(l, b) }),
            app_id: pkg_string(|l, b| unsafe { GetCurrentApplicationUserModelId(l, b) }),
        })
    }

    pub fn launched_for_phone_call() -> bool {
        use windows::ApplicationModel::Activation::ActivationKind;
        use windows::ApplicationModel::AppInstance;
        if current().is_none() {
            return false;
        }
        AppInstance::GetActivatedEventArgs()
            .and_then(|a| a.Kind())
            .map(|k| k == ActivationKind::PhoneCallActivation)
            .unwrap_or(false)
    }
}

#[cfg(not(windows))]
mod imp {
    use crate::model::PackageIdentity;

    pub fn current() -> Option<PackageIdentity> {
        None
    }

    pub fn launched_for_phone_call() -> bool {
        false
    }
}
