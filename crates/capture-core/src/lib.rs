//! Platform-free building blocks for PortaCap.
//!
//! Everything in this crate is plain Rust with no operating-system calls, so
//! it can be unit-tested without a capture device, a Mac, or a network.
//! The macOS crate (`capture-macos`) turns AVFoundation objects into these
//! types, and the app crate makes decisions with them.

pub mod cadence;
pub mod delivery;
pub mod device;
pub mod error;
pub mod fourcc;
pub mod luma_plane;
pub mod mailbox;
pub mod negotiation;
pub mod signal_info;
pub mod usb_link;
pub mod video_mode;

pub use cadence::{CadenceSnapshot, CadenceTracker, FrameSample, monotonic_micros};
pub use delivery::delivery_shortfall;
pub use device::{CaptureDevice, UsbIds, device_to_start};
pub use error::CaptureError;
pub use fourcc::FourCc;
pub use luma_plane::{BLANK_LUMA_MAX, LumaPlane, LumaSummary};
pub use mailbox::FrameMailbox;
pub use negotiation::{
    ModeChoice, NegotiationOutcome, NegotiationPreferences, SavedMode, choose_mode,
    compare_requested_and_active, looks_like_usb2_link,
};
pub use signal_info::{
    Confidence, NO_PICTURE_GRACE_MS, NoPictureGate, SignalPresence, SignalReport, VendorTiming,
};
pub use usb_link::{UsbLocation, UsbSpeed};
pub use video_mode::{FrameDuration, FrameRateRange, VideoMode};
