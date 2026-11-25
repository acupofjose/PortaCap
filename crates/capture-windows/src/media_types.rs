//! Opening a device's source reader and reading its native media types.

use capture_core::{CaptureError, FourCc, NativeMediaType};
use windows::Win32::Foundation::E_ACCESSDENIED;
use windows::Win32::Media::MediaFoundation::{
    IMFActivate, IMFAttributes, IMFMediaSource, IMFMediaType, IMFSourceReader, MF_E_NO_MORE_TYPES,
    MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_SUBTYPE,
    MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, MF_SOURCE_READER_FIRST_VIDEO_STREAM,
    MFCreateAttributes, MFCreateSourceReaderFromMediaSource,
};

/// The stream index the source reader uses for "the first video stream".
pub(crate) const FIRST_VIDEO_STREAM: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

/// A device opened for reading: its media source and a source reader on it.
pub(crate) struct OpenedSource {
    /// The device's media source. Shutting it down ends the device's use by this app.
    pub(crate) source: IMFMediaSource,
    /// Reads decoded and converted frames from `source`.
    pub(crate) reader: IMFSourceReader,
}

impl OpenedSource {
    /// Opens the device behind `activation`. The reader may decode and convert (MJPEG or
    /// YUY2 to NV12), so the app can always ask for NV12.
    ///
    /// # Errors
    /// [`CaptureError::PermissionDenied`] when Windows' camera privacy setting blocks desktop
    /// apps; [`CaptureError::SessionSetupFailed`] for other failures (device in use, gone).
    pub(crate) fn open(activation: &IMFActivate) -> Result<Self, CaptureError> {
        // SAFETY: `activation` is a live activation object from `MFEnumDeviceSources`.
        let source: IMFMediaSource =
            unsafe { activation.ActivateObject() }.map_err(|error| open_error(&error))?;
        let reader = create_reader(&source).map_err(|error| open_error(&error))?;
        Ok(Self { source, reader })
    }

    /// Releases the device so other apps (or a later start) can use it.
    pub(crate) fn shut_down(self, activation: &IMFActivate) {
        // SAFETY: both objects are live; shutting down twice is harmless (it returns an error
        // that is ignored).
        unsafe {
            let _ = self.source.Shutdown();
            let _ = activation.ShutdownObject();
        }
    }
}

fn create_reader(source: &IMFMediaSource) -> windows::core::Result<IMFSourceReader> {
    let mut attributes: Option<IMFAttributes> = None;
    // SAFETY: valid out pointer.
    unsafe { MFCreateAttributes(&raw mut attributes, 1)? };
    let attributes = attributes.ok_or_else(windows::core::Error::empty)?;
    // SAFETY: valid static key. Advanced processing lets the reader decode MJPEG and
    // convert to NV12, and keeps the conversion on the GPU where it can.
    unsafe { attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)? };
    // SAFETY: `source` and `attributes` are live.
    unsafe { MFCreateSourceReaderFromMediaSource(source, &attributes) }
}

/// Maps "access denied" (camera privacy setting) to the permission error the app explains.
fn open_error(error: &windows::core::Error) -> CaptureError {
    if error.code() == E_ACCESSDENIED {
        return CaptureError::PermissionDenied;
    }
    CaptureError::SessionSetupFailed { reason: error.message() }
}

/// Every native media type of the reader's first video stream, in device order. Types
/// without a size or frame rate are left out.
pub(crate) fn native_media_types(reader: &IMFSourceReader) -> Vec<NativeMediaType> {
    let mut types = Vec::new();
    for index in 0_u32.. {
        // SAFETY: `reader` is live; an index past the end returns MF_E_NO_MORE_TYPES.
        match unsafe { reader.GetNativeMediaType(FIRST_VIDEO_STREAM, index) } {
            Ok(media_type) => types.extend(describe_media_type(index, &media_type)),
            Err(error) if error.code() == MF_E_NO_MORE_TYPES => break,
            Err(error) => {
                tracing::warn!(%error, index, "cannot read a native media type");
                break;
            }
        }
    }
    types
}

/// Reads subtype, frame size and frame rate of one media type.
pub(crate) fn describe_media_type(
    index: u32,
    media_type: &IMFMediaType,
) -> Option<NativeMediaType> {
    // SAFETY: `media_type` is live; the keys are valid statics; missing keys return errors.
    let (subtype, size, rate) = unsafe {
        (
            media_type.GetGUID(&MF_MT_SUBTYPE).ok()?,
            media_type.GetUINT64(&MF_MT_FRAME_SIZE).ok()?,
            media_type.GetUINT64(&MF_MT_FRAME_RATE).ok()?,
        )
    };
    let (width, height) = NativeMediaType::unpack(size);
    let (frame_rate_numerator, frame_rate_denominator) = NativeMediaType::unpack(rate);
    Some(NativeMediaType {
        index,
        pixel_format: FourCc::from_media_foundation_subtype(subtype.data1),
        width,
        height,
        frame_rate_numerator,
        frame_rate_denominator,
    })
}
