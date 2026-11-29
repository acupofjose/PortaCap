//! Capture devices as the rest of the app sees them.

use crate::DEMO_DEVICE_ID;

/// USB vendor and product id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct UsbIds {
    /// USB vendor id, e.g. `0x534d` for MacroSilicon.
    pub vendor_id: u16,
    /// USB product id, e.g. `0x2109`.
    pub product_id: u16,
}

impl UsbIds {
    /// MacroSilicon, maker of the MS2109 / MS2130 chips in most cheap sticks.
    pub const MACROSILICON_VENDOR_ID: u16 = 0x534d;

    /// Reads ids from an AVFoundation `modelID`.
    ///
    /// For UVC devices macOS builds the model id as
    /// `"UVC Camera VendorID_13651 ProductID_8457"` (decimal numbers).
    /// Returns `None` for any other shape.
    pub fn from_model_id(model_id: &str) -> Option<Self> {
        let vendor_id = number_after(model_id, "VendorID_")?;
        let product_id = number_after(model_id, "ProductID_")?;
        Some(Self { vendor_id, product_id })
    }

    /// Reads ids from a Windows device path (Media Foundation's symbolic link), such as
    /// `\\?\usb#vid_345f&pid_2133&mi_00#7&1a2b3c&0&0000#{e5323777-…}\global`. The numbers
    /// are hexadecimal; case does not matter. Returns `None` for non-USB devices.
    pub fn from_device_path(path: &str) -> Option<Self> {
        let lower = path.to_ascii_lowercase();
        let vendor_id = hex_after(&lower, "vid_")?;
        let product_id = hex_after(&lower, "pid_")?;
        Some(Self { vendor_id, product_id })
    }

    /// True for MacroSilicon chips.
    pub fn is_macrosilicon(self) -> bool {
        self.vendor_id == Self::MACROSILICON_VENDOR_ID
    }
}

impl std::fmt::Display for UsbIds {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{:04x}:{:04x}", self.vendor_id, self.product_id)
    }
}

/// The decimal number right after `marker` in `text`, e.g. `21325` after
/// `"VendorID_"` in an AVFoundation model id. `None` if absent or too large for `u16`.
fn number_after(text: &str, marker: &str) -> Option<u16> {
    let start = text.find(marker)? + marker.len();
    let digits: String = text[start..].chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// The four hexadecimal digits right after `marker` in `text`. `None` if absent.
fn hex_after(text: &str, marker: &str) -> Option<u16> {
    let start = text.find(marker)? + marker.len();
    let digits = text.get(start..start + 4)?;
    u16::from_str_radix(digits, 16).ok()
}

/// One connected video capture device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureDevice {
    /// AVFoundation `uniqueID`. Stable while plugged into the same port.
    pub unique_id: String,
    /// AVFoundation `modelID`. Same for every unit of the same model.
    pub model_id: String,
    /// Name shown to the user, e.g. "USB3 Video".
    pub name: String,
    /// Manufacturer string, often empty for cheap sticks.
    pub manufacturer: String,
    /// USB ids, when they can be read from the model id.
    pub usb_ids: Option<UsbIds>,
}

impl CaptureDevice {
    /// A label for menus: name plus USB ids when known.
    pub fn menu_label(&self) -> String {
        match self.usb_ids {
            Some(ids) => format!("{} ({ids})", self.name),
            None => self.name.clone(),
        }
    }
}

/// Picks which device to start capturing from, if the app should start or switch at all.
///
/// `preferred_id` and `preferred_model_id` describe the device the user chose last. The
/// exact id wins; if the stick came back in another USB port its id changed, so the model
/// id is the fallback. With nothing running, the preferred device is started, else the first
/// USB device (a capture stick, not a virtual camera such as OBS's or a built-in camera),
/// else the first one. With something running (possibly a fallback chosen while the preferred device was
/// unplugged), the answer is `Some` only when the preferred device is present and not
/// already the active one, so a replugged stick takes the picture back.
///
/// The demo device ([`DEMO_DEVICE_ID`]) is never chosen here: it starts only when the user
/// picks it, so nobody without a card hears its tone uninvited. While it runs, the app counts
/// as idle, so any real device that appears takes over.
pub fn device_to_start<'a>(
    devices: &'a [CaptureDevice],
    preferred_id: Option<&str>,
    preferred_model_id: Option<&str>,
    active_id: Option<&str>,
) -> Option<&'a CaptureDevice> {
    let candidates = || devices.iter().filter(|device| device.unique_id != DEMO_DEVICE_ID);
    let by_id = preferred_id.and_then(|id| candidates().find(|device| device.unique_id == id));
    let preferred = by_id.or_else(|| {
        preferred_model_id.and_then(|model| candidates().find(|device| device.model_id == model))
    });
    match active_id.filter(|id| *id != DEMO_DEVICE_ID) {
        // A known capture chip first: on Windows the laptop's own webcam is a USB device too.
        None => preferred
            .or_else(|| {
                candidates().find(|device| device.usb_ids.is_some_and(UsbIds::is_macrosilicon))
            })
            .or_else(|| candidates().find(|device| device.usb_ids.is_some()))
            .or_else(|| candidates().next()),
        Some(active) => preferred.filter(|device| device.unique_id != active),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(unique_id: &str, model_id: &str) -> CaptureDevice {
        CaptureDevice {
            unique_id: unique_id.to_string(),
            model_id: model_id.to_string(),
            name: unique_id.to_string(),
            manufacturer: String::new(),
            usb_ids: None,
        }
    }

    #[test]
    fn starts_the_preferred_device_when_nothing_runs() {
        let devices = [device("obs", "obs-model"), device("stick", "stick-model")];
        let chosen = device_to_start(&devices, Some("stick"), Some("stick-model"), None);
        assert_eq!(chosen.map(|d| d.unique_id.as_str()), Some("stick"));
    }

    #[test]
    fn starts_the_first_device_when_there_is_no_preference() {
        let devices = [device("obs", "obs-model"), device("camera", "camera-model")];
        let chosen = device_to_start(&devices, None, None, None);
        assert_eq!(chosen.map(|d| d.unique_id.as_str()), Some("obs"));
    }

    #[test]
    fn prefers_a_usb_capture_device_over_virtual_cameras_without_a_preference() {
        let mut stick = device("stick", "UVC Camera VendorID_13663 ProductID_8499");
        stick.usb_ids = UsbIds::from_model_id(&stick.model_id);
        let devices = [device("obs", "obs-model"), stick];
        let chosen = device_to_start(&devices, None, None, None);
        assert_eq!(chosen.map(|d| d.unique_id.as_str()), Some("stick"));
    }

    #[test]
    fn prefers_a_known_capture_chip_over_a_usb_webcam() {
        let mut webcam = device("webcam", "Integrated Camera");
        webcam.usb_ids = Some(UsbIds { vendor_id: 0x04f2, product_id: 0xb6dd });
        let mut stick = device("stick", "USB3 Video");
        stick.usb_ids =
            Some(UsbIds { vendor_id: UsbIds::MACROSILICON_VENDOR_ID, product_id: 0x2130 });
        let devices = [webcam, stick];
        let chosen = device_to_start(&devices, None, None, None);
        assert_eq!(chosen.map(|d| d.unique_id.as_str()), Some("stick"));
    }

    #[test]
    fn takes_the_picture_back_when_the_preferred_device_returns() {
        let devices = [device("obs", "obs-model"), device("stick", "stick-model")];
        let chosen = device_to_start(&devices, Some("stick"), Some("stick-model"), Some("obs"));
        assert_eq!(chosen.map(|d| d.unique_id.as_str()), Some("stick"));
    }

    #[test]
    fn stays_on_the_fallback_while_the_preferred_device_is_missing() {
        let devices = [device("obs", "obs-model")];
        assert_eq!(
            device_to_start(&devices, Some("stick"), Some("stick-model"), Some("obs")),
            None
        );
    }

    #[test]
    fn does_nothing_when_already_on_the_preferred_device() {
        let devices = [device("stick", "stick-model")];
        assert_eq!(device_to_start(&devices, Some("stick"), None, Some("stick")), None);
    }

    #[test]
    fn finds_the_stick_again_by_model_after_a_port_change() {
        let devices = [device("obs", "obs-model"), device("stick-port-2", "stick-model")];
        let chosen =
            device_to_start(&devices, Some("stick-port-1"), Some("stick-model"), Some("obs"));
        assert_eq!(chosen.map(|d| d.unique_id.as_str()), Some("stick-port-2"));
    }

    #[test]
    fn never_starts_the_demo_by_itself() {
        let devices = [device(DEMO_DEVICE_ID, "demo-model")];
        assert_eq!(device_to_start(&devices, None, None, None), None);
        assert_eq!(device_to_start(&devices, Some(DEMO_DEVICE_ID), None, None), None);
    }

    #[test]
    fn a_real_device_takes_over_from_the_demo() {
        let devices = [device("stick", "stick-model"), device(DEMO_DEVICE_ID, "demo-model")];
        let chosen = device_to_start(&devices, Some(DEMO_DEVICE_ID), None, Some(DEMO_DEVICE_ID));
        assert_eq!(chosen.map(|d| d.unique_id.as_str()), Some("stick"));
    }

    #[test]
    fn leaves_the_demo_running_when_no_real_device_is_there() {
        let devices = [device(DEMO_DEVICE_ID, "demo-model")];
        assert_eq!(device_to_start(&devices, None, None, Some(DEMO_DEVICE_ID)), None);
    }

    #[test]
    fn parses_uvc_model_id() {
        let ids =
            UsbIds::from_model_id("UVC Camera VendorID_21325 ProductID_8457").expect("ids present");
        assert_eq!(ids.vendor_id, 0x534d);
        assert_eq!(ids.product_id, 0x2109);
        assert!(ids.is_macrosilicon());
        assert_eq!(ids.to_string(), "534d:2109");
    }

    #[test]
    fn parses_windows_device_paths() {
        let path = r"\\?\USB#VID_345F&PID_2133&MI_00#7&1a2b3c&0&0000#{e5323777-f976-4f5b-9b55-b94699c46e44}\global";
        let ids = UsbIds::from_device_path(path).expect("ids present");
        assert_eq!((ids.vendor_id, ids.product_id), (0x345f, 0x2133));
        assert_eq!(UsbIds::from_device_path(r"\\?\display#int3480#4&1835d135&0&uid13424"), None);
    }

    #[test]
    fn other_model_ids_have_no_ids() {
        assert_eq!(UsbIds::from_model_id("iPhone15,3"), None);
        assert_eq!(UsbIds::from_model_id("VendorID_ ProductID_"), None);
    }
}
