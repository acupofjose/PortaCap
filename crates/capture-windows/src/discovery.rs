//! Finds video capture devices with Media Foundation and reads the modes they offer.
//!
//! Every function here blocks while Windows talks to the hardware. Call them from a
//! background thread.

use capture_core::{CaptureDevice, CaptureError, UsbIds, VideoMode, video_modes_from_native_types};
use windows::Win32::Media::MediaFoundation::{
    IMFActivate, IMFAttributes, MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME,
    MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
    MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK, MFCreateAttributes,
    MFEnumDeviceSources,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::core::{GUID, PWSTR};

use crate::com_thread::ComThread;
use crate::media_types::{OpenedSource, native_media_types};

/// Lists video capture devices (capture sticks, webcams). Empty if Media Foundation fails;
/// the reason is logged.
pub fn list_video_devices() -> Vec<CaptureDevice> {
    let _com = match ComThread::enter() {
        Ok(com) => com,
        Err(error) => {
            tracing::warn!(%error, "cannot list capture devices");
            return Vec::new();
        }
    };
    match video_sources() {
        Ok(sources) => sources.iter().filter_map(describe).collect(),
        Err(error) => {
            tracing::warn!(%error, "listing capture devices failed");
            Vec::new()
        }
    }
}

/// Lists the video modes of the device with `unique_id` (its device path), or `None` if it
/// is not connected or cannot be opened.
pub fn find_video_device_modes(unique_id: &str) -> Option<Vec<VideoMode>> {
    let _com = ComThread::enter().ok()?;
    let activation = find_activation(unique_id).ok()??;
    let source = OpenedSource::open(&activation, None)
        .inspect_err(|error| tracing::warn!(%error, device = unique_id, "cannot open device"))
        .ok()?;
    let modes = video_modes_from_native_types(&native_media_types(&source.reader));
    source.shut_down(&activation);
    Some(modes)
}

/// The activation object of the device with `unique_id`, if it is connected.
///
/// # Errors
/// If Media Foundation cannot list devices.
pub(crate) fn find_activation(unique_id: &str) -> Result<Option<IMFActivate>, CaptureError> {
    let sources = video_sources().map_err(|error| CaptureError::SessionSetupFailed {
        reason: format!("cannot list capture devices: {error}"),
    })?;
    Ok(sources.into_iter().find(|source| {
        allocated_string(source, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK)
            .is_some_and(|path| path.eq_ignore_ascii_case(unique_id))
    }))
}

/// Every video capture source Media Foundation sees now.
fn video_sources() -> windows::core::Result<Vec<IMFActivate>> {
    let mut attributes: Option<IMFAttributes> = None;
    // SAFETY: `attributes` is a valid out pointer; one attribute is set below.
    unsafe { MFCreateAttributes(&raw mut attributes, 1)? };
    let attributes = attributes.ok_or_else(windows::core::Error::empty)?;
    // SAFETY: both GUIDs are valid statics.
    unsafe {
        attributes.SetGUID(
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
        )?;
    }
    let mut array: *mut Option<IMFActivate> = std::ptr::null_mut();
    let mut count = 0_u32;
    // SAFETY: valid out pointers. On success `array` holds `count` objects whose references
    // we now own, in memory we must free with `CoTaskMemFree`.
    unsafe { MFEnumDeviceSources(&attributes, &raw mut array, &raw mut count)? };
    if array.is_null() {
        return Ok(Vec::new());
    }
    // SAFETY: `array` is non-null and holds `count` initialized entries (see above). Taking
    // each `Option` moves its reference into our `Vec`, leaving `None` behind.
    let sources = unsafe { std::slice::from_raw_parts_mut(array, count as usize) }
        .iter_mut()
        .filter_map(Option::take)
        .collect();
    // SAFETY: frees the array Media Foundation allocated; its entries were moved out above.
    unsafe { CoTaskMemFree(Some(array.cast_const().cast())) };
    Ok(sources)
}

/// The device as the rest of the app sees it. `None` without a device path.
fn describe(source: &IMFActivate) -> Option<CaptureDevice> {
    let path = allocated_string(source, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK)?;
    let name = allocated_string(source, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME)
        .unwrap_or_else(|| "Video capture device".to_string());
    let usb_ids = UsbIds::from_device_path(&path);
    // The model id must survive a move to another USB port (the device path changes), so it
    // is the name plus the USB ids rather than the path.
    let model_id = usb_ids.map_or_else(|| name.clone(), |ids| format!("{name} {ids}"));
    Some(CaptureDevice { unique_id: path, model_id, name, manufacturer: String::new(), usb_ids })
}

/// A string attribute of `source`, or `None` if it is missing.
fn allocated_string(source: &IMFActivate, key: &GUID) -> Option<String> {
    let mut text = PWSTR::null();
    let mut length = 0_u32;
    // SAFETY: valid out pointers; on success `text` is a NUL-terminated string allocated
    // with `CoTaskMemAlloc`, freed below.
    unsafe { source.GetAllocatedString(key, &raw mut text, &raw mut length) }.ok()?;
    // SAFETY: `text` is the valid string returned above.
    let value = unsafe { text.to_string() }.ok();
    // SAFETY: frees the string `GetAllocatedString` allocated, exactly once.
    unsafe { CoTaskMemFree(Some(text.0.cast_const().cast())) };
    value
}
