//! Error type. Every variant carries a message fit to show to the user; `kind()` gives a
//! stable machine-readable tag, and the type serialises as `{ "kind": ..., "message": ... }`.

use serde::ser::SerializeStruct;
use serde::{Serialize, Serializer};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("this platform is not supported: {0}")]
    UnsupportedPlatform(String),

    #[error("download failed: {0}")]
    Download(String),

    #[error(
        "the downloaded file {name} does not match the pinned checksum (expected {expected}, got {actual}); it was deleted and nothing was installed"
    )]
    ChecksumMismatch { name: String, expected: String, actual: String },

    #[error("could not unpack the archive: {0}")]
    Archive(String),

    #[error("the tool bundle at {path} is not usable: {reason}")]
    BundleInvalid { path: String, reason: String },

    #[error("{context}: {source}")]
    Io {
        context: String,
        #[source]
        source: std::io::Error,
    },

    #[error("`adb {command}` did not finish within {secs} s and was stopped")]
    Timeout { command: String, secs: u64 },

    #[error("adb failed: {0}")]
    Adb(String),

    #[error("could not start the adb server on port {port}: {reason}")]
    ServerStart { port: u16, reason: String },

    #[error(
        "an adb server with a different protocol version ({running}, the bundled adb speaks {bundled}) is already running on port {port}. It was left alone. Close the program that owns it (Android Studio, another adb), choose another adb port, or allow AxiHub to replace it"
    )]
    ServerVersionMismatch { port: u16, running: u32, bundled: u32 },

    #[error("no device with serial {0} is known to adb")]
    DeviceNotFound(String),

    #[error("device {serial} is {state}. {action}")]
    DeviceNotReady { serial: String, state: String, action: String },

    #[error("pairing failed: {message}")]
    PairFailed { message: String },

    #[error("could not connect to {address}: {message}")]
    ConnectFailed { address: String, message: String },

    #[error("wireless discovery is not available: {0}")]
    DiscoveryUnavailable(String),

    #[error("mirror session: {0}")]
    Session(String),

    #[error("scrcpy could not be started: {0}")]
    ScrcpyStart(String),

    #[error("invalid argument: {0}")]
    InvalidArgument(String),
}

impl Error {
    pub fn kind(&self) -> &'static str {
        match self {
            Error::UnsupportedPlatform(_) => "unsupported_platform",
            Error::Download(_) => "download",
            Error::ChecksumMismatch { .. } => "checksum_mismatch",
            Error::Archive(_) => "archive",
            Error::BundleInvalid { .. } => "bundle_invalid",
            Error::Io { .. } => "io",
            Error::Timeout { .. } => "timeout",
            Error::Adb(_) => "adb",
            Error::ServerStart { .. } => "server_start",
            Error::ServerVersionMismatch { .. } => "server_version_mismatch",
            Error::DeviceNotFound(_) => "device_not_found",
            Error::DeviceNotReady { .. } => "device_not_ready",
            Error::PairFailed { .. } => "pair_failed",
            Error::ConnectFailed { .. } => "connect_failed",
            Error::DiscoveryUnavailable(_) => "discovery_unavailable",
            Error::Session(_) => "session",
            Error::ScrcpyStart(_) => "scrcpy_start",
            Error::InvalidArgument(_) => "invalid_argument",
        }
    }

    pub(crate) fn io(context: impl Into<String>, source: std::io::Error) -> Error {
        Error::Io { context: context.into(), source }
    }
}

impl Serialize for Error {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        let mut st = s.serialize_struct("Error", 2)?;
        st.serialize_field("kind", self.kind())?;
        st.serialize_field("message", &self.to_string())?;
        st.end()
    }
}
