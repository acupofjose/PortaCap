//! Platform-free building blocks for PortaCap.
//!
//! Everything in this crate is plain Rust with no operating-system calls, so
//! it can be unit-tested without a capture device, a Mac, or a network.
//! The platform crates (`capture-macos`, `capture-windows`) turn system objects into these
//! types, and the app crate makes decisions with them.

pub mod cadence;
pub mod capture_request;
pub mod captured_frame;
pub mod codec_help;
pub mod colour_range;
pub mod delivery;
pub mod device;
pub mod error;
pub mod fake_device;
pub mod fourcc;
pub mod frame_pacer;
pub mod input_follow;
pub mod luma_plane;
pub mod mailbox;
pub mod maker_thread;
pub mod mode_policy;
pub mod mode_selection;
pub mod native_media_type;
pub mod negotiation;
pub mod nv12_image;
pub mod permission_step;
pub mod signal_info;
pub mod usb_link;
pub mod video_mode;

pub use cadence::{CadenceSnapshot, CadenceTracker, FrameSample, monotonic_micros};
pub use capture_request::{AccessState, CaptureRequest, StartReport};
pub use captured_frame::{CaptureSinks, CapturedFrame, WakeUi};
pub use colour_range::ColourRange;
pub use delivery::delivery_shortfall;
pub use device::{CaptureDevice, UsbIds, device_to_start};
pub use error::CaptureError;
pub use fake_device::{
    DEMO_DEVICE_ID, FAKE_DEVICE_ID, demo_device, fake_device, fake_device_modes, fake_devices,
    is_test_device,
};
pub use fourcc::FourCc;
pub use frame_pacer::{FramePacer, PacedPicture, PacingCounts, PacingState};
pub use input_follow::InputResolutionFollower;
pub use luma_plane::{BLANK_LUMA_MAX, LumaPlane, LumaSummary};
pub use mailbox::FrameMailbox;
pub use maker_thread::{InBetweenMaker, MakerError, MakerReply, MakerThread};
pub use mode_policy::{ChoiceSource, ModeDecision, decide_mode, mode_for_new_input};
pub use mode_selection::{
    ModeChange, ModeOptions, Resolution, apply_mode_change, frame_rate_label, mode_summary,
    pixel_format_labels,
};
pub use native_media_type::{
    NativeMediaType, native_type_for_choice, video_modes_from_native_types,
};
pub use negotiation::{
    ModeChoice, NegotiationOutcome, NegotiationPreferences, SavedMode, choose_mode,
    compare_requested_and_active, looks_like_usb2_link,
};
pub use nv12_image::Nv12Image;
pub use permission_step::PermissionStep;
pub use signal_info::{
    Confidence, NO_PICTURE_GRACE_MS, NoPictureGate, SignalPresence, SignalReport, VendorTiming,
};
pub use usb_link::{UsbLocation, UsbSpeed};
pub use video_mode::{FrameDuration, FrameRateRange, VideoMode, is_same_frame_rate};
