//! A pretend capture device, so PortaCap can be built, demoed and tested
//! without a console or a capture stick.
//!
//! This crate only produces bytes and timings. The macOS crate draws the
//! bytes into real IOSurface-backed `CVPixelBuffer`s, so the GPU drawing path
//! is exactly the one real devices use; the Windows crate keeps them in memory.
//!
//! Turn it on in the app with `PORTACAP_FAKE=normal` (see [`Scenario`]).

pub mod frame_loop;
pub mod pattern;
pub mod schedule;
pub mod tone;

pub use frame_loop::{FrameTick, run_frame_loop};
pub use pattern::TestPattern;
pub use schedule::FrameSchedule;
pub use tone::TestTone;

/// Situations the fake device can act out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scenario {
    /// Steady 1080p60 with moving content.
    Normal,
    /// A 30 fps game inside a 60 fps signal: every frame is sent twice.
    ThirtyInSixty,
    /// All-black frames, like a console with HDCP switched on.
    Black,
    /// Normal for a few seconds, then the device "unplugs".
    Disappears,
}

impl Scenario {
    /// Reads the value of `PORTACAP_FAKE`. Unknown text means `Normal`, so
    /// `PORTACAP_FAKE=1` works too.
    pub fn from_setting(value: &str) -> Self {
        match value.trim().to_lowercase().as_str() {
            "30in60" | "thirty" => Self::ThirtyInSixty,
            "black" | "hdcp" => Self::Black,
            "disappear" | "unplug" => Self::Disappears,
            _ => Self::Normal,
        }
    }

    /// How many times each picture is repeated before it changes.
    pub fn repeat_count(self) -> u64 {
        match self {
            Self::ThirtyInSixty => 2,
            _ => 1,
        }
    }

    /// Seconds until the device disappears, if it does.
    pub fn disappears_after_seconds(self) -> Option<u64> {
        match self {
            Self::Disappears => Some(8),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_scenarios() {
        assert_eq!(Scenario::from_setting("1"), Scenario::Normal);
        assert_eq!(Scenario::from_setting(" HDCP "), Scenario::Black);
        assert_eq!(Scenario::from_setting("30in60").repeat_count(), 2);
    }
}
