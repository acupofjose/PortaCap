//! NVIDIA's types and function signatures, as its headers `nvCVImage.h`, `nvCVStatus.h` and
//! `nvVideoEffects.h` declare them (MIT licence, from
//! <https://github.com/NVIDIA-Maxine/Maxine-VFX-SDK>). Only what PortaCap calls is here.

use std::ffi::{c_char, c_void};

/// `NvCV_Status`; zero is success.
pub(crate) type Status = i32;
/// `NVCV_SUCCESS`.
pub(crate) const SUCCESS: Status = 0;

/// `NVCV_BGRA`, a pixel format.
pub(crate) const FORMAT_BGRA: i32 = 7;
/// `NVCV_YUV420`, a pixel format.
pub(crate) const FORMAT_YUV420: i32 = 10;
/// `NVCV_U8`, a component type.
pub(crate) const TYPE_U8: i32 = 1;
/// `NVCV_INTERLEAVED`, a layout: the components of a pixel next to each other.
pub(crate) const LAYOUT_INTERLEAVED: u32 = 0;
/// `NVCV_NV12`, a layout: a luma plane followed by interleaved Cb, Cr rows.
pub(crate) const LAYOUT_NV12: u32 = 7;
/// `NVCV_CPU`, ordinary memory.
pub(crate) const MEMORY_CPU: u32 = 0;
/// `NVCV_GPU`, graphics card memory.
pub(crate) const MEMORY_GPU: u32 = 1;

/// `NvCVImage`: describes a picture's size, format and memory. All zeros is a valid empty
/// image.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub(crate) struct ImageDescriptor {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) pitch: i32,
    pub(crate) pixel_format: i32,
    pub(crate) component_type: i32,
    pub(crate) pixel_bytes: u8,
    pub(crate) component_bytes: u8,
    pub(crate) component_count: u8,
    pub(crate) layout: u8,
    pub(crate) memory_space: u8,
    pub(crate) colour_space: u8,
    pub(crate) reserved: [u8; 2],
    pub(crate) pixels: *mut c_void,
    pub(crate) delete_pointer: *mut c_void,
    pub(crate) delete_function: Option<unsafe extern "C" fn(*mut c_void)>,
    pub(crate) buffer_bytes: u64,
}

// The runtime writes whole descriptors, so a wrong size would corrupt memory.
const _: () = assert!(size_of::<ImageDescriptor>() == 64);

impl ImageDescriptor {
    /// An image with no memory.
    pub(crate) const EMPTY: Self = Self {
        width: 0,
        height: 0,
        pitch: 0,
        pixel_format: 0,
        component_type: 0,
        pixel_bytes: 0,
        component_bytes: 0,
        component_count: 0,
        layout: 0,
        memory_space: 0,
        colour_space: 0,
        reserved: [0; 2],
        pixels: std::ptr::null_mut(),
        delete_pointer: std::ptr::null_mut(),
        delete_function: None,
        buffer_bytes: 0,
    };
}

/// `NvVFX_Handle`, an effect the runtime owns.
pub(crate) type EffectHandle = *mut c_void;
/// `CUstream`; null is the default stream.
pub(crate) type Stream = *mut c_void;

/// `NvCVImage_Init`.
pub(crate) type ImageInit = unsafe extern "C" fn(
    image: *mut ImageDescriptor,
    width: u32,
    height: u32,
    pitch: i32,
    pixels: *mut c_void,
    pixel_format: i32,
    component_type: i32,
    layout: u32,
    memory_space: u32,
) -> Status;
/// `NvCVImage_Alloc`.
pub(crate) type ImageAlloc = unsafe extern "C" fn(
    image: *mut ImageDescriptor,
    width: u32,
    height: u32,
    pixel_format: i32,
    component_type: i32,
    layout: u32,
    memory_space: u32,
    alignment: u32,
) -> Status;
/// `NvCVImage_Dealloc`.
pub(crate) type ImageDealloc = unsafe extern "C" fn(image: *mut ImageDescriptor);
/// `NvCVImage_Transfer`: copies and converts, between ordinary and graphics card memory.
pub(crate) type ImageTransfer = unsafe extern "C" fn(
    source: *const ImageDescriptor,
    destination: *mut ImageDescriptor,
    scale: f32,
    stream: Stream,
    staging: *mut ImageDescriptor,
) -> Status;
/// `NvCV_GetErrorStringFromCode`.
pub(crate) type ErrorString = unsafe extern "C" fn(status: Status) -> *const c_char;
/// `NvVFX_CreateEffect`.
pub(crate) type CreateEffect =
    unsafe extern "C" fn(selector: *const c_char, effect: *mut EffectHandle) -> Status;
/// `NvVFX_DestroyEffect`.
pub(crate) type DestroyEffect = unsafe extern "C" fn(effect: EffectHandle);
/// `NvVFX_SetU32`.
pub(crate) type SetU32 =
    unsafe extern "C" fn(effect: EffectHandle, name: *const c_char, value: u32) -> Status;
/// `NvVFX_SetImage`.
pub(crate) type SetImage = unsafe extern "C" fn(
    effect: EffectHandle,
    name: *const c_char,
    image: *mut ImageDescriptor,
) -> Status;
/// `NvVFX_CudaStreamCreate`.
pub(crate) type CreateStream = unsafe extern "C" fn(stream: *mut Stream) -> Status;
/// `NvVFX_CudaStreamDestroy`.
pub(crate) type DestroyStream = unsafe extern "C" fn(stream: Stream) -> Status;
/// `NvVFX_SetCudaStream`.
pub(crate) type SetStream =
    unsafe extern "C" fn(effect: EffectHandle, name: *const c_char, stream: Stream) -> Status;
/// `NvVFX_Load`.
pub(crate) type LoadEffect = unsafe extern "C" fn(effect: EffectHandle) -> Status;
/// `NvVFX_Run`.
pub(crate) type RunEffect = unsafe extern "C" fn(effect: EffectHandle, is_async: i32) -> Status;
