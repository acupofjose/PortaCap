//! Vendor-specific ways to read the HDMI input signal. Experimental and
//! strictly read-only.
//!
//! UVC has no standard way to report what the console is sending. Some
//! MacroSilicon chips (MS2130 family) expose a factory HID interface that
//! allows reading internal RAM, and community projects
//! (<https://github.com/BertoldVdb/ms-tools>,
//! <https://github.com/rhgndf/ms2130-video-analyzer>) read the HDMI input
//! timing through it.
//!
//! This crate holds the protocol and the decoding, without any system calls: the app's
//! platform backend implements [`RegisterChannel`] (Windows only so far).
//!
//! Rules (also in CLAUDE.md and D-007):
//! - Only devices that [`supported_probe`] calls readable are touched.
//! - Only read commands. [`ReadRequest`] cannot hold anything else, and no code builds a
//!   write command. The same interface can write flash, which could brick the stick.
//! - Any failure is logged and the app shows the HDMI input as unknown.

mod request;
mod timing;

use capture_core::UsbIds;

pub use request::{
    FEATURE_REPORT_BYTES, ProbeError, REQUEST_BYTES, ReadRequest, RegisterChannel, TimingRegister,
};
pub use timing::read_input_timing;

/// The only device the reader has been tested on (2026-11-27): an MS2130 stick that uses
/// MacroSilicon's second vendor id.
const TESTED_STICK: UsbIds = UsbIds { vendor_id: 0x345f, product_id: 0x2133 };
/// MS2130 product id.
const MS2130_PRODUCT_ID: u16 = 0x2130;
/// MS2131 product id (MS2130 variant with the same factory interface).
const MS2131_PRODUCT_ID: u16 = 0x2131;

/// What we can learn about the HDMI input for a given device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeSupport {
    /// No known vendor interface. The UI shows "unknown".
    NotAvailable,
    /// A vendor interface exists but nobody has tested PortaCap's reader on this model, so
    /// it is left alone.
    KnownButUntested {
        /// Chip name, for the UI.
        chip: &'static str,
    },
    /// The input timing is read from this model.
    Readable {
        /// Chip name, for the UI.
        chip: &'static str,
    },
}

impl ProbeSupport {
    /// A sentence for the signal panel.
    pub fn explanation(self) -> String {
        match self {
            Self::NotAvailable => {
                "This device does not report its HDMI input over USB.".to_string()
            }
            Self::KnownButUntested { chip } => format!(
                "{chip}: the chip has a factory HID interface, but PortaCap has not been \
                 tested with it on this model and does not read it."
            ),
            Self::Readable { chip } => format!(
                "{chip}: HDMI input timing is read through the chip's factory HID interface \
                 (experimental, read commands only, Windows only so far)."
            ),
        }
    }
}

/// Looks up probe support for a capture device.
pub fn supported_probe(usb_ids: Option<UsbIds>) -> ProbeSupport {
    let Some(ids) = usb_ids else { return ProbeSupport::NotAvailable };
    if ids == TESTED_STICK {
        return ProbeSupport::Readable { chip: "MS2130" };
    }
    if !ids.is_macrosilicon() {
        return ProbeSupport::NotAvailable;
    }
    match ids.product_id {
        MS2130_PRODUCT_ID => ProbeSupport::KnownButUntested { chip: "MS2130" },
        MS2131_PRODUCT_ID => ProbeSupport::KnownButUntested { chip: "MS2131" },
        _ => ProbeSupport::NotAvailable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probe(vendor_id: u16, product_id: u16) -> ProbeSupport {
        supported_probe(Some(UsbIds { vendor_id, product_id }))
    }

    #[test]
    fn only_the_tested_stick_is_readable() {
        assert_eq!(probe(0x345f, 0x2133), ProbeSupport::Readable { chip: "MS2130" });
        assert_eq!(probe(0x345f, 0x2130), ProbeSupport::NotAvailable);
        assert_eq!(probe(0x534d, 0x2133), ProbeSupport::NotAvailable);
    }

    #[test]
    fn untested_ms213x_models_are_known_but_left_alone() {
        assert_eq!(probe(0x534d, 0x2130), ProbeSupport::KnownButUntested { chip: "MS2130" });
        assert_eq!(probe(0x534d, 0x2131), ProbeSupport::KnownButUntested { chip: "MS2131" });
    }

    #[test]
    fn other_devices_have_no_probe() {
        assert_eq!(probe(0x534d, 0x2109), ProbeSupport::NotAvailable);
        assert_eq!(probe(0x0fd9, 0x0066), ProbeSupport::NotAvailable);
        assert_eq!(supported_probe(None), ProbeSupport::NotAvailable);
    }
}
