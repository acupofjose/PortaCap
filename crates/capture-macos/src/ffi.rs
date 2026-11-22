//! Hand-written declarations for the few CoreMedia, CoreVideo and
//! CoreFoundation C functions we call.
//!
//! These C signatures have been stable for over a decade. Declaring them
//! ourselves keeps us independent of how the generated binding crates name
//! and wrap them, which has changed between objc2 releases.

use std::ffi::c_void;

/// A pointer to any CoreFoundation-style object (`CFTypeRef`).
pub type CfObject = *const c_void;

/// `CMVideoDimensions`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct VideoDimensions {
    pub width: i32,
    pub height: i32,
}

/// `kCVPixelBufferLock_ReadOnly`.
pub const LOCK_READ_ONLY: u64 = 1;
/// `kCVReturnSuccess`.
pub const CV_RETURN_SUCCESS: i32 = 0;

#[link(name = "CoreMedia", kind = "framework")]
unsafe extern "C" {
    /// Returns the image buffer of a sample buffer, *not* retained.
    pub fn CMSampleBufferGetImageBuffer(sample_buffer: CfObject) -> *mut c_void;
    /// Four-character code of a format description.
    pub fn CMFormatDescriptionGetMediaSubType(description: CfObject) -> u32;
    /// Encoded width and height of a video format description.
    pub fn CMVideoFormatDescriptionGetDimensions(description: CfObject) -> VideoDimensions;
}

#[link(name = "CoreVideo", kind = "framework")]
unsafe extern "C" {
    pub fn CVPixelBufferGetWidth(pixel_buffer: CfObject) -> usize;
    pub fn CVPixelBufferGetHeight(pixel_buffer: CfObject) -> usize;
    pub fn CVPixelBufferGetPixelFormatType(pixel_buffer: CfObject) -> u32;
    pub fn CVPixelBufferIsPlanar(pixel_buffer: CfObject) -> u8;
    pub fn CVPixelBufferLockBaseAddress(pixel_buffer: CfObject, flags: u64) -> i32;
    pub fn CVPixelBufferUnlockBaseAddress(pixel_buffer: CfObject, flags: u64) -> i32;
    pub fn CVPixelBufferGetBaseAddress(pixel_buffer: CfObject) -> *mut c_void;
    pub fn CVPixelBufferGetBytesPerRow(pixel_buffer: CfObject) -> usize;
    pub fn CVPixelBufferGetBaseAddressOfPlane(pixel_buffer: CfObject, plane: usize) -> *mut c_void;
    pub fn CVPixelBufferGetBytesPerRowOfPlane(pixel_buffer: CfObject, plane: usize) -> usize;
    pub fn CVPixelBufferGetHeightOfPlane(pixel_buffer: CfObject, plane: usize) -> usize;
    /// Creates a pixel buffer. The result is returned retained (+1).
    pub fn CVPixelBufferCreate(
        allocator: CfObject,
        width: usize,
        height: usize,
        pixel_format: u32,
        attributes: CfObject,
        pixel_buffer_out: *mut *mut c_void,
    ) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    pub fn CFRetain(object: CfObject) -> CfObject;
    pub fn CFRelease(object: CfObject);
}
