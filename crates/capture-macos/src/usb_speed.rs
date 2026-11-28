//! Reads how fast a USB device is connected, from the IOKit registry.
//!
//! AVFoundation does not say whether a capture stick sits on a USB 3 or a USB 2 link, but
//! the registry does (`Device Speed` on each `IOUSBHostDevice`). A stick plugged into a
//! USB 2 port or hub falls back to MJPEG or low frame rates, so the answer matters.
//! Read-only: we only look properties up, nothing is written to the device.

use capture_core::{UsbLocation, UsbSpeed};

use crate::io_registry::{Service, services_of_class};

/// The link speed of the USB device at `location`, or `None` if it is not found or the
/// registry does not say. Blocks briefly, so call it from a background thread.
pub fn read_usb_speed(location: UsbLocation) -> Option<UsbSpeed> {
    services_of_class(c"IOUSBHostDevice")
        .iter()
        .find_map(|service| speed_if_same_device(service, location))
}

/// The link speed of `service`, if it is the device at `location` (same port, vendor
/// and product). Matching all three avoids reading a neighbouring device's speed.
fn speed_if_same_device(service: &Service, location: UsbLocation) -> Option<UsbSpeed> {
    let same_device = service.number("locationID")? == i64::from(location.location_id)
        && service.number("idVendor")? == i64::from(location.vendor_id)
        && service.number("idProduct")? == i64::from(location.product_id);
    if !same_device {
        return None;
    }
    UsbSpeed::from_registry_code(service.number("Device Speed")?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_that_is_not_plugged_in_has_no_speed() {
        let missing =
            UsbLocation { location_id: 0xdead_beef, vendor_id: 0x1234, product_id: 0x5678 };
        assert_eq!(read_usb_speed(missing), None);
    }

    /// Run by hand with a capture stick plugged in:
    /// `cargo test -p capture-macos -- --ignored --nocapture`
    #[test]
    #[ignore = "needs an MS2130 stick (345f:2133) at location 0x01200000"]
    fn reads_the_speed_of_a_real_stick() {
        let location = UsbLocation::from_unique_id("0x1200000345f2133").expect("usb id");
        let speed = read_usb_speed(location);
        eprintln!("speed: {speed:?}");
        assert!(speed.is_some());
    }
}
