//! Pictures in graphics card memory, and moving NV12 pictures to and from them. The runtime
//! converts between NV12 and RGB on the graphics card.

use std::ffi::c_void;

use capture_core::{ColourRange, Nv12Image};

use crate::runtime::Runtime;
use crate::yuv_colour_space::nv12_colour_space;
use crate::{GeneratorError, ffi};

/// An image whose memory the runtime allocated, freed when dropped.
pub(crate) struct GpuImage {
    runtime: Runtime,
    /// Boxed so that it stays at one address however the image is moved. The frame
    /// generation effect keeps the address it is given, although `nvVideoEffects.h` says it
    /// copies the description: with a moved description it refused to run, reporting a pixel
    /// format it does not accept.
    pub(crate) descriptor: Box<ffi::ImageDescriptor>,
}

impl GpuImage {
    /// An image with no memory yet, for the runtime to size as it needs (its "temporary"
    /// buffer for transfers).
    pub(crate) fn empty(runtime: Runtime) -> Self {
        Self { runtime, descriptor: Box::new(ffi::ImageDescriptor::EMPTY) }
    }

    /// A BGRA picture of `width` × `height` pixels on the graphics card.
    ///
    /// # Errors
    /// Returns an error if there is no such memory.
    pub(crate) fn bgra(runtime: Runtime, width: u32, height: u32) -> Result<Self, GeneratorError> {
        let mut image = Self::empty(runtime);
        // SAFETY: the descriptor is empty, as the function requires, and is freed on drop.
        let status = unsafe {
            (runtime.image_alloc)(
                &raw mut *image.descriptor,
                width,
                height,
                ffi::FORMAT_BGRA,
                ffi::TYPE_U8,
                ffi::LAYOUT_INTERLEAVED,
                ffi::MEMORY_GPU,
                0,
            )
        };
        runtime.check("image allocation", status)?;
        Ok(image)
    }

    /// Uploads `picture` into this image, converting it to RGB on the way.
    ///
    /// # Errors
    /// Returns an error if the runtime cannot do the transfer.
    pub(crate) fn upload(
        &mut self,
        picture: &Nv12Image,
        staging: &mut GpuImage,
        stream: ffi::Stream,
    ) -> Result<(), GeneratorError> {
        let bytes = picture.shared_bytes();
        let source = nv12_descriptor(
            &self.runtime,
            (picture.width(), picture.height()),
            picture.colour_range(),
            // Only ever read: the descriptor is passed as the transfer's source.
            bytes.as_ptr().cast_mut().cast(),
        )?;
        // SAFETY: `source` describes `bytes`, which holds a whole NV12 picture of that size
        // (an `Nv12Image` guarantees it) and lives past the call. A transfer from ordinary
        // memory has finished reading when it returns.
        let status = unsafe {
            (self.runtime.image_transfer)(
                &raw const source,
                &raw mut *self.descriptor,
                1.0,
                stream,
                &raw mut *staging.descriptor,
            )
        };
        self.runtime.check("picture upload", status)
    }

    /// Downloads this image as an NV12 picture of `width` × `height` pixels, which must be its
    /// own size, converting on the graphics card.
    ///
    /// # Errors
    /// Returns an error if the runtime cannot do the transfer.
    pub(crate) fn download(
        &self,
        (width, height): (usize, usize),
        colour_range: ColourRange,
        staging: &mut GpuImage,
        stream: ffi::Stream,
    ) -> Result<Nv12Image, GeneratorError> {
        let is_own_size =
            self.descriptor.width as usize == width && self.descriptor.height as usize == height;
        if !is_own_size {
            return Err(GeneratorError::MismatchedPictures);
        }
        let mut bytes = vec![0_u8; Nv12Image::byte_length(width, height)];
        let pixels = bytes.as_mut_ptr().cast();
        let mut destination =
            nv12_descriptor(&self.runtime, (width, height), colour_range, pixels)?;
        // SAFETY: `destination` describes `bytes`, which has room for a whole NV12 picture of
        // this size. A copy from the card to ordinary (not pinned) memory has finished
        // writing when the call returns, even on a stream:
        // https://docs.nvidia.com/cuda/cuda-runtime-api/api-sync-behavior.html
        let status = unsafe {
            (self.runtime.image_transfer)(
                &raw const *self.descriptor,
                &raw mut destination,
                1.0,
                stream,
                &raw mut *staging.descriptor,
            )
        };
        self.runtime.check("picture download", status)?;
        let picture = Nv12Image::new(width, height, bytes.into());
        let picture = picture.ok_or(GeneratorError::MismatchedPictures)?;
        Ok(picture.with_colour_range(colour_range))
    }
}

impl Drop for GpuImage {
    fn drop(&mut self) {
        // SAFETY: the descriptor is empty or was filled by the runtime, and is not used again.
        unsafe { (self.runtime.image_dealloc)(&raw mut *self.descriptor) };
    }
}

/// Describes a tightly packed NV12 picture at `pixels` in ordinary memory.
fn nv12_descriptor(
    runtime: &Runtime,
    (width, height): (usize, usize),
    colour_range: ColourRange,
    pixels: *mut c_void,
) -> Result<ffi::ImageDescriptor, GeneratorError> {
    let (Ok(width), Ok(height), Ok(pitch)) =
        (u32::try_from(width), u32::try_from(height), i32::try_from(width))
    else {
        return Err(GeneratorError::MismatchedPictures);
    };
    let mut descriptor = ffi::ImageDescriptor::EMPTY;
    // SAFETY: initialising only records the numbers and the pointer; no pixel is touched.
    let status = unsafe {
        (runtime.image_init)(
            &raw mut descriptor,
            width,
            height,
            pitch,
            pixels,
            ffi::FORMAT_YUV420,
            ffi::TYPE_U8,
            ffi::LAYOUT_NV12,
            ffi::MEMORY_CPU,
        )
    };
    runtime.check("image description", status)?;
    descriptor.colour_space = nv12_colour_space(colour_range);
    Ok(descriptor)
}
