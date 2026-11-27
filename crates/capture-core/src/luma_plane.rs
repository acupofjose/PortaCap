//! Reads the brightness plane of a captured frame: "is it blank?" and "did it change?".
//!
//! A blocked HDCP signal or a sleeping console sends a frame that is black *everywhere*.
//! A dark game scene (night, caves) has a low average brightness but still has bright
//! pixels somewhere: a HUD, the moon, a torch. So a frame only counts as blank when no
//! pixel in the whole picture rises above near-black. Averaging a few sample points, as
//! an earlier version did, mistook night scenes for "no picture".
//!
//! The capture callback calls this for every frame, so it never allocates. A frame with
//! content usually stops the scan within the first rows; only a truly blank frame is read
//! to the end (about 2 MB for 1080p, well under a millisecond).

/// Brightest luma value that still counts as black in a full-range picture. Full-range black
/// is 0; the margin absorbs capture-chip noise on a black signal. Video-range pictures need a
/// higher limit, see [`crate::ColourRange::blank_luma_max`].
pub const BLANK_LUMA_MAX: u8 = 24;

/// Sample points across and down for the change fingerprint. 16×9 = 144 bytes per frame.
const FINGERPRINT_COLUMNS: usize = 16;
const FINGERPRINT_ROWS: usize = 9;

/// Luma bytes compared at once while looking for a bright pixel. Comparing a chunk's
/// maximum instead of byte by byte lets the compiler use SIMD, and still stops early.
const SCAN_CHUNK_BYTES: usize = 64;

/// What one frame's brightness plane says about the picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LumaSummary {
    /// True when every pixel is at most [`BLANK_LUMA_MAX`].
    pub is_blank: bool,
    /// Cheap hash of a sparse grid of pixels. Equal values on neighbouring frames mean
    /// the source repeated a frame (for example a 30 fps game in a 60 fps signal).
    pub fingerprint: u64,
}

/// A borrowed view of a frame's luma (brightness) bytes, checked to be in bounds.
#[derive(Debug, Clone, Copy)]
pub struct LumaPlane<'frame> {
    bytes: &'frame [u8],
    bytes_per_row: usize,
    rows: usize,
    width: usize,
    bytes_per_pixel: usize,
    blank_luma_max: u8,
}

impl<'frame> LumaPlane<'frame> {
    /// Wraps a plane of `rows` rows, each `bytes_per_row` long (padding included), holding
    /// `width` pixels whose luma byte comes first in every `bytes_per_pixel` bytes.
    ///
    /// Use `bytes_per_pixel = 1` for planar formats (NV12) and `2` for packed 4:2:2 with
    /// luma first (`yuvs`). Returns `None` when the numbers do not fit inside `bytes`, so
    /// an odd layout reported by a device can never cause an out-of-bounds read.
    pub fn new(
        bytes: &'frame [u8],
        bytes_per_row: usize,
        rows: usize,
        width: usize,
        bytes_per_pixel: usize,
    ) -> Option<Self> {
        let row_bytes = width.checked_mul(bytes_per_pixel)?;
        let has_pixels = rows > 0 && width > 0 && bytes_per_pixel > 0;
        let fits = row_bytes <= bytes_per_row && rows.checked_mul(bytes_per_row)? <= bytes.len();
        (has_pixels && fits).then_some(Self {
            bytes,
            bytes_per_row,
            rows,
            width,
            bytes_per_pixel,
            blank_luma_max: BLANK_LUMA_MAX,
        })
    }

    /// Replaces the brightest luma value that counts as black ([`BLANK_LUMA_MAX`] unless
    /// changed).
    #[must_use]
    pub fn with_blank_luma_max(mut self, blank_luma_max: u8) -> Self {
        self.blank_luma_max = blank_luma_max;
        self
    }

    /// Whether the frame is blank and its change fingerprint.
    pub fn summarise(&self) -> LumaSummary {
        LumaSummary { is_blank: self.is_blank(), fingerprint: self.fingerprint() }
    }

    /// True when no pixel in the whole frame is brighter than the black limit.
    pub fn is_blank(&self) -> bool {
        (0..self.rows).all(|row| !self.row_has_content(row))
    }

    fn row_has_content(&self, row: usize) -> bool {
        let start = row * self.bytes_per_row;
        let row_bytes = &self.bytes[start..start + self.width * self.bytes_per_pixel];
        if self.bytes_per_pixel == 1 {
            return row_bytes
                .chunks(SCAN_CHUNK_BYTES)
                .any(|chunk| chunk.iter().copied().fold(0, u8::max) > self.blank_luma_max);
        }
        // Packed formats interleave chroma (128 on a black picture), so only every
        // `bytes_per_pixel`-th byte is luma.
        row_bytes.iter().step_by(self.bytes_per_pixel).any(|&luma| luma > self.blank_luma_max)
    }

    /// FNV-1a over a sparse 16×9 grid: tiny, fast, and good enough to tell frames apart.
    fn fingerprint(&self) -> u64 {
        let mut fingerprint: u64 = 0xcbf2_9ce4_8422_2325;
        for sample_row in 0..FINGERPRINT_ROWS {
            let row = (sample_row * 2 + 1) * self.rows / (FINGERPRINT_ROWS * 2);
            for sample_column in 0..FINGERPRINT_COLUMNS {
                let column = (sample_column * 2 + 1) * self.width / (FINGERPRINT_COLUMNS * 2);
                let value = self.bytes[row * self.bytes_per_row + column * self.bytes_per_pixel];
                fingerprint = (fingerprint ^ u64::from(value)).wrapping_mul(0x0100_0000_01b3);
            }
        }
        fingerprint
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: usize = 64;
    const ROWS: usize = 36;
    /// Rows padded beyond the visible width, as CoreVideo does.
    const BYTES_PER_ROW: usize = 80;

    fn plane_filled_with(luma: u8) -> Vec<u8> {
        vec![luma; BYTES_PER_ROW * ROWS]
    }

    fn summary(bytes: &[u8]) -> LumaSummary {
        LumaPlane::new(bytes, BYTES_PER_ROW, ROWS, WIDTH, 1).expect("valid layout").summarise()
    }

    #[test]
    fn all_black_frame_is_blank() {
        assert!(summary(&plane_filled_with(0)).is_blank);
        assert!(summary(&plane_filled_with(16)).is_blank, "video-range black");
    }

    #[test]
    fn dark_night_scene_with_one_bright_spot_is_not_blank() {
        let mut bytes = plane_filled_with(8);
        // One "moon" pixel in the bottom-right corner, far from any fingerprint sample.
        bytes[(ROWS - 1) * BYTES_PER_ROW + WIDTH - 1] = 200;
        assert!(!summary(&bytes).is_blank);
    }

    #[test]
    fn dim_but_above_black_frame_is_not_blank() {
        assert!(!summary(&plane_filled_with(BLANK_LUMA_MAX + 1)).is_blank);
    }

    #[test]
    fn the_black_limit_can_be_raised() {
        let bytes = plane_filled_with(BLANK_LUMA_MAX + 1);
        let plane = LumaPlane::new(&bytes, BYTES_PER_ROW, ROWS, WIDTH, 1).expect("valid layout");
        assert!(!plane.is_blank());
        assert!(plane.with_blank_luma_max(BLANK_LUMA_MAX + 1).is_blank());
    }

    #[test]
    fn bright_bytes_in_row_padding_are_ignored() {
        let mut bytes = plane_filled_with(0);
        bytes[WIDTH] = 255; // first padding byte of row 0
        assert!(summary(&bytes).is_blank);
    }

    #[test]
    fn packed_format_reads_only_luma_bytes() {
        // yuvs black: luma 16, chroma 128, interleaved.
        let mut bytes = vec![0_u8; BYTES_PER_ROW * 2 * ROWS];
        for (index, byte) in bytes.iter_mut().enumerate() {
            *byte = if index % 2 == 0 { 16 } else { 128 };
        }
        let plane = LumaPlane::new(&bytes, BYTES_PER_ROW * 2, ROWS, WIDTH, 2).expect("layout");
        assert!(plane.is_blank());
    }

    #[test]
    fn fingerprint_changes_with_content() {
        let first = summary(&plane_filled_with(40)).fingerprint;
        let second = summary(&plane_filled_with(41)).fingerprint;
        assert_ne!(first, second);
        assert_eq!(first, summary(&plane_filled_with(40)).fingerprint);
    }

    #[test]
    fn rejects_layouts_that_do_not_fit() {
        let bytes = plane_filled_with(0);
        assert!(LumaPlane::new(&bytes, BYTES_PER_ROW, ROWS + 1, WIDTH, 1).is_none());
        assert!(LumaPlane::new(&bytes, BYTES_PER_ROW, ROWS, BYTES_PER_ROW + 1, 1).is_none());
        assert!(LumaPlane::new(&bytes, BYTES_PER_ROW, ROWS, WIDTH, 2).is_none());
        assert!(LumaPlane::new(&bytes, BYTES_PER_ROW, 0, WIDTH, 1).is_none());
    }
}
