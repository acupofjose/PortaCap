//! Draws an NV12 test card straight into caller-owned plane memory.
//!
//! NV12 is two planes: full-size luma (Y), then half-size interleaved chroma
//! (Cb, Cr). Rows may be padded, so every write uses the row stride the
//! caller gives, exactly like a locked `CVPixelBuffer`.
//!
//! Layout of the card:
//! - top 60 %: colour bars (shows colour-range mistakes at a glance)
//! - next 15 %: a white bar sweeping left to right (shows dropped frames)
//! - bottom 25 %: frame counter as 16 black/white blocks on the left, a
//!   1-pixel checkerboard on the right (shows blurry scaling)

/// Video-range BT.709 75 % colour bars as (Y, Cb, Cr). Approximate values.
const COLOUR_BARS: [(u8, u8, u8); 7] = [
    (180, 128, 128), // white
    (168, 44, 136),  // yellow
    (145, 147, 44),  // cyan
    (133, 63, 52),   // green
    (63, 193, 204),  // magenta
    (51, 109, 212),  // red
    (28, 212, 120),  // blue
];
const BLACK: (u8, u8, u8) = (16, 128, 128);
const WHITE: (u8, u8, u8) = (235, 128, 128);
const GREY: (u8, u8, u8) = (60, 128, 128);
/// Bits shown in the frame counter.
const COUNTER_BITS: u32 = 16;

/// Mutable views of the two NV12 planes of one frame.
pub struct Nv12Planes<'frame> {
    /// Luma plane, `luma_stride * height` bytes or more.
    pub luma: &'frame mut [u8],
    /// Bytes per luma row, including padding.
    pub luma_stride: usize,
    /// Chroma plane (Cb, Cr pairs), `chroma_stride * height / 2` bytes or more.
    pub chroma: &'frame mut [u8],
    /// Bytes per chroma row, including padding.
    pub chroma_stride: usize,
}

/// Generates the test card for successive frames.
#[derive(Debug, Clone)]
pub struct TestPattern {
    width: usize,
    height: usize,
    is_black: bool,
}

impl TestPattern {
    /// A pattern for frames of `width` × `height` (both even, as NV12 needs).
    pub fn new(width: usize, height: usize) -> Self {
        Self { width: width & !1, height: height & !1, is_black: false }
    }

    /// Makes every frame plain black, to imitate an HDCP-blocked signal.
    #[must_use]
    pub fn black(mut self) -> Self {
        self.is_black = true;
        self
    }

    /// Draws picture number `picture_index` into `planes`.
    ///
    /// # Panics
    /// Panics if the planes are smaller than the frame size needs. Callers
    /// create the planes from the same width and height, so this is a bug.
    pub fn draw(&self, picture_index: u64, planes: &mut Nv12Planes<'_>) {
        assert!(planes.luma.len() >= planes.luma_stride * self.height, "luma plane too small");
        assert!(
            planes.chroma.len() >= planes.chroma_stride * (self.height / 2),
            "chroma plane too small"
        );
        for row in 0..self.height {
            for column in 0..self.width {
                let (luma, blue_difference, red_difference) =
                    self.colour_at(column, row, picture_index);
                planes.luma[row * planes.luma_stride + column] = luma;
                // One chroma sample covers a 2×2 block; write it at the block's top-left.
                if row % 2 == 0 && column % 2 == 0 {
                    let offset = (row / 2) * planes.chroma_stride + column;
                    planes.chroma[offset] = blue_difference;
                    planes.chroma[offset + 1] = red_difference;
                }
            }
        }
    }

    fn colour_at(&self, column: usize, row: usize, picture_index: u64) -> (u8, u8, u8) {
        if self.is_black {
            return BLACK;
        }
        let bars_end = self.height * 60 / 100;
        let sweep_end = self.height * 75 / 100;
        if row < bars_end {
            let bar = column * COLOUR_BARS.len() / self.width.max(1);
            return COLOUR_BARS[bar.min(COLOUR_BARS.len() - 1)];
        }
        if row < sweep_end {
            return self.sweep_colour(column, picture_index);
        }
        if column < self.width / 2 {
            return self.counter_colour(column, picture_index);
        }
        if (column + row).is_multiple_of(2) { WHITE } else { BLACK }
    }

    /// A bar one-sixteenth of the width wide that crosses the screen in
    /// about two seconds at 60 fps.
    fn sweep_colour(&self, column: usize, picture_index: u64) -> (u8, u8, u8) {
        const FRAMES_PER_SWEEP: u64 = 120;
        let bar_width = (self.width / 16).max(1);
        let travel = self.width + bar_width;
        let step = (picture_index % FRAMES_PER_SWEEP) as usize;
        let bar_left = step * travel / FRAMES_PER_SWEEP as usize;
        let bar_start = bar_left.saturating_sub(bar_width);
        if column >= bar_start && column < bar_left { WHITE } else { GREY }
    }

    /// Picture number in binary, most significant bit on the left.
    fn counter_colour(&self, column: usize, picture_index: u64) -> (u8, u8, u8) {
        let block_width = (self.width / 2 / COUNTER_BITS as usize).max(1);
        let bit = (column / block_width).min(COUNTER_BITS as usize - 1) as u32;
        let is_set = (picture_index >> (COUNTER_BITS - 1 - bit)) & 1 == 1;
        if is_set { WHITE } else { BLACK }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw_frame(
        pattern: &TestPattern,
        width: usize,
        height: usize,
        index: u64,
    ) -> (Vec<u8>, Vec<u8>) {
        let luma_stride = width + 16; // padded rows, like real buffers
        let chroma_stride = width + 16;
        let mut luma = vec![0; luma_stride * height];
        let mut chroma = vec![0; chroma_stride * height / 2];
        let mut planes =
            Nv12Planes { luma: &mut luma, luma_stride, chroma: &mut chroma, chroma_stride };
        pattern.draw(index, &mut planes);
        (luma, chroma)
    }

    #[test]
    fn first_bar_is_white_and_last_is_blue() {
        let pattern = TestPattern::new(64, 36);
        let (luma, _) = draw_frame(&pattern, 64, 36, 0);
        assert_eq!(luma[0], 180);
        assert_eq!(luma[63], 28);
    }

    #[test]
    fn frames_differ_over_time() {
        let pattern = TestPattern::new(64, 36);
        let first = draw_frame(&pattern, 64, 36, 0);
        let later = draw_frame(&pattern, 64, 36, 30);
        assert_ne!(first, later);
    }

    #[test]
    fn black_pattern_is_video_range_black() {
        let pattern = TestPattern::new(32, 18).black();
        let (luma, chroma) = draw_frame(&pattern, 32, 18, 5);
        let stride = 32 + 16;
        assert!((0..18).all(|row| luma[row * stride..row * stride + 32].iter().all(|&y| y == 16)));
        assert!(chroma[..32].iter().all(|&c| c == 128));
    }

    #[test]
    fn odd_sizes_are_rounded_down_to_even() {
        let pattern = TestPattern::new(33, 19);
        assert_eq!((pattern.width, pattern.height), (32, 18));
    }
}
