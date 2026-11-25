//! A captured NV12 picture held in ordinary memory, and its conversion to BGRA.
//!
//! On macOS frames stay in GPU-ready `CVPixelBuffer`s and are never copied. Where GPUI has no
//! NV12 video surface (Windows, for now), a frame is drawn as an image instead: GPUI images
//! are BGRA, so the frame is converted on the CPU. That is a full copy per frame, about 8 MB
//! for 1080p, which is acceptable at 60 fps and the reason a GPU path is planned (D-018).

use std::sync::Arc;

use crate::{FourCc, LumaPlane, LumaSummary};

/// Summary used for a frame whose bytes cannot be read: treat it as a picture that changed,
/// so a broken frame never reads as "no picture".
const UNREADABLE_FRAME: LumaSummary = LumaSummary { is_blank: false, fingerprint: 0 };

/// Fixed-point (16 fractional bits) BT.601 full-range coefficients. They match GPUI's Metal
/// video shader, so a picture looks the same on every platform.
const CR_TO_RED: i32 = 91_881; // 1.4020
const CB_TO_GREEN: i32 = 22_551; // 0.3441
const CR_TO_GREEN: i32 = 46_799; // 0.7141
const CB_TO_BLUE: i32 = 116_130; // 1.7720
/// Adds one half before the shift, so results round instead of truncating.
const ROUNDING: i32 = 1 << 15;

/// An NV12 full-range picture with tightly packed planes: `width * height` luma bytes, then
/// `width * height / 2` bytes of interleaved Cb, Cr pairs. Cloning only bumps a reference
/// count, so the UI and the capture thread can share it.
#[derive(Clone)]
pub struct Nv12Image {
    width: usize,
    height: usize,
    bytes: Arc<[u8]>,
}

impl Nv12Image {
    /// Number of bytes a `width` × `height` picture needs.
    pub fn byte_length(width: usize, height: usize) -> usize {
        width * height + width * height.div_ceil(2)
    }

    /// Wraps `bytes` laid out as described on the type. Returns `None` when the size is odd
    /// (NV12 needs even sizes) or `bytes` has the wrong length.
    pub fn new(width: usize, height: usize, bytes: Arc<[u8]>) -> Option<Self> {
        let is_even = width.is_multiple_of(2) && height.is_multiple_of(2);
        if !is_even || width == 0 || bytes.len() != Self::byte_length(width, height) {
            return None;
        }
        Some(Self { width, height, bytes })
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

    /// Always NV12 full range; matches `CVPixelBuffer::pixel_format` on macOS.
    pub fn pixel_format(&self) -> FourCc {
        FourCc::NV12_FULL_RANGE
    }

    /// Luma plane bytes.
    pub fn luma(&self) -> &[u8] {
        &self.bytes[..self.width * self.height]
    }

    /// Interleaved Cb, Cr bytes, one pair per 2×2 block of pixels.
    pub fn chroma(&self) -> &[u8] {
        &self.bytes[self.width * self.height..]
    }

    /// Whether the picture is black, and its change fingerprint (see [`LumaPlane`]).
    pub fn luma_summary(&self) -> LumaSummary {
        LumaPlane::new(self.luma(), self.width, self.height, self.width, 1)
            .map_or(UNREADABLE_FRAME, |plane| plane.summarise())
    }

    /// Converts to BGRA, 4 bytes per pixel, row after row, alpha opaque. `output` is
    /// cleared and refilled, so a caller can reuse one buffer for every frame.
    pub fn write_bgra(&self, output: &mut Vec<u8>) {
        output.clear();
        output.resize(self.width * self.height * 4, 0);
        let chroma = self.chroma();
        for (row, (luma_row, bgra_row)) in self
            .luma()
            .chunks_exact(self.width)
            .zip(output.chunks_exact_mut(self.width * 4))
            .enumerate()
        {
            let chroma_row = &chroma[(row / 2) * self.width..][..self.width];
            convert_row(luma_row, chroma_row, bgra_row);
        }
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

/// Converts one row. `chroma_row` holds one Cb, Cr pair per two pixels.
fn convert_row(luma_row: &[u8], chroma_row: &[u8], bgra_row: &mut [u8]) {
    let (luma_pairs, _) = luma_row.as_chunks::<2>();
    let (chroma_pairs, _) = chroma_row.as_chunks::<2>();
    let (output_pairs, _) = bgra_row.as_chunks_mut::<8>();
    for ((lumas, output), [cb, cr]) in luma_pairs.iter().zip(output_pairs).zip(chroma_pairs) {
        let blue_difference = i32::from(*cb) - 128;
        let red_difference = i32::from(*cr) - 128;
        let (pixels, _) = output.as_chunks_mut::<4>();
        for (luma, pixel) in lumas.iter().zip(pixels) {
            let luma = i32::from(*luma) << 16;
            let red = luma + CR_TO_RED * red_difference;
            let green = luma - CB_TO_GREEN * blue_difference - CR_TO_GREEN * red_difference;
            let blue = luma + CB_TO_BLUE * blue_difference;
            *pixel = [to_byte(blue), to_byte(green), to_byte(red), u8::MAX];
        }
    }
}

/// Rounds a 16.16 fixed-point value and clamps it to 0..=255.
fn to_byte(value: i32) -> u8 {
    ((value + ROUNDING) >> 16).clamp(0, 255) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 2×2 picture of one colour.
    fn solid(luma: u8, cb: u8, cr: u8) -> Nv12Image {
        let bytes: Arc<[u8]> = vec![luma, luma, luma, luma, cb, cr].into();
        Nv12Image::new(2, 2, bytes).expect("valid 2×2 picture")
    }

    fn first_pixel(image: &Nv12Image) -> [u8; 4] {
        let mut output = Vec::new();
        image.write_bgra(&mut output);
        assert_eq!(output.len(), 16);
        [output[0], output[1], output[2], output[3]]
    }

    #[test]
    fn grey_stays_grey() {
        assert_eq!(first_pixel(&solid(0, 128, 128)), [0, 0, 0, 255]);
        assert_eq!(first_pixel(&solid(128, 128, 128)), [128, 128, 128, 255]);
        assert_eq!(first_pixel(&solid(255, 128, 128)), [255, 255, 255, 255]);
    }

    #[test]
    fn colours_match_the_metal_shader() {
        // Full-range BT.601 red is Y 76, Cb 85, Cr 255; the shader gives about (254, 0, 0).
        let [blue, green, red, _] = first_pixel(&solid(76, 85, 255));
        assert!(red >= 250 && green <= 2 && blue <= 2, "{red} {green} {blue}");
        // Blue: Y 29, Cb 255, Cr 107.
        let [blue, green, red, _] = first_pixel(&solid(29, 255, 107));
        assert!(blue >= 250 && green <= 2 && red <= 2, "{red} {green} {blue}");
    }

    #[test]
    fn chroma_is_shared_by_each_two_by_two_block() {
        // 4×2: left block red, right block blue.
        let bytes: Arc<[u8]> = vec![76, 76, 29, 29, 76, 76, 29, 29, 85, 255, 255, 107].into();
        let image = Nv12Image::new(4, 2, bytes).expect("valid 4×2 picture");
        let mut output = Vec::new();
        image.write_bgra(&mut output);
        let pixel = |x: usize, y: usize| &output[(y * 4 + x) * 4..][..4];
        assert!(pixel(1, 1)[2] >= 250, "bottom-right of the red block");
        assert!(pixel(2, 0)[0] >= 250, "top-left of the blue block");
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
