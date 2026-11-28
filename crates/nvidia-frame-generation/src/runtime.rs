//! The loaded NVIDIA runtime: the functions PortaCap calls, and turning their status numbers
//! into errors.

use std::ffi::CStr;
use std::path::Path;

use crate::library::Library;
use crate::{GeneratorError, RUNTIME_LIBRARIES, ffi, missing_libraries};

/// Functions of the image and video effect libraries. Copying it copies pointers into
/// libraries that stay loaded.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Runtime {
    pub(crate) image_init: ffi::ImageInit,
    pub(crate) image_alloc: ffi::ImageAlloc,
    pub(crate) image_dealloc: ffi::ImageDealloc,
    pub(crate) image_transfer: ffi::ImageTransfer,
    pub(crate) create_effect: ffi::CreateEffect,
    pub(crate) destroy_effect: ffi::DestroyEffect,
    pub(crate) set_u32: ffi::SetU32,
    pub(crate) set_image: ffi::SetImage,
    pub(crate) create_stream: ffi::CreateStream,
    pub(crate) destroy_stream: ffi::DestroyStream,
    pub(crate) set_stream: ffi::SetStream,
    pub(crate) load_effect: ffi::LoadEffect,
    pub(crate) run_effect: ffi::RunEffect,
    error_string: Option<ffi::ErrorString>,
}

impl Runtime {
    /// Loads the libraries from `folder`.
    ///
    /// # Errors
    /// Returns what is missing or cannot be loaded.
    pub(crate) fn load(folder: &Path) -> Result<Self, GeneratorError> {
        let missing = missing_libraries(folder);
        // Loading needs an absolute path, whatever the user typed.
        let absolute = std::path::absolute(folder).unwrap_or_else(|_| folder.to_path_buf());
        if !missing.is_empty() {
            return Err(GeneratorError::MissingLibraries { folder: absolute, missing });
        }
        let [images, effects, frame_generation] =
            RUNTIME_LIBRARIES.map(|name| Library::load(&absolute.join(name)));
        let (images, effects) = (images?, effects?);
        // The effects library finds the feature by its name once it is loaded.
        frame_generation?;
        Self::look_up(images, effects)
    }

    fn look_up(images: Library, effects: Library) -> Result<Self, GeneratorError> {
        // SAFETY: each name is paired with the type that `ffi` declares for it from NVIDIA's
        // headers.
        unsafe {
            Ok(Self {
                image_init: images.function(c"NvCVImage_Init")?,
                image_alloc: images.function(c"NvCVImage_Alloc")?,
                image_dealloc: images.function(c"NvCVImage_Dealloc")?,
                image_transfer: images.function(c"NvCVImage_Transfer")?,
                create_effect: effects.function(c"NvVFX_CreateEffect")?,
                destroy_effect: effects.function(c"NvVFX_DestroyEffect")?,
                set_u32: effects.function(c"NvVFX_SetU32")?,
                set_image: effects.function(c"NvVFX_SetImage")?,
                create_stream: effects.function(c"NvVFX_CudaStreamCreate")?,
                destroy_stream: effects.function(c"NvVFX_CudaStreamDestroy")?,
                set_stream: effects.function(c"NvVFX_SetCudaStream")?,
                load_effect: effects.function(c"NvVFX_Load")?,
                run_effect: effects.function(c"NvVFX_Run")?,
                error_string: images.function(c"NvCV_GetErrorStringFromCode").ok(),
            })
        }
    }

    /// `Ok` for a successful status, otherwise an error naming the `step`.
    pub(crate) fn check(
        &self,
        step: &'static str,
        status: ffi::Status,
    ) -> Result<(), GeneratorError> {
        if status == ffi::SUCCESS {
            return Ok(());
        }
        Err(GeneratorError::Call { step, status, description: self.describe(status) })
    }

    fn describe(&self, status: ffi::Status) -> String {
        let Some(error_string) = self.error_string else {
            return "no description".to_string();
        };
        // SAFETY: the function takes any status number and returns a pointer to a constant
        // zero-terminated string, or null.
        let text = unsafe { error_string(status) };
        if text.is_null() {
            return "no description".to_string();
        }
        // SAFETY: checked for null above; the string lives as long as the library.
        unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned()
    }
}
