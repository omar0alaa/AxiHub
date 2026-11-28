//! AxiHub device tools: a pinned, verified scrcpy and adb bundle, and everything the desktop
//! app needs to view and control an Android device with it.
//!
//! * [`bundle`]: fetch, verify and detect the tool bundle.
//! * [`adb`]: the adb server (started so nothing can hang, never killed unasked) and calls.
//! * [`devices`]: list and watch devices, wireless discovery, pairing, connecting.
//! * [`identity`]: match an adb device to its AxiHub device ID.
//! * [`session`]: mirror sessions in scrcpy's own window, input-mode switching.
//! * [`embed`]: embedded sessions: the screen as an encoded stream plus typed control, for an
//!   app that draws the screen itself.
//! * [`worker`]: the clipboard worker on the device.
//! * [`wireless`]: keeping wireless debugging on.
//!
//! The library never prints. Progress and changes arrive as serialisable events through
//! channels; every public data type is `Serialize` + `Deserialize`.

pub mod adb;
pub mod bundle;
pub mod devices;
pub mod embed;
pub mod error;
pub mod identity;
pub mod parse;
pub mod platform;
pub(crate) mod detached;
pub(crate) mod process;
pub mod session;
pub mod wireless;
pub mod worker;

pub use adb::{Adb, AdbOptions, AdbOutput, MismatchPolicy, ServerStatus};
pub use bundle::{BundleEvent, FetchOptions, Platform, ReleaseSpec, ToolBundle, ensure_bundle};
pub use devices::{ConnectionType, DeviceEvent, DeviceInfo, DeviceProblem, DeviceState, DeviceWatcher, WatchOptions};
pub use parse::{ServiceKind, WirelessService};
pub use error::{Error, Result};
pub use identity::{AxihubIdentity, IdentitySource, IdentityStatus, KnownDevice};
pub use session::{
    EndReason, InputMode, Mirror, MirrorOptions, SessionConfig, SessionEnd, SessionEvent, SessionHandle,
    SwitchReport, SwitchStrategy, VirtualDisplay, WindowGeometry,
};
pub use session::{IssueSeverity, Phase, ScrcpyIssue, SessionStatus};
pub use embed::{
    AudioPacket, Control, Embed, EmbedConfig, EmbedEnd, EmbedEndReason, EmbedEvent, EmbedOptions, EmbedPhase, EmbedStats, EmbedStatus,
    EmbeddedSession, Leftovers, StartStep, StreamInfo, StreamProfile, TouchAction, TunnelMode, VideoItem, VideoPacket,
};
pub use wireless::{GrantOutcome, WirelessDebugging, WirelessSupport};
pub use worker::{WorkerStart, WorkerStatus, WorkerStop};
