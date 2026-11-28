//! One instance of the frame generation effect.

use std::ffi::CStr;

use crate::gpu_image::GpuImage;
use crate::runtime::Runtime;
use crate::{GeneratorError, ffi};

/// The effect's selector string.
const SELECTOR: &CStr = c"VideoFrameGeneration";

/// The earlier of the two pictures.
pub(crate) const EARLIER_IMAGE: &CStr = c"SrcImage0";
/// The newer of the two pictures.
pub(crate) const NEWER_IMAGE: &CStr = c"SrcImage1";
/// Where the picture in between is written.
pub(crate) const BETWEEN_IMAGE: &CStr = c"DstImage0";

/// The stream the effect does its work on.
const CUDA_STREAM: &CStr = c"CudaStream";

/// Quality mode: 0 low, 1 medium, 2 high.
pub(crate) const MODE: &CStr = c"Mode";
/// Width of the pictures, needed before loading.
pub(crate) const INPUT_WIDTH: &CStr = c"InputWidth";
/// Height of the pictures, needed before loading.
pub(crate) const INPUT_HEIGHT: &CStr = c"InputHeight";
/// Whether the effect looks for a cut between the two pictures itself.
pub(crate) const DETECT_SHOT_CHANGES: &CStr = c"AutomaticShotChangeDetectionEnabled";
/// How many pictures come out for each one that goes in.
pub(crate) const FRAME_MULTIPLIER: &CStr = c"FrameMultiplier";
/// Which of the new pictures to make, counting from 1.
pub(crate) const FRAME_INDEX: &CStr = c"FrameIndex";

/// An effect, destroyed when dropped.
pub(crate) struct Effect {
    runtime: Runtime,
    handle: ffi::EffectHandle,
    stream: ffi::Stream,
}

impl Effect {
    /// A new frame generation effect.
    ///
    /// # Errors
    /// Returns an error if the runtime cannot make one, for instance on an unsupported card.
    pub(crate) fn create(runtime: Runtime) -> Result<Self, GeneratorError> {
        let mut handle = std::ptr::null_mut();
        // SAFETY: the selector is zero-terminated and `handle` receives the new effect.
        let status = unsafe { (runtime.create_effect)(SELECTOR.as_ptr(), &raw mut handle) };
        runtime.check("effect creation", status)?;
        let mut effect = Self { runtime, handle, stream: std::ptr::null_mut() };
        effect.use_own_stream()?;
        Ok(effect)
    }

    /// The stream the effect works on. Transfers of its pictures use it too, so they are
    /// done in order with the effect.
    pub(crate) fn stream(&self) -> ffi::Stream {
        self.stream
    }

    /// Makes a stream and gives it to the effect, which must have one before loading.
    fn use_own_stream(&mut self) -> Result<(), GeneratorError> {
        // SAFETY: `stream` receives the new stream, destroyed on drop.
        let status = unsafe { (self.runtime.create_stream)(&raw mut self.stream) };
        self.runtime.check("stream creation", status)?;
        // SAFETY: the handle is a live effect, the name is zero-terminated and the stream
        // lives as long as the effect.
        let status =
            unsafe { (self.runtime.set_stream)(self.handle, CUDA_STREAM.as_ptr(), self.stream) };
        self.runtime.check("stream setting", status)
    }

    /// Sets the number parameter `name`.
    ///
    /// # Errors
    /// Returns an error if the effect rejects the name or the value.
    pub(crate) fn set_number(&mut self, name: &CStr, value: u32) -> Result<(), GeneratorError> {
        // SAFETY: the handle is a live effect and the name is zero-terminated.
        let status = unsafe { (self.runtime.set_u32)(self.handle, name.as_ptr(), value) };
        self.runtime.check("effect setting", status)
    }

    /// Tells the effect which image to use for `name`.
    ///
    /// The effect keeps the address of the image's description (see [`GpuImage`]), so
    /// `image` must live as long as the effect can still run. It may be moved.
    ///
    /// # Errors
    /// Returns an error if the effect rejects the image.
    pub(crate) fn set_image(
        &mut self,
        name: &CStr,
        image: &mut GpuImage,
    ) -> Result<(), GeneratorError> {
        // SAFETY: the handle is a live effect, the name is zero-terminated, and the caller
        // keeps the image's memory alive while the effect runs.
        let status = unsafe {
            (self.runtime.set_image)(self.handle, name.as_ptr(), &raw mut *image.descriptor)
        };
        self.runtime.check("effect image setting", status)
    }

    /// Loads the model for the settings made so far.
    ///
    /// # Errors
    /// Returns an error if no model fits the settings or the card.
    pub(crate) fn load(&mut self) -> Result<(), GeneratorError> {
        // SAFETY: the handle is a live effect.
        let status = unsafe { (self.runtime.load_effect)(self.handle) };
        self.runtime.check("model loading", status)
    }

    /// Runs the effect once and waits for it.
    ///
    /// # Errors
    /// Returns an error if the run fails.
    pub(crate) fn run(&mut self) -> Result<(), GeneratorError> {
        // SAFETY: the handle is a loaded effect whose images are alive (see `set_image`).
        let status = unsafe { (self.runtime.run_effect)(self.handle, 0) };
        self.runtime.check("frame generation", status)
    }
}

impl Drop for Effect {
    fn drop(&mut self) {
        // SAFETY: the handle came from `create_effect` and is not used again.
        unsafe { (self.runtime.destroy_effect)(self.handle) };
        if !self.stream.is_null() {
            // SAFETY: the stream came from `create_stream`, and the effect that used it is
            // gone. A failure leaves nothing to be done.
            let _ = unsafe { (self.runtime.destroy_stream)(self.stream) };
        }
    }
}
