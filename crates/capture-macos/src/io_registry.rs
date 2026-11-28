//! Reads the IOKit registry: finds the services of a class and their numeric properties.
//! Everything here only looks things up.

use std::ffi::{CStr, CString, c_char, c_void};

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

/// One entry of the registry (an `io_service_t`), released when dropped.
pub(crate) struct Service(u32);

impl Drop for Service {
    fn drop(&mut self) {
        // SAFETY: the object came from `IOIteratorNext` and is released only here.
        unsafe { IOObjectRelease(self.0) };
    }
}

impl Service {
    /// The raw `io_service_t`, valid while `self` lives.
    pub(crate) fn raw(&self) -> u32 {
        self.0
    }

    /// A numeric property of this entry, if it exists and is a number.
    pub(crate) fn number(&self, key: &str) -> Option<i64> {
        let key_text = CString::new(key).ok()?;
        // SAFETY: `key_text` is a valid C string for the duration of the call; a null
        // allocator means the default one.
        let key_object = unsafe {
            CFStringCreateWithCString(std::ptr::null(), key_text.as_ptr(), CF_STRING_ENCODING_UTF8)
        };
        if key_object.is_null() {
            return None;
        }
        // SAFETY: `self.0` is a live registry entry and `key_object` a live CFString.
        let value =
            unsafe { IORegistryEntryCreateCFProperty(self.0, key_object, std::ptr::null(), 0) };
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
}

/// Every service in the registry that is of `class` or a subclass of it. Empty if the
/// registry cannot be searched.
pub(crate) fn services_of_class(class: &CStr) -> Vec<Service> {
    // SAFETY: `class` is a valid C string; the returned dictionary is consumed by
    // `IOServiceGetMatchingServices` below, as the IOKit contract says.
    let matching = unsafe { IOServiceMatching(class.as_ptr()) };
    if matching.is_null() {
        return Vec::new();
    }
    let mut iterator: u32 = 0;
    // SAFETY: `matching` is a live dictionary (consumed here); `iterator` is a valid out pointer.
    let status =
        unsafe { IOServiceGetMatchingServices(IO_MAIN_PORT_DEFAULT, matching, &raw mut iterator) };
    if status != KERN_SUCCESS {
        return Vec::new();
    }
    let services = std::iter::from_fn(|| {
        // SAFETY: `iterator` is a live IOKit iterator.
        let entry = unsafe { IOIteratorNext(iterator) };
        (entry != 0).then(|| Service(entry))
    })
    .collect();
    // SAFETY: `iterator` came from IOServiceGetMatchingServices and is released once.
    unsafe { IOObjectRelease(iterator) };
    services
}
