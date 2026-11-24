//! A safe, reference-counted handle to a `CVPixelBuffer`.

use std::ffi::c_void;
use std::ptr::NonNull;

use capture_core::{FourCc, LumaPlane, LumaSummary};

use crate::ffi;

/// Returned when a frame cannot be read: not blank (so a read failure never triggers the
/// "no picture" help) and a fingerprint of zero.
const UNREADABLE_FRAME: LumaSummary = LumaSummary { is_blank: false, fingerprint: 0 };

/// An owned reference to a `CVPixelBuffer`. Cloning retains, dropping releases.
pub struct PixelBuffer {
    raw: NonNull<c_void>,
}

// SAFETY: CoreFoundation reference counting is thread-safe, and we only ever
// read pixel data (under a read-only lock). The capture queue hands buffers to
// the UI thread, which is exactly how AVFoundation expects them to be used.
unsafe impl Send for PixelBuffer {}
// SAFETY: see above; all methods take `&self` and only read.
unsafe impl Sync for PixelBuffer {}

impl PixelBuffer {
    /// Retains `raw` and wraps it. Returns `None` for a null pointer.
    ///
    /// # Safety
    /// `raw` must be null or point to a valid `CVPixelBuffer`.
    pub(crate) unsafe fn retain_from_raw(raw: *mut c_void) -> Option<Self> {
        let raw = NonNull::new(raw)?;
        // SAFETY: the caller guarantees `raw` is a live CVPixelBuffer.
        unsafe { ffi::CFRetain(raw.as_ptr()) };
        Some(Self { raw })
    }

    /// Wraps a pointer that is already retained (+1), such as the output of
    /// `CVPixelBufferCreate`. Returns `None` for a null pointer.
    ///
    /// # Safety
    /// `raw` must be null or a `CVPixelBuffer` whose +1 reference we now own.
    pub(crate) unsafe fn adopt_retained(raw: *mut c_void) -> Option<Self> {
        NonNull::new(raw).map(|raw| Self { raw })
    }

    /// The raw `CVPixelBufferRef`, for handing to GPUI. Still owned by `self`;
    /// the receiver must retain it if it keeps it.
    pub fn as_raw(&self) -> *mut c_void {
        self.raw.as_ptr()
    }

    /// Width in pixels.
    pub fn width(&self) -> usize {
        // SAFETY: `self.raw` is a live, retained CVPixelBuffer.
        unsafe { ffi::CVPixelBufferGetWidth(self.raw.as_ptr()) }
    }

    /// Height in pixels.
    pub fn height(&self) -> usize {
        // SAFETY: as above.
        unsafe { ffi::CVPixelBufferGetHeight(self.raw.as_ptr()) }
    }

    /// Pixel format code, e.g. `420f`.
    pub fn pixel_format(&self) -> FourCc {
        // SAFETY: as above.
        FourCc(unsafe { ffi::CVPixelBufferGetPixelFormatType(self.raw.as_ptr()) })
    }

    /// Whether the whole picture is black, and a fingerprint for spotting repeated frames.
    ///
    /// Used for "is there a picture?" (HDCP, sleeping console) and "did the picture
    /// change?" (game frame rate). The scan itself is safe code in `capture_core`; this
    /// only lends it the locked luma bytes. Unreadable frames count as not blank.
    pub fn luma_summary(&self) -> LumaSummary {
        let raw = self.raw.as_ptr();
        // SAFETY: `raw` is live; a read-only lock is released below on every path.
        let lock_result = unsafe { ffi::CVPixelBufferLockBaseAddress(raw, ffi::LOCK_READ_ONLY) };
        if lock_result != ffi::CV_RETURN_SUCCESS {
            return UNREADABLE_FRAME;
        }
        let summary = self.summarise_locked_luma();
        // SAFETY: balanced with the successful lock above.
        unsafe { ffi::CVPixelBufferUnlockBaseAddress(raw, ffi::LOCK_READ_ONLY) };
        summary
    }

    /// Reads the luma plane. Must only be called while the base address is locked.
    fn summarise_locked_luma(&self) -> LumaSummary {
        let raw = self.raw.as_ptr();
        // SAFETY: the buffer is locked by our caller, so the plane pointers and
        // sizes are valid until it unlocks.
        let (base, bytes_per_row, rows, bytes_per_pixel) = unsafe {
            if ffi::CVPixelBufferIsPlanar(raw) != 0 {
                (
                    ffi::CVPixelBufferGetBaseAddressOfPlane(raw, 0),
                    ffi::CVPixelBufferGetBytesPerRowOfPlane(raw, 0),
                    ffi::CVPixelBufferGetHeightOfPlane(raw, 0),
                    1,
                )
            } else {
                // Packed 4:2:2 (yuvs): luma is every second byte. Our output is always
                // NV12, so this path only matters for odd devices.
                (
                    ffi::CVPixelBufferGetBaseAddress(raw),
                    ffi::CVPixelBufferGetBytesPerRow(raw),
                    ffi::CVPixelBufferGetHeight(raw),
                    2,
                )
            }
        };
        let Some(plane_length) = rows.checked_mul(bytes_per_row) else { return UNREADABLE_FRAME };
        if base.is_null() || plane_length == 0 {
            return UNREADABLE_FRAME;
        }
        // SAFETY: while locked, CoreVideo guarantees `rows * bytes_per_row` readable bytes
        // at `base`, and the read-only lock means nobody writes them while we look. The
        // slice does not outlive this function, which runs before the unlock.
        let bytes = unsafe { std::slice::from_raw_parts(base.cast::<u8>(), plane_length) };
        // `LumaPlane::new` refuses a width that does not fit the stride, so a device
        // reporting an odd layout cannot make the scan read past the plane.
        LumaPlane::new(bytes, bytes_per_row, rows, self.width(), bytes_per_pixel)
            .map_or(UNREADABLE_FRAME, |plane| plane.summarise())
    }
}

impl Clone for PixelBuffer {
    fn clone(&self) -> Self {
        // SAFETY: `self.raw` is live; the extra retain is released by the clone's Drop.
        unsafe { ffi::CFRetain(self.raw.as_ptr()) };
        Self { raw: self.raw }
    }
}

impl Drop for PixelBuffer {
    fn drop(&mut self) {
        // SAFETY: balances the retain taken when this handle was created.
        unsafe { ffi::CFRelease(self.raw.as_ptr()) };
    }
}

impl std::fmt::Debug for PixelBuffer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PixelBuffer")
            .field("width", &self.width())
            .field("height", &self.height())
            .field("pixel_format", &self.pixel_format())
            .finish()
    }
}
