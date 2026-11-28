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
//! With frame generation on (D-020) drawing is always paced, because in-between pictures are
//! timed against the display's refreshes. `in_between.rs` says which refresh shows what.
//!
//! A frame reaches the screen through GPUI's `surface()` with no conversion on the CPU. On
//! macOS the `CVPixelBuffer` goes to it as it is. On Windows the picture's memory is shared
//! with it and uploaded to the graphics card when drawn (D-018). See `frame_bridge`.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use capture_core::{
    CadenceTracker, FourCc, FrameMailbox, PacingCounts, PacingState, monotonic_micros,
};
use display_geometry::{AspectOverride, Rect, ScalingMode, Size, place_video};
use gpui::{AnyElement, Context, IntoElement, ObjectFit, Render, Window, div, prelude::*, px};

use crate::in_between::InBetweenPictures;
use crate::platform::{self, CapturedFrame};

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
    /// Present while frame generation is on.
    in_between: Option<InBetweenPictures>,
    /// Arrival time of the oldest picture taken but not yet drawn by itself, for the latency
    /// figure. With frame generation on, that includes the time it is held back.
    undrawn_arrival_micros: Option<u64>,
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
            in_between: None,
            undrawn_arrival_micros: None,
        }
    }

    /// Forgets the frame on screen, e.g. when switching devices.
    pub fn clear(&mut self) {
        self.current_frame = None;
        self.undrawn_arrival_micros = None;
        if let Some(in_between) = &mut self.in_between {
            *in_between = InBetweenPictures::default();
        }
        // Drain anything still in the slot from the old source.
        let _ = self.frames.take();
    }

    /// Turns frame generation on or off. It stays off where it cannot be offered.
    pub fn set_frame_generation(&mut self, is_on: bool) {
        let is_wanted = is_on && platform::CAN_MIX_PICTURES;
        if is_wanted != self.in_between.is_some() {
            self.in_between = is_wanted.then(InBetweenPictures::default);
        }
    }

    /// What frame generation is doing, or `None` while it is off.
    pub fn frame_generation_report(&self) -> Option<(PacingState, PacingCounts)> {
        self.in_between.as_ref().map(InBetweenPictures::report)
    }

    /// Whether the view is redrawing on every display refresh. Then a frame arriving needs no
    /// wake-up: the next refresh picks it up.
    pub fn is_paced(&self) -> bool {
        let wants_pacing = self.is_ui_animating || self.in_between.is_some();
        wants_pacing && self.last_new_frame_at.is_some_and(|at| at.elapsed() < PACING_HOLD)
    }

    /// Takes the newest frame from the mailbox, if any.
    fn pick_up_new_frame(&mut self) {
        let Some(frame) = self.frames.take() else { return };
        self.last_new_frame_at = Some(Instant::now());
        let is_new_picture = self
            .in_between
            .as_mut()
            .is_none_or(|in_between| in_between.frame_arrived(self.current_frame.as_ref(), &frame));
        if is_new_picture || self.undrawn_arrival_micros.is_none() {
            self.undrawn_arrival_micros = Some(frame.sample.arrival_micros);
        }
        self.current_frame = Some(frame);
    }

    /// The earlier picture to mix into the current one on this refresh. `None` draws the
    /// current picture by itself, which is when its wait since arriving is recorded.
    fn choose_earlier_picture(&mut self) -> Option<CapturedFrame> {
        let now_micros = monotonic_micros();
        let earlier = self
            .in_between
            .as_mut()
            .and_then(|in_between| in_between.earlier_for_refresh(now_micros));
        if earlier.is_none()
            && let Some(arrival_micros) = self.undrawn_arrival_micros.take()
            && let Ok(mut cadence) = self.cadence.lock()
        {
            cadence.record_paint_latency(now_micros.saturating_sub(arrival_micros));
        }
        earlier
    }

    /// Where the picture goes in the space the window leaves for it, in logical pixels.
    fn place(&self, frame: &CapturedFrame, window: &Window) -> Rect {
        let viewport = window.viewport_size();
        let video_size =
            Size { width: frame.buffer.width() as f32, height: frame.buffer.height() as f32 };
        let window_size = Size {
            width: f32::from(viewport.width),
            height: (f32::from(viewport.height) - self.reserved_height).max(0.0),
        };
        place_video(
            video_size,
            window_size,
            window.scale_factor(),
            self.scaling_mode,
            self.aspect_override,
        )
    }

    /// On macOS GPUI aborts the process if `surface()` gets anything but NV12 full range. The
    /// capture session always asks for it there, but we check rather than trust, and skip the
    /// frame instead of crashing.
    fn is_drawable(&mut self, frame: &CapturedFrame) -> bool {
        let format = frame.buffer.pixel_format();
        if can_draw(format) {
            return true;
        }
        if !self.has_warned_about_format {
            tracing::error!(%format, "cannot draw frames of this pixel format");
            self.has_warned_about_format = true;
        }
        false
    }
}

/// Whether frames of `format` can be drawn here: only `420f` by the macOS video surface,
/// either NV12 range by the Windows one.
fn can_draw(format: FourCc) -> bool {
    if cfg!(target_os = "macos") { format == FourCc::NV12_FULL_RANGE } else { format.is_nv12() }
}

impl Render for VideoView {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        self.pick_up_new_frame();
        if self.is_paced() {
            window.request_animation_frame();
        }
        let earlier = self.choose_earlier_picture();
        let container = div().size_full().relative().bg(gpui::black());
        let Some(frame) = self.current_frame.clone() else { return container };
        if !self.is_drawable(&frame) {
            return container;
        }

        let placement = self.place(&frame, window);
        let Some(picture) = picture_element(&frame, earlier.as_ref()) else { return container };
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

/// The frame as a GPU video surface, without copying it, with `earlier` mixed in if given.
fn picture_element(frame: &CapturedFrame, earlier: Option<&CapturedFrame>) -> Option<AnyElement> {
    let source = match earlier {
        Some(earlier) => {
            crate::frame_bridge::to_mixed_gpui_surface(&earlier.buffer, &frame.buffer)?
        }
        None => crate::frame_bridge::to_gpui_surface(&frame.buffer)?,
    };
    Some(gpui::surface(source).size_full().object_fit(ObjectFit::Fill).into_any_element())
}
