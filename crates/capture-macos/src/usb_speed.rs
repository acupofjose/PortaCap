//! Reads how fast a USB device is connected, from the IOKit registry.
//!
//! AVFoundation does not say whether a capture stick sits on a USB 3 or a USB 2 link, but
//! the registry does (`Device Speed` on each `IOUSBHostDevice`). A stick plugged into a
//! USB 2 port or hub falls back to MJPEG or low frame rates, so the answer matters.
//! Read-only: we only look properties up, nothing is written to the device.

use std::ffi::{CString, c_char, c_void};

use capture_core::{UsbLocation, UsbSpeed};

use crate::ffi::{CFRelease, CfObject};

/// `kCFStringEncodingUTF8`.
const CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
/// `kCFNumberSInt64Type`.
const CF_NUMBER_SINT64_TYPE: isize = 4;
/// `kIOMainPortDefault`: "use the default main port".
const IO_MAIN_PORT_DEFAULT: u32 = 0;
/// `KERN_SUCCESS`.
const KERN_SUCCESS: i32 = 0;

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOServiceMatching(name: *const c_char) -> CfObject;
    fn IOServiceGetMatchingServices(main_port: u32, matching: CfObject, existing: *mut u32) -> i32;
    fn IOIteratorNext(iterator: u32) -> u32;
    fn IOObjectRelease(object: u32) -> i32;
    fn IORegistryEntryCreateCFProperty(
        entry: u32,
        key: CfObject,
        allocator: CfObject,
        options: u32,
    ) -> CfObject;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithCString(
        allocator: CfObject,
        text: *const c_char,
        encoding: u32,
    ) -> CfObject;
    fn CFNumberGetValue(number: CfObject, number_type: isize, value: *mut c_void) -> u8;
}

/// The link speed of the USB device at `location`, or `None` if it is not found or the
/// registry does not say. Blocks briefly, so call it from a background thread.
pub fn read_usb_speed(location: UsbLocation) -> Option<UsbSpeed> {
    // SAFETY: the name is a valid C string; the returned dictionary is consumed by
    // `IOServiceGetMatchingServices` below, as the IOKit contract says.
    let matching = unsafe { IOServiceMatching(c"IOUSBHostDevice".as_ptr()) };
    if matching.is_null() {
        return None;
    }
    let mut iterator: u32 = 0;
    // SAFETY: `matching` is a live dictionary (consumed here); `iterator` is a valid out pointer.
    let status =
        unsafe { IOServiceGetMatchingServices(IO_MAIN_PORT_DEFAULT, matching, &raw mut iterator) };
    if status != KERN_SUCCESS {
        return None;
    }
    let found = find_speed(iterator, location);
    // SAFETY: `iterator` came from IOServiceGetMatchingServices and is released once.
    unsafe { IOObjectRelease(iterator) };
    found
}

/// Walks every USB device in `iterator` until one matches `location`.
fn find_speed(iterator: u32, location: UsbLocation) -> Option<UsbSpeed> {
    loop {
        // SAFETY: `iterator` is a live IOKit iterator.
        let entry = unsafe { IOIteratorNext(iterator) };
        if entry == 0 {
            return None;
        }
        let speed = speed_if_same_device(entry, location);
        // SAFETY: `entry` was returned by IOIteratorNext and is released once.
        unsafe { IOObjectRelease(entry) };
        if speed.is_some() {
            return speed;
        }
    }
}

/// The link speed of `entry`, if it is the device at `location` (same port, vendor
/// and product). Matching all three avoids reading a neighbouring device's speed.
fn speed_if_same_device(entry: u32, location: UsbLocation) -> Option<UsbSpeed> {
    let same_device = registry_number(entry, "locationID")? == i64::from(location.location_id)
        && registry_number(entry, "idVendor")? == i64::from(location.vendor_id)
        && registry_number(entry, "idProduct")? == i64::from(location.product_id);
    if !same_device {
        return None;
    }
    UsbSpeed::from_registry_code(registry_number(entry, "Device Speed")?)
}

/// A numeric property of a registry entry, if it exists and is a number.
fn registry_number(entry: u32, key: &str) -> Option<i64> {
    let key_text = CString::new(key).ok()?;
    // SAFETY: `key_text` is a valid C string for the duration of the call; a null
    // allocator means the default one.
    let key_object = unsafe {
        CFStringCreateWithCString(std::ptr::null(), key_text.as_ptr(), CF_STRING_ENCODING_UTF8)
    };
    if key_object.is_null() {
        return None;
    }
    // SAFETY: `entry` is a live registry entry and `key_object` a live CFString.
    let value = unsafe { IORegistryEntryCreateCFProperty(entry, key_object, std::ptr::null(), 0) };
    // SAFETY: `key_object` was created above (we own it) and is not used again.
    unsafe { CFRelease(key_object) };
    if value.is_null() {
        return None;
    }
    let mut number: i64 = 0;
    // SAFETY: `value` is a live CF object we own. `CFNumberGetValue` only reads it, and
    // returns false (0) if it is not a number; `number` is a valid 8-byte out pointer.
    let is_number = unsafe {
        CFNumberGetValue(value, CF_NUMBER_SINT64_TYPE, (&raw mut number).cast::<c_void>()) != 0
    };
    // SAFETY: `value` was returned by a Create function, so we own it and release it once.
    unsafe { CFRelease(value) };
    is_number.then_some(number)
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
