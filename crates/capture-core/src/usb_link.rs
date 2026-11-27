//! How fast a USB capture device is connected, and how to find it again.
//!
//! The speed itself is read from the system by the capture crates; this file holds the
//! parts that need no operating system, so they are tested everywhere.

/// USB link speed class, numbered as macOS reports it (`kUSBDeviceSpeed*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsbSpeed {
    /// 1.5 Mb/s.
    Low,
    /// 12 Mb/s.
    Full,
    /// 480 Mb/s (USB 2).
    High,
    /// 5 Gb/s (USB 3.0).
    Super,
    /// 10 Gb/s or more (USB 3.1 and up).
    SuperPlus,
}

impl UsbSpeed {
    /// Reads the number in the registry property `Device Speed`.
    /// Returns `None` for numbers this code does not know.
    pub fn from_registry_code(code: i64) -> Option<Self> {
        match code {
            0 => Some(Self::Low),
            1 => Some(Self::Full),
            2 => Some(Self::High),
            3 => Some(Self::Super),
            4 | 5 => Some(Self::SuperPlus),
            _ => None,
        }
    }

    /// Reads what a Windows USB hub says about one of its ports: `speed_code` is its
    /// `USB_DEVICE_SPEED` number and `link_flags` its
    /// `USB_NODE_CONNECTION_INFORMATION_EX_V2_FLAGS` (zero if the hub does not answer that
    /// question). The flags win, because the number says "high speed" for many SuperSpeed
    /// devices. Returns `None` for numbers this code does not know. See
    /// <https://learn.microsoft.com/windows/win32/api/usbioctl/ns-usbioctl-usb_node_connection_information_ex_v2_flags>.
    pub fn from_hub_report(speed_code: u8, link_flags: u32) -> Option<Self> {
        const OPERATING_AT_SUPER_SPEED_OR_HIGHER: u32 = 1 << 0;
        const OPERATING_AT_SUPER_SPEED_PLUS_OR_HIGHER: u32 = 1 << 2;
        if link_flags & OPERATING_AT_SUPER_SPEED_PLUS_OR_HIGHER != 0 {
            return Some(Self::SuperPlus);
        }
        if link_flags & OPERATING_AT_SUPER_SPEED_OR_HIGHER != 0 {
            return Some(Self::Super);
        }
        // `USB_DEVICE_SPEED` uses the same numbers as the macOS registry for these four.
        Self::from_registry_code(i64::from(speed_code)).filter(|speed| *speed != Self::SuperPlus)
    }

    /// True when the link is USB 2 or slower, too slow for raw 1080p60.
    pub fn is_usb2_or_slower(self) -> bool {
        matches!(self, Self::Low | Self::Full | Self::High)
    }

    /// Text for the status bar and the settings sheet's Info tab.
    pub fn label(self) -> &'static str {
        match self {
            Self::Low => "USB 1.0 (1.5 Mb/s)",
            Self::Full => "USB 1.1 (12 Mb/s)",
            Self::High => "USB 2 (480 Mb/s)",
            Self::Super => "USB 3 (5 Gb/s)",
            Self::SuperPlus => "USB 3.1 or faster (10 Gb/s+)",
        }
    }
}

/// What identifies one plugged-in USB device in the system registry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UsbLocation {
    /// The registry's `locationID`: which port the device sits on.
    pub location_id: u32,
    /// USB vendor id.
    pub vendor_id: u16,
    /// USB product id.
    pub product_id: u16,
}

impl UsbLocation {
    /// Reads an AVFoundation `uniqueID` of a USB camera.
    ///
    /// macOS builds it as `0x` + location id + vendor id + product id in hex, with the
    /// leading zeros of the location dropped: `0x1200000345f2133` is location
    /// `0x01200000`, vendor `0x345f`, product `0x2133`. Returns `None` for any other
    /// shape (a built-in camera uses a UUID instead).
    pub fn from_unique_id(unique_id: &str) -> Option<Self> {
        let digits = unique_id.strip_prefix("0x")?;
        if digits.len() <= 8 || digits.len() > 16 || !digits.chars().all(|c| c.is_ascii_hexdigit())
        {
            return None;
        }
        let (location_text, ids_text) = digits.split_at(digits.len() - 8);
        let location_id = u32::from_str_radix(location_text, 16).ok()?;
        let vendor_id = u16::from_str_radix(&ids_text[..4], 16).ok()?;
        let product_id = u16::from_str_radix(&ids_text[4..], 16).ok()?;
        Some(Self { location_id, vendor_id, product_id })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_unique_id_of_an_ms2130_stick() {
        let location = UsbLocation::from_unique_id("0x1200000345f2133").expect("usb id");
        assert_eq!(location.location_id, 0x0120_0000);
        assert_eq!(location.vendor_id, 0x345f);
        assert_eq!(location.product_id, 0x2133);
    }

    #[test]
    fn reads_a_full_width_unique_id() {
        let location = UsbLocation::from_unique_id("0x14200000534d2109").expect("usb id");
        assert_eq!(location.location_id, 0x1420_0000);
        assert_eq!(location.vendor_id, 0x534d);
        assert_eq!(location.product_id, 0x2109);
    }

    #[test]
    fn built_in_and_virtual_cameras_have_no_usb_location() {
        assert_eq!(UsbLocation::from_unique_id("6C707041-05AC-0010-0008-000000000001"), None);
        assert_eq!(UsbLocation::from_unique_id("dev.portacap.fake-device"), None);
        assert_eq!(UsbLocation::from_unique_id("0x12345678"), None);
    }

    #[test]
    fn a_hubs_super_speed_flags_beat_its_speed_number() {
        // Capable but not operating at SuperSpeed (a USB 3 stick in a USB 2 port).
        assert_eq!(UsbSpeed::from_hub_report(2, 0b0010), Some(UsbSpeed::High));
        assert_eq!(UsbSpeed::from_hub_report(2, 0b0011), Some(UsbSpeed::Super));
        assert_eq!(UsbSpeed::from_hub_report(3, 0b1111), Some(UsbSpeed::SuperPlus));
        assert_eq!(UsbSpeed::from_hub_report(1, 0), Some(UsbSpeed::Full));
        assert_eq!(UsbSpeed::from_hub_report(3, 0), Some(UsbSpeed::Super));
        assert_eq!(UsbSpeed::from_hub_report(9, 0), None);
    }

    #[test]
    fn speed_codes_map_to_classes() {
        assert_eq!(UsbSpeed::from_registry_code(2), Some(UsbSpeed::High));
        assert_eq!(UsbSpeed::from_registry_code(3), Some(UsbSpeed::Super));
        assert_eq!(UsbSpeed::from_registry_code(9), None);
        assert!(UsbSpeed::High.is_usb2_or_slower());
        assert!(!UsbSpeed::Super.is_usb2_or_slower());
    }
}
