//! A captured NV12 picture held in ordinary memory.
//!
//! On macOS frames stay in GPU-ready `CVPixelBuffer`s and are never copied. Where a capture
//! API hands out frames in ordinary memory (Windows), each frame is copied once into this
//! type, and the app's video surface uploads its two planes to the graphics card, which turns
//! them into RGB while drawing (D-018).
//!
//! The picture keeps the sample values the device or decoder produced, in either
//! [`ColourRange`]; the video surface stretches video range to full.

use std::sync::Arc;

use crate::{ColourRange, FourCc, LumaPlane, LumaSummary};

/// Summary used for a frame whose bytes cannot be read: treat it as a picture that changed,
/// so a broken frame never reads as "no picture".
const UNREADABLE_FRAME: LumaSummary = LumaSummary { is_blank: false, fingerprint: 0 };

/// Every how many pixels, across and down, [`Nv12Image::is_new_picture_after`] looks. For
/// 1080p that is about 130,000 samples, well under a millisecond.
const CHANGE_SAMPLE_STEP: usize = 4;

/// Mean brightness change, in tenths of a level, above which a picture is new rather than a
/// repeat. A capture stick's repeats of a picture are not byte-identical: on an MS2130 they
/// differed by up to about 0.9 levels, while new pictures of a moving game usually differed by
/// more than 1.5. A very small change therefore counts as a repeat.
const REPEAT_LIMIT_TENTHS: u64 = 12;

/// An NV12 picture with tightly packed planes: `width * height` luma bytes, then
/// `width * height / 2` bytes of interleaved Cb, Cr pairs. Cloning only bumps a reference
/// count, so the UI and the capture thread can share it.
#[derive(Clone)]
pub struct Nv12Image {
    width: usize,
    height: usize,
    bytes: Arc<[u8]>,
    colour_range: ColourRange,
}

impl Nv12Image {
    /// Number of bytes a `width` × `height` picture needs.
    pub fn byte_length(width: usize, height: usize) -> usize {
        width * height + width * height.div_ceil(2)
    }

    /// Wraps `bytes` laid out as described on the type, as a full-range picture (see
    /// [`Self::with_colour_range`]). Returns `None` when the size is odd (NV12 needs even
    /// sizes) or `bytes` has the wrong length.
    pub fn new(width: usize, height: usize, bytes: Arc<[u8]>) -> Option<Self> {
        let is_even = width.is_multiple_of(2) && height.is_multiple_of(2);
        if !is_even || width == 0 || bytes.len() != Self::byte_length(width, height) {
            return None;
        }
        Some(Self { width, height, bytes, colour_range: ColourRange::Full })
    }

    /// States which range the picture's samples use. The bytes stay as they are.
    #[must_use]
    pub fn with_colour_range(mut self, colour_range: ColourRange) -> Self {
        self.colour_range = colour_range;
        self
    }

    /// Copies a picture out of a capture buffer whose rows are `pitch` bytes apart (padding
    /// included) and whose chroma plane starts after `plane_rows` luma rows. Decoders often
    /// pad 1080 to 1088 rows; only the first `height` rows are kept. Returns `None` when the
    /// numbers do not fit inside `source`, so an odd buffer can never cause a bad read.
    pub fn copy_from_strided(
        width: usize,
        height: usize,
        pitch: usize,
        plane_rows: usize,
        source: &[u8],
    ) -> Option<Self> {
        if pitch < width || plane_rows < height {
            return None;
        }
        let chroma_start = pitch.checked_mul(plane_rows)?;
        let chroma_end = chroma_start.checked_add(pitch.checked_mul(height / 2)?)?;
        if source.len() < chroma_end {
            return None;
        }
        let mut bytes = Vec::with_capacity(Self::byte_length(width, height));
        let luma_rows = source[..chroma_start].chunks(pitch).take(height);
        let chroma_rows = source[chroma_start..chroma_end].chunks(pitch);
        for row in luma_rows.chain(chroma_rows) {
            bytes.extend_from_slice(&row[..width]);
        }
        Self::new(width, height, bytes.into())
    }

    /// Width in pixels.
    pub fn width(&self) -> usize {
        self.width
    }

    /// Height in pixels.
    pub fn height(&self) -> usize {
        self.height
    }

    /// Which range the picture's samples use.
    pub fn colour_range(&self) -> ColourRange {
        self.colour_range
    }

    /// Both planes in one buffer, luma first. A new reference to the picture's own memory,
    /// for handing to a renderer without copying.
    pub fn shared_bytes(&self) -> Arc<[u8]> {
        Arc::clone(&self.bytes)
    }

    /// `420f` or `420v` by colour range; matches `CVPixelBuffer::pixel_format` on macOS.
    pub fn pixel_format(&self) -> FourCc {
        self.colour_range.pixel_format()
    }

    /// Luma plane bytes.
    pub fn luma(&self) -> &[u8] {
        &self.bytes[..self.width * self.height]
    }

    /// Interleaved Cb, Cr bytes, one pair per 2×2 block of pixels.
    pub fn chroma(&self) -> &[u8] {
        &self.bytes[self.width * self.height..]
    }

    /// Whether this picture shows something else than `earlier`, as opposed to being the
    /// source's repeat of it. Compares brightness at a grid of pixels, allowing for the noise
    /// between a capture stick's repeats. A picture of another size is always new.
    pub fn is_new_picture_after(&self, earlier: &Nv12Image) -> bool {
        if (self.width, self.height) != (earlier.width, earlier.height) {
            return true;
        }
        let rows = self.luma().chunks(self.width).step_by(CHANGE_SAMPLE_STEP);
        let earlier_rows = earlier.luma().chunks(self.width).step_by(CHANGE_SAMPLE_STEP);
        let mut total_change = 0_u64;
        let mut sample_count = 0_u64;
        for (row, earlier_row) in rows.zip(earlier_rows) {
            let samples = row.iter().step_by(CHANGE_SAMPLE_STEP);
            for (&luma, &before) in samples.zip(earlier_row.iter().step_by(CHANGE_SAMPLE_STEP)) {
                total_change += u64::from(luma.abs_diff(before));
                sample_count += 1;
            }
        }
        total_change * 10 > sample_count * REPEAT_LIMIT_TENTHS
    }

    /// Whether the picture is black, and its change fingerprint (see [`LumaPlane`]).
    pub fn luma_summary(&self) -> LumaSummary {
        let black_limit = self.colour_range.blank_luma_max();
        LumaPlane::new(self.luma(), self.width, self.height, self.width, 1)
            .map_or(UNREADABLE_FRAME, |plane| plane.with_blank_luma_max(black_limit).summarise())
    }
}

impl std::fmt::Debug for Nv12Image {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Nv12Image")
            .field("width", &self.width)
            .field("height", &self.height)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 2×2 picture of one colour.
    fn solid(luma: u8, cb: u8, cr: u8) -> Nv12Image {
        let bytes: Arc<[u8]> = vec![luma, luma, luma, luma, cb, cr].into();
        Nv12Image::new(2, 2, bytes).expect("valid 2×2 picture")
    }

    #[test]
    fn the_pixel_format_names_the_range() {
        let full = solid(0, 128, 128);
        assert_eq!(full.pixel_format(), FourCc::NV12_FULL_RANGE);
        let video = full.with_colour_range(ColourRange::Video);
        assert_eq!(video.pixel_format(), FourCc::NV12_VIDEO_RANGE);
    }

    #[test]
    fn video_range_black_has_the_same_margin_as_full_range() {
        let noisy_black = solid(30, 128, 128);
        assert!(!noisy_black.luma_summary().is_blank);
        assert!(noisy_black.with_colour_range(ColourRange::Video).luma_summary().is_blank);
    }

    #[test]
    fn strided_buffers_drop_padding_columns_and_rows() {
        // 2×2 picture, pitch 4, plane padded to 4 rows: luma rows then one chroma row.
        let source = [
            1, 2, 0, 0, // luma row 0
            3, 4, 0, 0, // luma row 1
            9, 9, 9, 9, // padding row
            9, 9, 9, 9, // padding row
            5, 6, 0, 0, // chroma row 0
        ];
        let image = Nv12Image::copy_from_strided(2, 2, 4, 4, &source).expect("fits");
        assert_eq!(image.luma(), &[1, 2, 3, 4]);
        assert_eq!(image.chroma(), &[5, 6]);
        assert!(Nv12Image::copy_from_strided(2, 2, 4, 4, &source[..18]).is_none());
        assert!(Nv12Image::copy_from_strided(2, 2, 1, 4, &source).is_none());
    }

    #[test]
    fn shared_bytes_are_the_picture_itself() {
        let picture = solid(7, 128, 129);
        let bytes = picture.shared_bytes();
        assert_eq!(&bytes[..], [7, 7, 7, 7, 128, 129]);
        assert!(std::ptr::eq(bytes.as_ptr(), picture.luma().as_ptr()));
    }

    /// A 40×40 grey picture with every luma byte set by `luma_at(index)`.
    fn grey(luma_at: impl Fn(usize) -> u8) -> Nv12Image {
        let mut bytes: Vec<u8> = (0..40 * 40).map(luma_at).collect();
        bytes.resize(Nv12Image::byte_length(40, 40), 128);
        Nv12Image::new(40, 40, bytes.into()).expect("valid 40×40 picture")
    }

    #[test]
    fn noise_of_one_level_is_a_repeat() {
        let picture = grey(|_| 100);
        assert!(!picture.is_new_picture_after(&picture));
        assert!(!grey(|_| 101).is_new_picture_after(&picture));
    }

    #[test]
    fn a_visible_change_is_a_new_picture() {
        let picture = grey(|_| 100);
        assert!(grey(|_| 102).is_new_picture_after(&picture));
        // A tenth of the picture changing a lot is enough.
        assert!(grey(|index| if index < 160 { 220 } else { 100 }).is_new_picture_after(&picture));
    }

    #[test]
    fn another_size_is_a_new_picture() {
        assert!(grey(|_| 100).is_new_picture_after(&solid(100, 128, 128)));
    }

    #[test]
    fn bad_sizes_are_refused() {
        assert!(Nv12Image::new(3, 2, vec![0; 9].into()).is_none());
        assert!(Nv12Image::new(2, 2, vec![0; 5].into()).is_none());
        assert!(Nv12Image::new(0, 0, Vec::new().into()).is_none());
    }

    #[test]
    fn a_black_picture_is_blank() {
        assert!(solid(0, 128, 128).luma_summary().is_blank);
        assert!(!solid(200, 128, 128).luma_summary().is_blank);
    }
}
