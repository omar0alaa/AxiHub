//! The error every command returns: a kind plus a human-readable message.

use serde::{Serialize, Serializer};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
#[uniffi(flat_error)]
pub enum CoreError {
    /// A malformed argument: bad device ID, bad token, empty name.
    #[error("{0}")]
    InvalidArgument(String),
    /// The device is not paired, not nearby, or the pairing session does not exist.
    #[error("{0}")]
    NotFound(String),
    /// The other device could not be reached or did not answer.
    #[error("{0}")]
    Unreachable(String),
    /// Reading or writing the data directory or the secret store failed.
    #[error("{0}")]
    Storage(String),
    /// The core has been stopped.
    #[error("the hub is stopped")]
    Stopped,
    #[error("{0}")]
    Failed(String),
}

pub type Result<T, E = CoreError> = std::result::Result<T, E>;

impl CoreError {
    pub fn invalid(msg: impl Into<String>) -> Self {
        CoreError::InvalidArgument(msg.into())
    }

    pub fn not_found(msg: impl Into<String>) -> Self {
        CoreError::NotFound(msg.into())
    }

    pub fn storage(e: impl std::fmt::Display) -> Self {
        CoreError::Storage(e.to_string())
    }
}

impl From<anyhow::Error> for CoreError {
    fn from(e: anyhow::Error) -> Self {
        CoreError::Failed(format!("{e:#}"))
    }
}

impl From<std::io::Error> for CoreError {
    fn from(e: std::io::Error) -> Self {
        CoreError::Storage(e.to_string())
    }
}

/// Needed so foreign (Kotlin) implementations of `SecretStore` and `StatusProvider` can fail.
impl From<uniffi::UnexpectedUniFFICallbackError> for CoreError {
    fn from(e: uniffi::UnexpectedUniFFICallbackError) -> Self {
        CoreError::Failed(format!("callback failed: {}", e.reason))
    }
}

/// Serialises as `{"kind": "...", "message": "..."}`, for shells that pass errors to a UI as JSON.
impl Serialize for CoreError {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let kind = match self {
            CoreError::InvalidArgument(_) => "invalid_argument",
            CoreError::NotFound(_) => "not_found",
            CoreError::Unreachable(_) => "unreachable",
            CoreError::Storage(_) => "storage",
            CoreError::Stopped => "stopped",
            CoreError::Failed(_) => "failed",
        };
        let mut st = s.serialize_struct("CoreError", 2)?;
        st.serialize_field("kind", kind)?;
        st.serialize_field("message", &self.to_string())?;
        st.end()
    }
}
