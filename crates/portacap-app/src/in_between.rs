//! The two pictures frame generation works from, and when to show what between them (D-020).
//!
//! The pictures themselves are not made here: on an "in-between" refresh the video view asks
//! the video surface to mix the two, which for now stands in for a real generator.

use capture_core::{FramePacer, PacedPicture, PacingCounts, PacingState};

use crate::platform::{self, CapturedFrame};

/// State kept while frame generation is on.
#[derive(Default)]
pub struct InBetweenPictures {
    pacer: FramePacer,
    /// The picture before the newest new one: the other half of an in-between picture.
    earlier: Option<CapturedFrame>,
}

impl InBetweenPictures {
    /// Takes note of `newer`, which is about to replace `current` on screen. Returns whether it
    /// is a new picture and not the source's repeat of the current one.
    pub fn frame_arrived(
        &mut self,
        current: Option<&CapturedFrame>,
        newer: &CapturedFrame,
    ) -> bool {
        if let Some(current) = current {
            if !platform::is_new_picture(&current.buffer, &newer.buffer) {
                return false;
            }
            self.earlier = Some(current.clone());
        }
        self.pacer.new_picture(newer.sample.arrival_micros);
        true
    }

    /// What the refresh drawn at `now_micros` should show: the earlier picture to mix into the
    /// newest one, or `None` to show the newest one by itself.
    pub fn earlier_for_refresh(&mut self, now_micros: u64) -> Option<CapturedFrame> {
        match self.pacer.refresh(now_micros) {
            PacedPicture::Newest => None,
            PacedPicture::Between => self.earlier.clone(),
        }
    }

    /// Whether in-between pictures are being shown, and how well the pacing holds up.
    pub fn report(&self) -> (PacingState, PacingCounts) {
        (self.pacer.state(), self.pacer.counts())
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use capture_core::{FrameSample, Nv12Image};

    use super::*;

    /// A grey 8×8 frame that arrived at `arrival_micros`.
    fn frame(luma: u8, arrival_micros: u64) -> CapturedFrame {
        let picture = Nv12Image::new(8, 8, vec![luma; Nv12Image::byte_length(8, 8)].into())
            .expect("valid 8×8 picture");
        let sample = FrameSample { arrival_micros, is_blank: false, fingerprint: u64::from(luma) };
        CapturedFrame { buffer: picture, sample }
    }

    #[test]
    fn a_repeat_is_not_a_new_picture() {
        let mut pictures = InBetweenPictures::default();
        let first = frame(100, 0);
        assert!(pictures.frame_arrived(None, &first));
        assert!(!pictures.frame_arrived(Some(&first), &frame(101, 16_000)));
        assert!(pictures.earlier.is_none());
    }

    #[test]
    fn a_new_picture_keeps_the_one_before() {
        let mut pictures = InBetweenPictures::default();
        let first = frame(100, 0);
        assert!(pictures.frame_arrived(Some(&first), &frame(140, 16_000)));
        let earlier = pictures.earlier.expect("the first picture");
        assert_eq!(earlier.sample.arrival_micros, 0);
    }
}
