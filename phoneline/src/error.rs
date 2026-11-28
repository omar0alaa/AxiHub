//! Error type. Every variant carries a whole sentence fit to show to the user; `kind()` gives
//! a stable machine-readable tag. The type serialises as `{ "kind": ..., "message": ... }` and
//! deserialises from the same shape, so errors cross the helper-process boundary unchanged.

use serde::de::Deserializer;
use serde::ser::SerializeStruct;
use serde::{Deserialize, Serialize, Serializer};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// This system cannot carry calls at all (no phone-line API, or a platform without an
    /// implementation yet).
    #[error("{0}")]
    Unsupported(String),

    /// The process has no Windows package identity, which the phone-line API requires.
    #[error("{0}")]
    NoIdentity(String),

    /// Windows refused access to the phone (another app holds it, or the privacy setting is off).
    #[error("{0}")]
    AccessDenied(String),

    #[error("{0}")]
    PhoneNotFound(String),

    #[error("{0}")]
    NotRegistered(String),

    #[error("{0}")]
    NotConnected(String),

    /// There is no call in a state the operation needs (nothing ringing, nothing to hang up).
    #[error("{0}")]
    NoCall(String),

    /// The phone or Windows reported that a call operation failed.
    #[error("{0}")]
    CallFailed(String),

    /// The operation exists in the API but not on this platform (for example disconnecting the
    /// hands-free link on Windows).
    #[error("{0}")]
    NotSupported(String),

    #[error("{0}")]
    InvalidArgument(String),

    /// A platform call failed; the message names the call and its error code.
    #[error("{0}")]
    Platform(String),

    #[error("{0}")]
    Timeout(String),

    /// The helper process could not be started, stopped, or broke the protocol.
    #[error("{0}")]
    Helper(String),

    /// Registering or removing the identity package failed.
    #[error("{0}")]
    Package(String),
}

impl Error {
    pub fn kind(&self) -> &'static str {
        match self {
            Error::Unsupported(_) => "unsupported",
            Error::NoIdentity(_) => "no_identity",
            Error::AccessDenied(_) => "access_denied",
            Error::PhoneNotFound(_) => "phone_not_found",
            Error::NotRegistered(_) => "not_registered",
            Error::NotConnected(_) => "not_connected",
            Error::NoCall(_) => "no_call",
            Error::CallFailed(_) => "call_failed",
            Error::NotSupported(_) => "not_supported",
            Error::InvalidArgument(_) => "invalid_argument",
            Error::Platform(_) => "platform",
            Error::Timeout(_) => "timeout",
            Error::Helper(_) => "helper",
            Error::Package(_) => "package",
        }
    }

    /// Rebuild an error from its serialised parts. An unknown kind (a newer helper) becomes
    /// `Platform`, keeping the message.
    pub fn from_parts(kind: &str, message: String) -> Error {
        match kind {
            "unsupported" => Error::Unsupported(message),
            "no_identity" => Error::NoIdentity(message),
            "access_denied" => Error::AccessDenied(message),
            "phone_not_found" => Error::PhoneNotFound(message),
            "not_registered" => Error::NotRegistered(message),
            "not_connected" => Error::NotConnected(message),
            "no_call" => Error::NoCall(message),
            "call_failed" => Error::CallFailed(message),
            "not_supported" => Error::NotSupported(message),
            "invalid_argument" => Error::InvalidArgument(message),
            "timeout" => Error::Timeout(message),
            "helper" => Error::Helper(message),
            "package" => Error::Package(message),
            _ => Error::Platform(message),
        }
    }

    /// The standard "no package identity" error.
    pub fn no_identity() -> Error {
        Error::NoIdentity(NO_IDENTITY.to_string())
    }
}

/// Shown whenever an operation needs package identity and the process has none.
pub const NO_IDENTITY: &str = "This program is running without its Windows package identity, so Windows does not let it register for, connect to or control phone calls. Set up the AxiHub calls package once (phoneline/README.md, \"One-time setup\") and use the copy of the program that sits in the package's folder.";

impl Serialize for Error {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        let mut st = s.serialize_struct("Error", 2)?;
        st.serialize_field("kind", self.kind())?;
        st.serialize_field("message", &self.to_string())?;
        st.end()
    }
}

impl<'de> Deserialize<'de> for Error {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Parts {
            kind: String,
            message: String,
        }
        let p = Parts::deserialize(d)?;
        Ok(Error::from_parts(&p.kind, p.message))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_through_json() {
        let all = [
            Error::Unsupported("a".into()),
            Error::NoIdentity("b".into()),
            Error::AccessDenied("c".into()),
            Error::PhoneNotFound("d".into()),
            Error::NotRegistered("e".into()),
            Error::NotConnected("f".into()),
            Error::NoCall("g".into()),
            Error::CallFailed("h".into()),
            Error::NotSupported("i".into()),
            Error::InvalidArgument("j".into()),
            Error::Platform("k".into()),
            Error::Timeout("l".into()),
            Error::Helper("m".into()),
            Error::Package("n".into()),
        ];
        for e in all {
            let j = serde_json::to_string(&e).unwrap();
            assert!(j.contains(&format!("\"kind\":\"{}\"", e.kind())));
            let back: Error = serde_json::from_str(&j).unwrap();
            assert_eq!(back, e);
        }
    }

    #[test]
    fn unknown_kind_keeps_the_message() {
        let e: Error = serde_json::from_str(r#"{"kind":"from_the_future","message":"hello"}"#).unwrap();
        assert_eq!(e, Error::Platform("hello".into()));
    }
}
