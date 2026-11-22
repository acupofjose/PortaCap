//! Turns `AVCaptureDevice.formats` into [`VideoMode`]s.

use capture_core::{FourCc, FrameDuration, FrameRateRange, VideoMode};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol};
use objc2_av_foundation::{AVCaptureDevice, AVCaptureDeviceFormat, AVFrameRateRange};
use objc2_core_media::{CMFormatDescription, CMTime};

use crate::ffi;

/// Every video mode the device advertises, in AVFoundation's order. The
/// `index` of each mode is its position in `device.formats`.
pub(crate) fn video_modes(device: &AVCaptureDevice) -> Vec<VideoMode> {
    // SAFETY: plain property read.
    let formats = unsafe { device.formats() };
    formats.iter().enumerate().map(|(index, format)| describe_format(index, &format)).collect()
}

/// The format object at `index`, for locking it as the active format.
pub(crate) fn format_at(
    device: &AVCaptureDevice,
    index: usize,
) -> Option<Retained<AVCaptureDeviceFormat>> {
    // SAFETY: plain property read.
    let formats = unsafe { device.formats() };
    formats.iter().nth(index)
}

/// The frame-rate range object of `format` whose shortest frame duration is
/// exactly `wanted`. We hand AVFoundation back its *own* `CMTime` rather than
/// building one, because a value even slightly outside the advertised range
/// raises an Objective-C exception, which would abort the app.
pub(crate) fn frame_rate_range_matching(
    format: &AVCaptureDeviceFormat,
    wanted: FrameDuration,
) -> Option<Retained<AVFrameRateRange>> {
    // SAFETY: plain property read.
    let ranges = unsafe { format.videoSupportedFrameRateRanges() };
    ranges.iter().find(|range| {
        // SAFETY: plain property read.
        frame_duration(unsafe { range.minFrameDuration() }) == wanted
    })
}

/// The mode the device is using right now, and its current frame rate.
pub(crate) fn active_mode(device: &AVCaptureDevice) -> Option<(VideoMode, f64)> {
    // SAFETY: plain property reads.
    let (active_format, active_duration) =
        unsafe { (device.activeFormat(), device.activeVideoMinFrameDuration()) };
    // SAFETY: plain property read.
    let formats = unsafe { device.formats() };
    let active_object: &AnyObject = &active_format;
    let index = formats.iter().position(|format| format.isEqual(Some(active_object)))?;
    let fps = frame_duration(active_duration).frames_per_second().unwrap_or(0.0);
    Some((describe_format(index, &active_format), fps))
}

fn describe_format(index: usize, format: &AVCaptureDeviceFormat) -> VideoMode {
    // SAFETY: plain property read.
    let description = unsafe { format.formatDescription() };
    let (width, height, pixel_format) = read_description(&description);
    // SAFETY: plain property read.
    let ranges = unsafe { format.videoSupportedFrameRateRanges() };
    let frame_rate_ranges = ranges.iter().map(|range| describe_range(&range)).collect();
    VideoMode { index, width, height, pixel_format, frame_rate_ranges }
}

fn read_description(description: &CMFormatDescription) -> (u32, u32, FourCc) {
    let raw = std::ptr::from_ref(description).cast::<std::ffi::c_void>();
    // SAFETY: `raw` is a live video CMFormatDescription owned by the format
    // object for the duration of this call.
    let (dimensions, subtype) = unsafe {
        (
            ffi::CMVideoFormatDescriptionGetDimensions(raw),
            ffi::CMFormatDescriptionGetMediaSubType(raw),
        )
    };
    let width = u32::try_from(dimensions.width).unwrap_or(0);
    let height = u32::try_from(dimensions.height).unwrap_or(0);
    (width, height, FourCc(subtype))
}

fn describe_range(range: &AVFrameRateRange) -> FrameRateRange {
    // SAFETY: plain property reads.
    unsafe {
        FrameRateRange {
            min_fps: range.minFrameRate(),
            max_fps: range.maxFrameRate(),
            min_frame_duration: frame_duration(range.minFrameDuration()),
            max_frame_duration: frame_duration(range.maxFrameDuration()),
        }
    }
}

fn frame_duration(time: CMTime) -> FrameDuration {
    FrameDuration { value: time.value, timescale: time.timescale }
}
