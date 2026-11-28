//! Makes in-between pictures: sets the effect up for a picture size, then uploads two
//! pictures, runs the effect and downloads the result.

use std::path::Path;

use capture_core::{InBetweenMaker, MakerError, Nv12Image};

use crate::GeneratorError;
use crate::effect::{self, Effect};
use crate::gpu_image::GpuImage;
use crate::runtime::Runtime;

/// The effect's middle quality mode, between its quickest and its most thorough.
const QUALITY_MODE: u32 = 1;

/// Frame generation on the computer's NVIDIA card. It must be used on the thread that made
/// it, which the app's maker thread guarantees.
pub struct FrameGenerator {
    session: Option<Session>,
    staging: GpuImage,
    runtime: Runtime,
}

impl FrameGenerator {
    /// Loads the NVIDIA runtime from `runtime_folder`. The model is loaded with the first
    /// picture, when the size is known.
    ///
    /// # Errors
    /// Returns what is missing from the folder or cannot be loaded.
    pub fn load(runtime_folder: &Path) -> Result<Self, GeneratorError> {
        let runtime = Runtime::load(runtime_folder)?;
        Ok(Self { session: None, staging: GpuImage::empty(runtime), runtime })
    }

    /// The picture halfway between `earlier` and `newer`, in their size and colour range.
    ///
    /// # Errors
    /// Returns an error if the pictures differ in size or range, or the runtime fails.
    pub fn picture_between(
        &mut self,
        earlier: &Nv12Image,
        newer: &Nv12Image,
    ) -> Result<Nv12Image, GeneratorError> {
        let size = (newer.width(), newer.height());
        let range = newer.colour_range();
        if (earlier.width(), earlier.height()) != size || earlier.colour_range() != range {
            return Err(GeneratorError::MismatchedPictures);
        }
        if self.session.as_ref().is_none_or(|session| session.size != size) {
            // Frees the old size's memory before asking for the new one.
            self.session = None;
            self.session = Some(Session::new(self.runtime, size)?);
        }
        let Some(session) = self.session.as_mut() else {
            return Err(GeneratorError::MismatchedPictures);
        };
        let stream = session.effect.stream();
        session.earlier.upload(earlier, &mut self.staging, stream)?;
        session.newer.upload(newer, &mut self.staging, stream)?;
        session.effect.run()?;
        session.between.download(size, range, &mut self.staging, stream)
    }
}

impl InBetweenMaker<Nv12Image> for FrameGenerator {
    fn make(&mut self, earlier: &Nv12Image, newer: &Nv12Image) -> Result<Nv12Image, MakerError> {
        self.picture_between(earlier, newer).map_err(|error| MakerError(error.to_string()))
    }
}

/// The effect loaded for one picture size, with the images it reads and writes.
struct Session {
    size: (usize, usize),
    // Declared first so it is destroyed before the images it points to.
    effect: Effect,
    earlier: GpuImage,
    newer: GpuImage,
    between: GpuImage,
}

impl Session {
    fn new(runtime: Runtime, size: (usize, usize)) -> Result<Self, GeneratorError> {
        let (Ok(width), Ok(height)) = (u32::try_from(size.0), u32::try_from(size.1)) else {
            return Err(GeneratorError::MismatchedPictures);
        };
        let image = || GpuImage::bgra(runtime, width, height);
        let (mut earlier, mut newer, mut between) = (image()?, image()?, image()?);
        let mut effect = Effect::create(runtime)?;
        effect.set_image(effect::EARLIER_IMAGE, &mut earlier)?;
        effect.set_image(effect::NEWER_IMAGE, &mut newer)?;
        effect.set_number(effect::INPUT_WIDTH, width)?;
        effect.set_number(effect::INPUT_HEIGHT, height)?;
        effect.set_number(effect::MODE, QUALITY_MODE)?;
        effect.set_number(effect::DETECT_SHOT_CHANGES, 1)?;
        effect.load()?;
        // The effect accepts these two only once it is loaded.
        effect.set_image(effect::BETWEEN_IMAGE, &mut between)?;
        // Twice as many pictures, and the one asked for is the single new one.
        effect.set_number(effect::FRAME_MULTIPLIER, 2)?;
        effect.set_number(effect::FRAME_INDEX, 1)?;
        Ok(Self { size, effect, earlier, newer, between })
    }
}
