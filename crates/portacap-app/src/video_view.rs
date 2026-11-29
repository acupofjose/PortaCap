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
//! While frame generation runs (D-020) drawing is paced too, because in-between pictures are
//! timed against the display's refreshes. Each frame is still taken as it arrives, so that the
//! picture in between is asked for at once. `in_between.rs` says which refresh shows what. Once
//! it has failed, plain video is drawn on arrival again.
//!
//! A frame reaches the screen through GPUI's `surface()` with no conversion on the CPU. On
//! macOS the `CVPixelBuffer` goes to it as it is. On Windows the picture's memory is shared
//! with it and uploaded to the graphics card when drawn (D-018). See `frame_bridge`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use capture_core::{
    CadenceTracker, FourCc, FrameMailbox, PacingCounts, PacingState, monotonic_micros,
};
use display_geometry::{AspectOverride, Rect, ScalingMode, Size, place_video};
use gpui::{AnyElement, Context, IntoElement, ObjectFit, Render, Window, div, prelude::*, px};

use crate::in_between::{InBetweenPictures, RefreshPicture};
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
    /// How the picture is fitted into the window; a copy of the setting (D-023).
    scaling_mode: ScalingMode,
    /// Forced picture shape, if any; a copy of the setting.
    aspect_override: AspectOverride,
    /// Height in logical pixels the title bar and status bar take from the window. The picture
    /// is placed in what is left, so integer and 1:1 scaling stay exact.
    pub reserved_height: f32,
    /// Set by the player while UI over the picture is open or animating; then frames are drawn
    /// on display refreshes instead of on arrival.
    pub is_ui_animating: bool,
    /// Present while frame generation is on.
    in_between: Option<InBetweenPictures>,
    /// The NVIDIA runtime folder last asked for.
    nvidia_folder: Option<PathBuf>,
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
            nvidia_folder: None,
            undrawn_arrival_micros: None,
        }
    }

    /// Forgets the frame on screen, e.g. when switching devices.
    pub fn clear(&mut self) {
        self.current_frame = None;
        self.undrawn_arrival_micros = None;
        if let Some(in_between) = &mut self.in_between {
            in_between.forget_pictures();
        }
        // Drain anything still in the slot from the old source.
        let _ = self.frames.take();
    }

    /// Fits the picture with `scaling_mode` and `aspect_override` from now on. The settings
    /// own these values; this view only draws with them.
    pub fn set_picture_fit(&mut self, scaling_mode: ScalingMode, aspect_override: AspectOverride) {
        self.scaling_mode = scaling_mode;
        self.aspect_override = aspect_override;
    }

    /// Turns frame generation on or off, made by the NVIDIA card when `nvidia_folder` holds
    /// its runtime. It stays off where it cannot be offered.
    pub fn set_frame_generation(&mut self, is_on: bool, nvidia_folder: Option<&Path>) {
        let is_wanted = is_on && platform::CAN_MIX_PICTURES;
        let is_same_folder = self.nvidia_folder.as_deref() == nvidia_folder;
        if is_wanted == self.in_between.is_some() && is_same_folder {
            return;
        }
        self.nvidia_folder = nvidia_folder.map(Path::to_path_buf);
        self.in_between = is_wanted.then(|| InBetweenPictures::start(nvidia_folder));
    }

    /// Why NVIDIA frame generation has stopped, if it has.
    pub fn frame_generation_failure(&self) -> Option<&str> {
        self.in_between.as_ref().and_then(InBetweenPictures::failure)
    }

    /// The same, but only the first time after it happened, to tell the user once.
    pub fn take_new_frame_generation_failure(&mut self) -> Option<String> {
        self.in_between.as_mut().and_then(InBetweenPictures::take_new_failure)
    }

    /// What frame generation is doing, or `None` while it is off.
    pub fn frame_generation_report(&self) -> Option<(PacingState, PacingCounts)> {
        self.in_between.as_ref().map(InBetweenPictures::report)
    }

    /// Called as a frame arrives. Returns whether the view must be redrawn for it; while it
    /// follows the display, the next refresh does that.
    pub fn note_arrived_frame(&mut self) -> bool {
        if !self.is_paced() {
            return true;
        }
        // The picture in between must be asked for at once: leaving the frame for the next
        // refresh to pick up uses up much of the time there is to make it.
        if self.makes_in_between() {
            self.pick_up_new_frame();
        }
        false
    }

    /// Whether the view is redrawing on every display refresh.
    fn is_paced(&self) -> bool {
        let wants_pacing = self.is_ui_animating || self.makes_in_between();
        wants_pacing && self.last_new_frame_at.is_some_and(|at| at.elapsed() < PACING_HOLD)
    }

    fn makes_in_between(&self) -> bool {
        self.in_between.as_ref().is_some_and(InBetweenPictures::is_running)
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

    /// What this refresh shows. When that is the newest picture by itself, its wait since
    /// arriving is recorded.
    fn choose_picture(&mut self) -> RefreshPicture {
        let now_micros = monotonic_micros();
        let choice = self.in_between.as_mut().map_or(RefreshPicture::Newest, |in_between| {
            in_between.picture_for_refresh(now_micros)
        });
        if matches!(choice, RefreshPicture::Newest)
            && let Some(arrival_micros) = self.undrawn_arrival_micros.take()
            && let Ok(mut cadence) = self.cadence.lock()
        {
            cadence.record_paint_latency(now_micros.saturating_sub(arrival_micros));
        }
        choice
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

/// Whether frames of `format` can be drawn here: only `420f` by the Metal video surface
/// (macOS and iPadOS), either NV12 range by the Windows one.
fn can_draw(format: FourCc) -> bool {
    if cfg!(any(target_os = "macos", target_os = "ios")) {
        format == FourCc::NV12_FULL_RANGE
    } else {
        format.is_nv12()
    }
}

impl Render for VideoView {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        self.pick_up_new_frame();
        if self.is_paced() {
            window.request_animation_frame();
        }
        let choice = self.choose_picture();
        let container = div().size_full().relative().bg(gpui::black());
        let Some(frame) = self.current_frame.clone() else { return container };
        if !self.is_drawable(&frame) {
            return container;
        }

        let placement = self.place(&frame, window);
        let Some(picture) = picture_element(&frame, &choice) else { return container };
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

/// The chosen picture as a GPU video surface, without copying it; `newest` is the frame on
/// screen, which the choice may replace or mix into.
fn picture_element(newest: &CapturedFrame, choice: &RefreshPicture) -> Option<AnyElement> {
    let source = match choice {
        RefreshPicture::Newest => crate::frame_bridge::to_gpui_surface(&newest.buffer)?,
        RefreshPicture::Earlier(other) | RefreshPicture::Made(other) => {
            crate::frame_bridge::to_gpui_surface(&other.buffer)?
        }
        RefreshPicture::Mixed(earlier) => {
            crate::frame_bridge::to_mixed_gpui_surface(&earlier.buffer, &newest.buffer)?
        }
    };
    Some(gpui::surface(source).size_full().object_fit(ObjectFit::Fill).into_any_element())
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use capture_core::{FrameSample, Nv12Image};

    use super::*;

    /// A paced view with a frame waiting in its mailbox.
    fn paced_view_with_a_waiting_frame() -> (VideoView, FrameMailbox<CapturedFrame>) {
        let frames = FrameMailbox::new();
        let cadence = Arc::new(Mutex::new(CadenceTracker::default()));
        let mut view =
            VideoView::new(frames.clone(), cadence, ScalingMode::Fit, AspectOverride::Source);
        view.last_new_frame_at = Some(Instant::now());
        let bytes = vec![0; Nv12Image::byte_length(8, 8)];
        let buffer = Nv12Image::new(8, 8, bytes.into()).expect("valid picture");
        let sample = FrameSample { arrival_micros: 1, is_blank: false, fingerprint: 1 };
        frames.put(CapturedFrame { buffer, sample }, sample.fingerprint);
        (view, frames)
    }

    #[test]
    fn frame_generation_takes_a_frame_as_it_arrives() {
        let (mut view, frames) = paced_view_with_a_waiting_frame();
        view.set_frame_generation(true, None);
        assert!(!view.note_arrived_frame(), "the next refresh draws it");
        assert!(frames.take().is_none());
        assert!(view.current_frame.is_some());
    }

    #[test]
    fn a_view_paced_for_the_interface_takes_frames_on_refreshes() {
        let (mut view, frames) = paced_view_with_a_waiting_frame();
        view.is_ui_animating = true;
        assert!(!view.note_arrived_frame());
        assert!(frames.take().is_some());
    }

    #[test]
    fn an_idle_view_is_woken_for_a_frame() {
        let (mut view, frames) = paced_view_with_a_waiting_frame();
        assert!(view.note_arrived_frame());
        assert!(frames.take().is_some(), "the redraw takes it");
    }
}
