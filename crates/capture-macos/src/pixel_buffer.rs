//! A safe, reference-counted handle to a `CVPixelBuffer`.

use std::ffi::c_void;
use std::ptr::NonNull;

use capture_core::FourCc;

use crate::ffi;

/// Number of sample points across and down used for the brightness check
/// and the repeat-frame fingerprint. 16×9 = 144 bytes read per frame.
const SAMPLE_COLUMNS: usize = 16;
const SAMPLE_ROWS: usize = 9;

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

    /// Average brightness and a fingerprint of a sparse grid of luma bytes.
    ///
    /// Used for "is the picture black?" (HDCP) and "did the picture change?"
    /// (game frame rate). Returns `(0, 0)` if the buffer cannot be locked.
    pub fn luma_summary(&self) -> (u8, u64) {
        let raw = self.raw.as_ptr();
        // SAFETY: `raw` is live; a read-only lock is released below on every path.
        let lock_result = unsafe { ffi::CVPixelBufferLockBaseAddress(raw, ffi::LOCK_READ_ONLY) };
        if lock_result != ffi::CV_RETURN_SUCCESS {
            return (0, 0);
        }
        let summary = self.summarise_locked_luma();
        // SAFETY: balanced with the successful lock above.
        unsafe { ffi::CVPixelBufferUnlockBaseAddress(raw, ffi::LOCK_READ_ONLY) };
        summary
    }

    /// Reads the sample grid. Must only be called while the base address is locked.
    fn summarise_locked_luma(&self) -> (u8, u64) {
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
                // Packed 4:2:2 (yuvs): luma is every second byte. Close enough
                // for brightness and change detection.
                (
                    ffi::CVPixelBufferGetBaseAddress(raw),
                    ffi::CVPixelBufferGetBytesPerRow(raw),
                    ffi::CVPixelBufferGetHeight(raw),
                    2,
                )
            }
        };
        if base.is_null() || rows == 0 || bytes_per_row == 0 {
            return (0, 0);
        }
        let width = self.width();
        // The plane holds exactly `rows * bytes_per_row` bytes. A USB device is outside our
        // control, so every read below is checked against this instead of trusting that
        // `width` and the pixel layout agree with the row stride.
        let Some(plane_length) = rows.checked_mul(bytes_per_row) else { return (0, 0) };
        let mut luma_total: u32 = 0;
        // FNV-1a: tiny, fast, and good enough to tell two frames apart.
        let mut fingerprint: u64 = 0xcbf2_9ce4_8422_2325;
        for sample_row in 0..SAMPLE_ROWS {
            let row = (sample_row * 2 + 1) * rows / (SAMPLE_ROWS * 2);
            for sample_column in 0..SAMPLE_COLUMNS {
                let column = (sample_column * 2 + 1) * width / (SAMPLE_COLUMNS * 2);
                let column_offset = column * bytes_per_pixel;
                let offset = row * bytes_per_row + column_offset;
                // An unexpected layout (stride narrower than the width suggests) would
                // otherwise read past the plane; skip such samples instead.
                if column_offset >= bytes_per_row || offset >= plane_length {
                    continue;
                }
                // SAFETY: the check above keeps `offset` inside the locked plane of
                // `plane_length` bytes starting at `base`.
                let value = unsafe { *base.cast::<u8>().add(offset) };
                luma_total += u32::from(value);
                fingerprint = (fingerprint ^ u64::from(value)).wrapping_mul(0x0100_0000_01b3);
            }
        }
        let sample_count = (SAMPLE_ROWS * SAMPLE_COLUMNS) as u32;
        let mean = u8::try_from(luma_total / sample_count).unwrap_or(u8::MAX);
        (mean, fingerprint)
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
