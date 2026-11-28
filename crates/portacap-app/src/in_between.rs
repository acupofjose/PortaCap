//! The pictures frame generation works from, and what to show on each screen refresh (D-020).
//!
//! An in-between picture comes from a maker running on its own thread: NVIDIA frame
//! generation, when the user has pointed PortaCap at its runtime. Without a maker the video
//! surface mixes the two neighbouring pictures, which stands in for a real generator. When a
//! maker fails, only real pictures are shown and the failure is reported.

use std::path::Path;

use capture_core::{FramePacer, MakerReply, MakerThread, PacedPicture, PacingCounts, PacingState};

use crate::platform::{self, CapturedFrame};

/// What one screen refresh shows.
pub enum RefreshPicture {
    /// The newest real picture.
    Newest,
    /// The real picture before the newest, while the in-between one is being made.
    Earlier(CapturedFrame),
    /// This earlier picture mixed into the newest one.
    Mixed(CapturedFrame),
    /// A picture from the maker.
    Made(CapturedFrame),
}

/// State kept while frame generation is on.
#[derive(Default)]
pub struct InBetweenPictures {
    pacer: FramePacer,
    /// The picture before the newest new one: the other half of an in-between picture.
    earlier: Option<CapturedFrame>,
    /// Makes in-between pictures. `None` mixes them while drawing.
    maker: Option<MakerThread<CapturedFrame>>,
    /// The maker's picture for the newest pair, once it is finished.
    made: Option<CapturedFrame>,
    /// Why the maker has failed; from then on only real pictures are shown.
    failure: Option<String>,
    /// Set once [`Self::take_new_failure`] has handed the failure out.
    is_failure_taken: bool,
}

impl InBetweenPictures {
    /// Starts frame generation: NVIDIA's with the libraries in `nvidia_folder`, or without
    /// one the stand-in that mixes pictures.
    pub fn start(nvidia_folder: Option<&Path>) -> Self {
        let Some(folder) = nvidia_folder else { return Self::default() };
        match platform::start_nvidia_maker(folder) {
            Ok(maker) => Self { maker: Some(maker), ..Self::default() },
            Err(error) => Self { failure: Some(error.to_string()), ..Self::default() },
        }
    }

    /// Takes in-between pictures from `maker`. Only the Windows tests use it.
    #[cfg(all(test, target_os = "windows"))]
    pub fn with_maker(maker: MakerThread<CapturedFrame>) -> Self {
        Self { maker: Some(maker), ..Self::default() }
    }

    /// Forgets the pictures seen, for example when switching devices. Keeps the maker, which
    /// is slow to create.
    pub fn forget_pictures(&mut self) {
        self.pacer = FramePacer::new();
        self.earlier = None;
        self.made = None;
    }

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
            self.made = None;
        }
        self.pacer.new_picture(newer.sample.arrival_micros);
        self.ask_maker(newer);
        true
    }

    /// Asks for the picture between the earlier one and `newer`, if it would be shown.
    fn ask_maker(&mut self, newer: &CapturedFrame) {
        // No point in keeping the graphics card busy while only real pictures are shown.
        let is_wanted = matches!(self.pacer.state(), PacingState::Active { .. });
        if !is_wanted || self.failure.is_some() {
            return;
        }
        if let (Some(maker), Some(earlier)) = (&mut self.maker, &self.earlier) {
            maker.ask(earlier.clone(), newer.clone());
        }
    }

    /// What the refresh drawn at `now_micros` should show.
    pub fn picture_for_refresh(&mut self, now_micros: u64) -> RefreshPicture {
        self.collect_made_picture();
        if self.failure.is_some() {
            return RefreshPicture::Newest;
        }
        let is_ready = self.maker.is_none() || self.made.is_some();
        match self.pacer.refresh(now_micros, is_ready) {
            PacedPicture::Newest => RefreshPicture::Newest,
            PacedPicture::Earlier => {
                self.earlier.clone().map_or(RefreshPicture::Newest, RefreshPicture::Earlier)
            }
            PacedPicture::Between => self.between_picture(),
        }
    }

    /// Whether in-between pictures are being shown, and how well the pacing holds up.
    pub fn report(&self) -> (PacingState, PacingCounts) {
        (self.pacer.state(), self.pacer.counts())
    }

    /// Whether in-between pictures can still be shown: false once the maker has failed.
    pub fn is_running(&self) -> bool {
        self.failure.is_none()
    }

    /// Why the maker has failed, if it has.
    pub fn failure(&self) -> Option<&str> {
        self.failure.as_deref()
    }

    /// The maker's failure, the first time this is called after it happened.
    pub fn take_new_failure(&mut self) -> Option<String> {
        self.collect_made_picture();
        if self.is_failure_taken {
            return None;
        }
        self.is_failure_taken = self.failure.is_some();
        self.failure.clone()
    }

    fn between_picture(&self) -> RefreshPicture {
        let picture = match &self.maker {
            Some(_) => self.made.clone().map(RefreshPicture::Made),
            None => self.earlier.clone().map(RefreshPicture::Mixed),
        };
        picture.unwrap_or(RefreshPicture::Newest)
    }

    /// Picks up what the maker has finished since the last refresh.
    fn collect_made_picture(&mut self) {
        let Some(maker) = &mut self.maker else { return };
        if self.failure.is_some() {
            return;
        }
        match maker.collect() {
            MakerReply::NotYet => {}
            MakerReply::Made(picture) => self.made = Some(picture),
            MakerReply::Failed(error) => {
                tracing::warn!(%error, "in-between pictures stopped");
                self.failure = Some(error.to_string());
            }
        }
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use std::thread;
    use std::time::{Duration, Instant};

    use capture_core::{FrameSample, InBetweenMaker, MakerError, Nv12Image};

    use super::*;

    /// A grey 8×8 frame that arrived at `arrival_micros`.
    fn frame(luma: u8, arrival_micros: u64) -> CapturedFrame {
        sized_frame((8, 8), luma, arrival_micros)
    }

    fn sized_frame(
        (width, height): (usize, usize),
        luma: u8,
        arrival_micros: u64,
    ) -> CapturedFrame {
        let bytes = vec![luma; Nv12Image::byte_length(width, height)];
        let picture = Nv12Image::new(width, height, bytes.into()).expect("valid picture");
        let sample = FrameSample { arrival_micros, is_blank: false, fingerprint: u64::from(luma) };
        CapturedFrame { buffer: picture, sample }
    }

    /// A maker that answers with a grey of 7, or fails.
    struct FixedMaker {
        is_broken: bool,
    }

    impl InBetweenMaker<CapturedFrame> for FixedMaker {
        fn make(
            &mut self,
            _earlier: &CapturedFrame,
            newer: &CapturedFrame,
        ) -> Result<CapturedFrame, MakerError> {
            if self.is_broken {
                return Err(MakerError("broken".to_string()));
            }
            Ok(frame(7, newer.sample.arrival_micros))
        }
    }

    fn pictures_with_maker(is_broken: bool) -> InBetweenPictures {
        let maker = MakerThread::start(move || Ok(FixedMaker { is_broken })).expect("starts");
        InBetweenPictures::with_maker(maker)
    }

    /// Feeds six new pictures at 30 a second to a 120 Hz screen, so that the pacer is active,
    /// and leaves the newest one unshown. Returns its arrival time.
    fn run_up_to_speed(pictures: &mut InBetweenPictures) -> u64 {
        run_up_to_speed_at((8, 8), pictures)
    }

    fn run_up_to_speed_at(size: (usize, usize), pictures: &mut InBetweenPictures) -> u64 {
        let mut current = sized_frame(size, 0, 0);
        pictures.frame_arrived(None, &current);
        for number in 1..=6_u8 {
            let arrival = u64::from(number) * 33_333;
            for refresh in (1..=3).rev() {
                pictures.picture_for_refresh(arrival - refresh * 8_333);
            }
            let newer = sized_frame(size, number * 30, arrival);
            pictures.frame_arrived(Some(&current), &newer);
            current = newer;
        }
        6 * 33_333
    }

    /// Asks for the same refresh until the maker's thread has answered.
    fn picture_once_answered(pictures: &mut InBetweenPictures, now_micros: u64) -> RefreshPicture {
        let deadline = Instant::now() + Duration::from_secs(5);
        while pictures.made.is_none() && pictures.failure.is_none() {
            pictures.collect_made_picture();
            assert!(Instant::now() < deadline, "no answer within 5 s");
            thread::sleep(Duration::from_millis(1));
        }
        pictures.picture_for_refresh(now_micros)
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

    #[test]
    fn without_a_maker_the_two_pictures_are_mixed() {
        let mut pictures = InBetweenPictures::default();
        let arrival = run_up_to_speed(&mut pictures);
        let shown = pictures.picture_for_refresh(arrival + 100);
        assert!(
            matches!(shown, RefreshPicture::Mixed(earlier) if earlier.sample.fingerprint == 150)
        );
    }

    #[test]
    fn a_finished_picture_from_the_maker_is_shown() {
        let mut pictures = pictures_with_maker(false);
        let arrival = run_up_to_speed(&mut pictures);
        let shown = picture_once_answered(&mut pictures, arrival + 100);
        assert!(matches!(shown, RefreshPicture::Made(made) if made.sample.fingerprint == 7));
    }

    #[test]
    fn a_failed_maker_leaves_only_real_pictures() {
        let mut pictures = pictures_with_maker(true);
        let arrival = run_up_to_speed(&mut pictures);
        let shown = picture_once_answered(&mut pictures, arrival + 100);
        assert!(matches!(shown, RefreshPicture::Newest));
        assert!(!pictures.is_running(), "drawing need not follow the display any more");
        assert_eq!(pictures.take_new_failure().as_deref(), Some("broken"));
        assert_eq!(pictures.take_new_failure(), None, "reported once");
        assert_eq!(pictures.failure(), Some("broken"));
    }

    /// Run as `crates/nvidia-frame-generation/tests/real_runtime.rs` describes.
    #[test]
    #[ignore = "needs an NVIDIA graphics card and the NVIDIA runtime"]
    fn the_nvidia_card_makes_the_picture_shown() {
        let folder = std::env::var_os("PORTACAP_NVIDIA_RUNTIME").expect("set the runtime folder");
        let mut pictures = InBetweenPictures::start(Some(Path::new(&folder)));
        let arrival = run_up_to_speed_at((1280, 720), &mut pictures);
        let shown = picture_once_answered(&mut pictures, arrival + 100);
        assert_eq!(pictures.failure(), None);
        assert!(matches!(shown, RefreshPicture::Made(made) if made.buffer.width() == 1280));
    }

    #[test]
    fn a_folder_without_the_runtime_is_reported() {
        let folder = Path::new("no such folder for PortaCap tests");
        let mut pictures = InBetweenPictures::start(Some(folder));
        let deadline = Instant::now() + Duration::from_secs(5);
        let failure = loop {
            if let Some(failure) = pictures.take_new_failure() {
                break failure;
            }
            assert!(Instant::now() < deadline, "no answer within 5 s");
            thread::sleep(Duration::from_millis(1));
        };
        assert!(failure.contains("NVVideoEffects.dll"), "{failure}");
    }
}
