//! Copying the NV12 picture out of a Media Foundation sample buffer.

use capture_core::Nv12Image;
use windows::Win32::Media::MediaFoundation::{
    IMF2DBuffer2, IMFMediaBuffer, MF2DBuffer_LockFlags_Read,
};
use windows::core::Interface;

/// Where the picture sits inside a buffer.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PictureLayout {
    /// Picture width in pixels.
    pub(crate) width: usize,
    /// Picture height in pixels.
    pub(crate) height: usize,
    /// Rows in the buffer's luma plane; decoders may pad (1080 → 1088).
    pub(crate) plane_rows: usize,
}

/// A copy of the picture in `buffer`, without the padding after its rows. `None` if the buffer
/// is not a top-down 2D buffer or is too small for `layout`.
///
/// The length of the locked memory has to come from `Lock2DSize`. `GetContiguousLength` counts
/// no row padding, so for widths whose rows are padded (800 to 832 bytes) it is too short and
/// every frame was refused (seen on an MS2130 at 800×600 and 1360×768).
/// <https://learn.microsoft.com/en-us/windows/win32/api/mfobjects/nf-mfobjects-imf2dbuffer2-lock2dsize>
pub(crate) fn copy_picture(buffer: &IMFMediaBuffer, layout: PictureLayout) -> Option<Nv12Image> {
    let buffer: IMF2DBuffer2 = buffer.cast().ok()?;
    let mut first_row: *mut u8 = std::ptr::null_mut();
    let mut pitch = 0_i32;
    let mut start: *mut u8 = std::ptr::null_mut();
    let mut length = 0_u32;
    // SAFETY: valid out pointers; unlocked below on every path.
    unsafe {
        buffer.Lock2DSize(
            MF2DBuffer_LockFlags_Read,
            &raw mut first_row,
            &raw mut pitch,
            &raw mut start,
            &raw mut length,
        )
    }
    .ok()?;
    // The first row may begin inside the locked memory; only what follows it is the picture.
    let readable = first_row
        .addr()
        .checked_sub(start.addr())
        .and_then(|offset| (length as usize).checked_sub(offset));
    // NV12 is always top-down; a negative pitch would mean a bottom-up RGB buffer.
    let image = match (usize::try_from(pitch), readable) {
        (Ok(pitch), Some(readable)) if !first_row.is_null() => {
            // SAFETY: the buffer is locked, so the `length` bytes from `start` stay readable
            // and unwritten, and `readable` ends where they do. The slice is dropped before
            // the unlock. `copy_from_strided` checks every row it reads lies inside it.
            let bytes = unsafe { std::slice::from_raw_parts(first_row.cast_const(), readable) };
            let PictureLayout { width, height, plane_rows } = layout;
            Nv12Image::copy_from_strided(width, height, pitch, plane_rows, bytes)
        }
        _ => None,
    };
    // SAFETY: balances the successful `Lock2DSize` above.
    let _ = unsafe { buffer.Unlock2D() };
    image
}

#[cfg(test)]
mod tests {
    use windows::Win32::Media::MediaFoundation::{
        MF2DBuffer_LockFlags_Write, MFCreate2DMediaBuffer,
    };

    use super::*;
    use crate::com_thread::ComThread;

    const LUMA: u8 = 10;
    const CHROMA: u8 = 200;

    /// A buffer as Media Foundation lays it out, with its luma and chroma rows filled in.
    /// Returns it with the distance between its rows.
    fn filled_buffer(width: u32, height: u32) -> (IMFMediaBuffer, usize) {
        let nv12 = u32::from_le_bytes(*b"NV12");
        // SAFETY: no pointers are passed; the result is a new buffer.
        let buffer = unsafe { MFCreate2DMediaBuffer(width, height, nv12, false) }.expect("buffer");
        let sized: IMF2DBuffer2 = buffer.cast().expect("a 2D buffer");
        let (mut first_row, mut start) = (std::ptr::null_mut(), std::ptr::null_mut());
        let (mut pitch, mut length) = (0_i32, 0_u32);
        // SAFETY: valid out pointers; unlocked below.
        unsafe {
            sized.Lock2DSize(
                MF2DBuffer_LockFlags_Write,
                &raw mut first_row,
                &raw mut pitch,
                &raw mut start,
                &raw mut length,
            )
        }
        .expect("lock");
        let pitch = usize::try_from(pitch).expect("top-down");
        let luma_length = pitch * height as usize;
        // SAFETY: an NV12 buffer holds `height` luma rows and half as many chroma rows, each
        // `pitch` bytes apart, writable while locked.
        unsafe {
            std::ptr::write_bytes(first_row, LUMA, luma_length);
            std::ptr::write_bytes(first_row.add(luma_length), CHROMA, luma_length / 2);
        }
        // SAFETY: balances the lock above.
        unsafe { sized.Unlock2D() }.expect("unlock");
        (buffer, pitch)
    }

    #[test]
    fn padded_and_unpadded_rows_are_both_copied() {
        let _com = ComThread::enter().expect("Media Foundation");
        // The stick's two padded sizes, and one whose rows need no padding.
        for (width, height) in [(800_u32, 600_u32), (1360, 768), (1920, 1080)] {
            let (buffer, pitch) = filled_buffer(width, height);
            assert_eq!(pitch > width as usize, width != 1920, "{width}: pitch {pitch}");
            let layout = PictureLayout {
                width: width as usize,
                height: height as usize,
                plane_rows: height as usize,
            };
            let image = copy_picture(&buffer, layout).expect("a picture");
            assert!(image.luma().iter().all(|&byte| byte == LUMA), "{width}: luma");
            assert!(image.chroma().iter().all(|&byte| byte == CHROMA), "{width}: chroma");
        }
    }

    #[test]
    fn a_layout_larger_than_the_buffer_is_refused() {
        let _com = ComThread::enter().expect("Media Foundation");
        let (buffer, _) = filled_buffer(800, 600);
        let layout = PictureLayout { width: 800, height: 600, plane_rows: 700 };
        assert!(copy_picture(&buffer, layout).is_none());
    }
}
