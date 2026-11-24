//! The Objective-C object AVFoundation calls with every captured frame.

use std::ffi::c_void;

use capture_core::{FrameSample, monotonic_micros};
use objc2::rc::Retained;
use objc2::runtime::NSObjectProtocol;
use objc2::{AllocAnyThread, DefinedClass, define_class, msg_send};
use objc2_av_foundation::{
    AVCaptureConnection, AVCaptureOutput, AVCaptureVideoDataOutputSampleBufferDelegate,
};
use objc2_core_media::CMSampleBuffer;
use objc2_foundation::NSObject;

use crate::pixel_buffer::PixelBuffer;
use crate::{CaptureSinks, CapturedFrame, ffi};

/// State the delegate carries: where frames go.
pub(crate) struct DelegateState {
    sinks: CaptureSinks,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and this class does
    // not implement `Drop` (the ivars are dropped by objc2 for us).
    #[unsafe(super(NSObject))]
    #[name = "PortaCapVideoSampleDelegate"]
    #[ivars = DelegateState]
    pub(crate) struct VideoSampleDelegate;

    // SAFETY: NSObjectProtocol has no extra requirements.
    unsafe impl NSObjectProtocol for VideoSampleDelegate {}

    // SAFETY: the method below has the exact selector and argument types of
    // the protocol method.
    unsafe impl AVCaptureVideoDataOutputSampleBufferDelegate for VideoSampleDelegate {
        /// Runs on our serial capture queue for every frame. Must be quick:
        /// while it runs, AVFoundation holds the next frame back.
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        fn capture_output_did_output_sample_buffer(
            &self,
            _output: &AVCaptureOutput,
            sample_buffer: &CMSampleBuffer,
            _connection: &AVCaptureConnection,
        ) {
            self.handle_sample_buffer(sample_buffer);
        }
    }
);

impl VideoSampleDelegate {
    /// Creates a delegate that delivers frames into `sinks`.
    pub(crate) fn new(sinks: CaptureSinks) -> Retained<Self> {
        let this = Self::alloc().set_ivars(DelegateState { sinks });
        // SAFETY: `init` on a freshly allocated NSObject subclass is always valid.
        unsafe { msg_send![super(this), init] }
    }

    fn handle_sample_buffer(&self, sample_buffer: &CMSampleBuffer) {
        let arrival_micros = monotonic_micros();
        let raw_sample = std::ptr::from_ref(sample_buffer).cast::<c_void>();
        // SAFETY: `raw_sample` is the live sample buffer AVFoundation passed in;
        // the image buffer it returns is not retained, so we retain it below.
        let raw_image = unsafe { ffi::CMSampleBufferGetImageBuffer(raw_sample) };
        // SAFETY: `raw_image` is null or a CVPixelBuffer owned by the sample buffer.
        let Some(buffer) = (unsafe { PixelBuffer::retain_from_raw(raw_image) }) else {
            return;
        };
        let luma = buffer.luma_summary();
        let sample =
            FrameSample { arrival_micros, is_blank: luma.is_blank, fingerprint: luma.fingerprint };
        self.ivars().sinks.deliver(CapturedFrame { buffer, sample });
    }
}
