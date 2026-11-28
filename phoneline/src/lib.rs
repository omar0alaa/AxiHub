//! AxiHub phone line: the computer as a paired phone's Bluetooth hands-free device, so a call
//! can be answered, heard and spoken on the computer, and dialled from it.
//!
//! Call state and control also travel over AxiHub's own connection to the phone (the core's
//! `calls` messages). This crate is the other half: the Bluetooth hands-free link that carries
//! the call's audio, plus answer, hang up, dial and audio routing through the phone line as a
//! second route.
//!
//! * [`backend`]: the [`PhoneLineBackend`] trait every implementation offers, choosing one at
//!   run time ([`BackendChoice`], [`open`]).
//! * [`model`]: phones, their states, calls, the environment, events.
//! * `win` (Windows only): the implementation on `Windows.ApplicationModel.Calls`.
//! * [`fake`]: a scripted implementation for running without a phone.
//! * [`protocol`]: the helper process the desktop app starts, and the backend that talks to it.
//! * [`identity`], [`package`]: Windows package identity, which the phone-line API needs, and the
//!   identity package that provides it.
//!
//! The library never prints. Changes arrive as serialisable [`PhoneLineEvent`]s through
//! [`PhoneLineBackend::subscribe`]; every public data type is `Serialize` + `Deserialize`.

pub mod backend;
pub mod error;
pub mod fake;
pub mod identity;
pub mod model;
pub mod package;
pub mod protocol;
#[cfg(windows)]
pub mod win;

pub use backend::{BACKEND_ENV, BackendChoice, EventHub, PhoneLineBackend, Subscription, UnsupportedBackend, open, open_system};
pub use error::{Error, Result};
pub use fake::{FakeBackend, FakeConfig, FakeOp, FakePhone};
pub use model::{
    AccessStatus, AudioRoute, AudioRoutingStatus, AudioTarget, BackendKind, CallDirection, CallStatus, Capabilities, Environment, LineCall,
    LineInfo, PackageIdentity, PhoneLineEvent, PhoneState, PhoneStatus,
};
pub use protocol::HelperBackend;

/// Why `disconnect` fails on Windows, in words.
pub const DISCONNECT_NOT_SUPPORTED: &str = "Windows has no way for an app to drop the hands-free link while staying registered. To release the phone, unregister AxiHub for it; to keep the registration but stop using the link, turn off \"Calls\" for this computer in the phone's Bluetooth settings.";
