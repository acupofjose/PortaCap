//! Draws the newest captured frame. A small leaf view on purpose: it is
//! re-rendered for every frame, and notifying a leaf keeps GPUI from
//! rebuilding the overlays 60 times a second.
//!
//! Two ways to draw, chosen by the player view (`is_ui_animating`):
//! - **On arrival** (normal play): each new frame redraws at once, for the lowest latency and
//!   no dropped frames.
//! - **On display refresh** (while the settings sheet or a dialog is open or sliding): the
//!   view redraws on every display refresh and takes the newest frame then. Redraws off the
//!   display's beat take the drawable the next refresh needs, which held UI animations to
//!   60 fps on a 120 Hz display. Paced drawing costs up to one refresh of extra latency, and
//!   drops a frame when two arrive between refreshes (a 120 fps stick on a 120 Hz display), so
//!   it is used only while the UI is in front of the game. Measured 2026-11-24 on an MS2130.
//!
//! How a frame reaches the screen depends on the system. On macOS the `CVPixelBuffer` goes to
//! GPUI's `surface()` as it is, with no copy. GPUI has no video surface on Windows yet, so
//! there each new frame is converted to BGRA on the CPU and drawn as an image (D-018).

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use capture_core::{CadenceTracker, FourCc, FrameMailbox, monotonic_micros};
use display_geometry::{AspectOverride, ScalingMode, Size, place_video};
use gpui::{AnyElement, Context, IntoElement, ObjectFit, Render, Window, div, prelude::*, px};

use crate::platform::CapturedFrame;

/// While paced, keep redrawing on every display refresh for this long after the last new frame. Longer than
/// any frame gap of a live source (a 24 fps source is 42 ms), so pacing never stops mid-stream;
/// short enough that a stopped source lets the window go idle.
const PACING_HOLD: Duration = Duration::from_millis(250);

/// Shows frames from the capture mailbox, placed by the scaling mode.
pub struct VideoView {
    frames: FrameMailbox<CapturedFrame>,
    cadence: Arc<Mutex<CadenceTracker>>,
    /// The frame on screen. Kept until a newer one arrives, so GPUI can
    /// redraw (resize, overlays) without waiting for the device.
    current_frame: Option<CapturedFrame>,
    has_warned_about_format: bool,
    /// When a new frame was last taken from the mailbox.
    last_new_frame_at: Option<Instant>,
    /// How the picture is fitted into the window.
    pub scaling_mode: ScalingMode,
    /// Forced picture shape, if any.
    pub aspect_override: AspectOverride,
    /// Height in logical pixels the title bar and status bar take from the window. The picture
    /// is placed in what is left, so integer and 1:1 scaling stay exact.
    pub reserved_height: f32,
    /// Set by the player while UI over the picture is open or animating; then frames are drawn
    /// on display refreshes instead of on arrival.
    pub is_ui_animating: bool,
    /// The image made from the frame on screen, and that frame's arrival time, so a redraw
    /// without a new frame does not convert it again.
    #[cfg(target_os = "windows")]
    converted_image: Option<(u64, Arc<gpui::RenderImage>)>,
}

impl VideoView {
    /// Creates the view over a shared mailbox and cadence tracker.
    pub fn new(
        frames: FrameMailbox<CapturedFrame>,
        cadence: Arc<Mutex<CadenceTracker>>,
        scaling_mode: ScalingMode,
        aspect_override: AspectOverride,
    ) -> Self {
        Self {
            frames,
            cadence,
            current_frame: None,
            has_warned_about_format: false,
            last_new_frame_at: None,
            scaling_mode,
            aspect_override,
            reserved_height: 0.0,
            is_ui_animating: false,
            #[cfg(target_os = "windows")]
            converted_image: None,
        }
    }

    /// Forgets the frame on screen, e.g. when switching devices.
    pub fn clear(&mut self) {
        self.current_frame = None;
        // Drain anything still in the slot from the old source.
        let _ = self.frames.take();
    }

    /// Whether the view is redrawing on every display refresh. Then a frame arriving needs no
    /// wake-up: the next refresh picks it up.
    pub fn is_paced(&self) -> bool {
        self.is_ui_animating && self.last_new_frame_at.is_some_and(|at| at.elapsed() < PACING_HOLD)
    }

    /// Takes the newest frame from the mailbox, if any, and records how long
    /// it waited between arriving and being drawn.
    fn pick_up_new_frame(&mut self) {
        let Some(frame) = self.frames.take() else { return };
        self.last_new_frame_at = Some(Instant::now());
        let waited_micros = monotonic_micros().saturating_sub(frame.sample.arrival_micros);
        if let Ok(mut cadence) = self.cadence.lock() {
            cadence.record_paint_latency(waited_micros);
        }
        self.current_frame = Some(frame);
    }

    /// GPUI aborts the process if `surface()` gets anything but NV12
    /// full range (and the Windows conversion reads only NV12). The capture session always asks for it, but we check
    /// rather than trust, and skip the frame instead of crashing.
    fn is_drawable(&mut self, frame: &CapturedFrame) -> bool {
        let format = frame.buffer.pixel_format();
        if format == FourCc::NV12_FULL_RANGE {
            return true;
        }
        if !self.has_warned_about_format {
            tracing::error!(%format, "frame is not 420f; GPUI cannot draw it");
            self.has_warned_about_format = true;
        }
        false
    }
}

impl Render for VideoView {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        self.pick_up_new_frame();
        if self.is_paced() {
            window.request_animation_frame();
        }
        let container = div().size_full().relative().bg(gpui::black());
        let Some(frame) = self.current_frame.clone() else { return container };
        if !self.is_drawable(&frame) {
            return container;
        }

        let viewport = window.viewport_size();
        let video_size =
            Size { width: frame.buffer.width() as f32, height: frame.buffer.height() as f32 };
        let window_size = Size {
            width: f32::from(viewport.width),
            height: (f32::from(viewport.height) - self.reserved_height).max(0.0),
        };
        let placement = place_video(
            video_size,
            window_size,
            window.scale_factor(),
            self.scaling_mode,
            self.aspect_override,
        );
        let Some(picture) = self.picture_element(&frame, window) else { return container };
        container.child(
            div()
                .absolute()
                .left(px(placement.x))
                .top(px(placement.y))
                .w(px(placement.width))
                .h(px(placement.height))
                .child(picture),
        )
    }
}

impl VideoView {
    /// The frame as a GPU video surface, without copying it.
    #[cfg(target_os = "macos")]
    #[allow(clippy::unused_self, reason = "same signature as the Windows version")]
    fn picture_element(
        &mut self,
        frame: &CapturedFrame,
        _window: &mut Window,
    ) -> Option<AnyElement> {
        let pixel_buffer = crate::frame_bridge::to_gpui_pixel_buffer(&frame.buffer)?;
        Some(gpui::surface(pixel_buffer).size_full().object_fit(ObjectFit::Fill).into_any_element())
    }

    /// The frame as a BGRA image. Converted once per new frame; the image it replaces is
    /// removed from GPUI's texture atlas, which otherwise keeps every image ever drawn.
    #[cfg(target_os = "windows")]
    fn picture_element(
        &mut self,
        frame: &CapturedFrame,
        window: &mut Window,
    ) -> Option<AnyElement> {
        let arrival = frame.sample.arrival_micros;
        let is_converted = self.converted_image.as_ref().is_some_and(|(at, _)| *at == arrival);
        if !is_converted {
            let image = Arc::new(to_render_image(&frame.buffer)?);
            if let Some((_, old)) = self.converted_image.replace((arrival, image))
                && let Err(error) = window.drop_image(old)
            {
                tracing::warn!(%error, "could not free the previous video frame");
            }
        }
        let (_, image) = self.converted_image.as_ref()?;
        let source = gpui::ImageSource::Render(Arc::clone(image));
        Some(gpui::img(source).size_full().object_fit(ObjectFit::Fill).into_any_element())
    }
}

/// Converts an NV12 frame into a GPUI image (BGRA bytes, despite the `RgbaImage` container).
#[cfg(target_os = "windows")]
fn to_render_image(buffer: &capture_core::Nv12Image) -> Option<gpui::RenderImage> {
    let mut bgra = Vec::new();
    buffer.write_bgra(&mut bgra);
    let width = u32::try_from(buffer.width()).ok()?;
    let height = u32::try_from(buffer.height()).ok()?;
    let pixels = image::RgbaImage::from_raw(width, height, bgra)?;
    Some(gpui::RenderImage::new(vec![image::Frame::new(pixels)]))
}
