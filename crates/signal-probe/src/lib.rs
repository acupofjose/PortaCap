//! Vendor-specific ways to read the HDMI input signal. Experimental and
//! strictly read-only.
//!
//! UVC has no standard way to report what the console is sending. Some
//! MacroSilicon chips (MS2130/MS2131) expose a factory HID interface that
//! allows reading internal RAM, and community projects
//! (BertoldVdb/ms-tools, rhgndf/ms2130-video-analyzer) read the HDMI input
//! timing through it.
//!
//! **Status:** the wire protocol is *not* implemented yet. The same factory
//! interface can also write flash and EEPROM, and one wrong byte could brick
//! the user's capture stick. Before any bytes are sent, the exact read
//! commands and register addresses must be checked against the referenced
//! projects (and their licences), and tested on a spare device. Until then
//! this crate only reports what *would* be possible, so the UI can say so.
//!
//! Rules for whoever implements it (also in CLAUDE.md):
//! - Only devices in [`supported_probe`]'s allowlist are touched.
//! - Only read commands. Write commands must not exist in the code at all.
//! - Any failure is logged and the app falls back to inferred information.

use capture_core::{UsbIds, VendorTiming};

/// MS2130 product id.
const MS2130_PRODUCT_ID: u16 = 0x2130;
/// MS2131 product id (MS2130 variant with the same factory interface).
const MS2131_PRODUCT_ID: u16 = 0x2131;

/// What we can learn about the HDMI input for a given device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeSupport {
    /// No known vendor interface. The UI shows "unknown".
    NotAvailable,
    /// A vendor interface exists but PortaCap does not read it yet.
    KnownButNotImplemented {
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
            Self::KnownButNotImplemented { chip } => format!(
                "{chip}: HDMI input timing can be read through the chip's factory HID \
                 interface. Not implemented yet (experimental, read-only when added)."
            ),
        }
    }
}

/// Looks up probe support for a capture device.
pub fn supported_probe(usb_ids: Option<UsbIds>) -> ProbeSupport {
    let Some(ids) = usb_ids else { return ProbeSupport::NotAvailable };
    if !ids.is_macrosilicon() {
        return ProbeSupport::NotAvailable;
    }
    match ids.product_id {
        MS2130_PRODUCT_ID => ProbeSupport::KnownButNotImplemented { chip: "MS2130" },
        MS2131_PRODUCT_ID => ProbeSupport::KnownButNotImplemented { chip: "MS2131" },
        _ => ProbeSupport::NotAvailable,
    }
}

/// Reads the HDMI input timing. Always `None` today; see the crate docs.
///
/// Kept as the single entry point so the app's call site does not change
/// when the read-only MS2130 reader lands.
pub fn read_input_timing(_usb_ids: Option<UsbIds>) -> Option<VendorTiming> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_ms2130_family_is_known() {
        let ms2130 = UsbIds { vendor_id: 0x534d, product_id: 0x2130 };
        let ms2109 = UsbIds { vendor_id: 0x534d, product_id: 0x2109 };
        let elgato = UsbIds { vendor_id: 0x0fd9, product_id: 0x0066 };
        assert!(matches!(
            supported_probe(Some(ms2130)),
            ProbeSupport::KnownButNotImplemented { chip: "MS2130" }
        ));
        assert_eq!(supported_probe(Some(ms2109)), ProbeSupport::NotAvailable);
        assert_eq!(supported_probe(Some(elgato)), ProbeSupport::NotAvailable);
        assert_eq!(supported_probe(None), ProbeSupport::NotAvailable);
    }

    #[test]
    fn reader_is_inert_until_verified() {
        let ms2130 = UsbIds { vendor_id: 0x534d, product_id: 0x2130 };
        assert_eq!(read_input_timing(Some(ms2130)), None);
    }
}
