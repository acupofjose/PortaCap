//! Where to draw the video inside the window.
//!
//! Pure functions, no UI types, so every scaling mode is unit-tested.
//! Window sizes are in *points* (what GPUI calls pixels); video sizes are in
//! real *pixels*. `scale_factor` is pixels per point (2.0 on Retina).

/// How the video is fitted into the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScalingMode {
    /// Whole picture visible, black bars where needed. The default.
    #[default]
    Fit,
    /// Window fully covered, edges cropped.
    Fill,
    /// Window fully covered, picture distorted.
    Stretch,
    /// Largest whole-number multiple that fits. Sharp pixels for 720p and retro.
    Integer,
    /// One video pixel per screen pixel, centred.
    Native,
}

impl ScalingMode {
    /// Every mode, in the order the "next scaling mode" key walks through them.
    pub const ALL: [Self; 5] = [Self::Fit, Self::Fill, Self::Stretch, Self::Integer, Self::Native];

    /// The mode after this one, wrapping around.
    #[must_use]
    pub fn next(self) -> Self {
        let position = Self::ALL.iter().position(|mode| *mode == self).unwrap_or(0);
        Self::ALL[(position + 1) % Self::ALL.len()]
    }

    /// Name for the UI and the settings file.
    pub fn label(self) -> &'static str {
        match self {
            Self::Fit => "fit",
            Self::Fill => "fill",
            Self::Stretch => "stretch",
            Self::Integer => "integer",
            Self::Native => "1:1",
        }
    }

    /// Reads a label written by [`ScalingMode::label`].
    pub fn from_label(label: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.label() == label)
    }

    /// True if the result should be drawn with nearest-neighbour sampling.
    pub fn wants_sharp_pixels(self) -> bool {
        matches!(self, Self::Integer | Self::Native)
    }
}

/// Override for the picture's shape, for sources that send 4:3 inside 16:9.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AspectOverride {
    /// Use the shape of the video frame.
    #[default]
    Source,
    /// Force 16:9.
    Widescreen,
    /// Force 4:3.
    Standard,
}

impl AspectOverride {
    /// Every override, in "next" order.
    pub const ALL: [Self; 3] = [Self::Source, Self::Widescreen, Self::Standard];

    /// The override after this one, wrapping around.
    #[must_use]
    pub fn next(self) -> Self {
        let position = Self::ALL.iter().position(|aspect| *aspect == self).unwrap_or(0);
        Self::ALL[(position + 1) % Self::ALL.len()]
    }

    /// Name for the UI and the settings file.
    pub fn label(self) -> &'static str {
        match self {
            Self::Source => "source",
            Self::Widescreen => "16:9",
            Self::Standard => "4:3",
        }
    }

    /// Reads a label written by [`AspectOverride::label`].
    pub fn from_label(label: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|aspect| aspect.label() == label)
    }

    fn ratio(self) -> Option<f32> {
        match self {
            Self::Source => None,
            Self::Widescreen => Some(16.0 / 9.0),
            Self::Standard => Some(4.0 / 3.0),
        }
    }
}

/// A width and height.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Size {
    /// Horizontal extent.
    pub width: f32,
    /// Vertical extent.
    pub height: f32,
}

/// A rectangle in window points. May reach outside the window (Fill, Native).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    /// Left edge.
    pub x: f32,
    /// Top edge.
    pub y: f32,
    /// Width.
    pub width: f32,
    /// Height.
    pub height: f32,
}

/// Works out where to draw a `video` frame (pixels) inside a `window`
/// (points) on a display with `scale_factor` pixels per point.
pub fn place_video(
    video: Size,
    window: Size,
    scale_factor: f32,
    mode: ScalingMode,
    aspect: AspectOverride,
) -> Rect {
    let is_degenerate =
        video.width <= 0.0 || video.height <= 0.0 || window.width <= 0.0 || window.height <= 0.0;
    if is_degenerate {
        return Rect {
            x: 0.0,
            y: 0.0,
            width: window.width.max(0.0),
            height: window.height.max(0.0),
        };
    }
    let scale_factor = if scale_factor > 0.0 { scale_factor } else { 1.0 };
    let shaped_video = apply_aspect(video, aspect);

    let size = match mode {
        ScalingMode::Fit => scale_uniformly(shaped_video, window, f32::min),
        ScalingMode::Fill => scale_uniformly(shaped_video, window, f32::max),
        ScalingMode::Stretch => window,
        ScalingMode::Integer => integer_scale(shaped_video, window, scale_factor)
            .unwrap_or_else(|| scale_uniformly(shaped_video, window, f32::min)),
        ScalingMode::Native => Size {
            width: shaped_video.width / scale_factor,
            height: shaped_video.height / scale_factor,
        },
    };
    centre(size, window)
}

/// Changes the frame's shape to the forced aspect, keeping its height.
fn apply_aspect(video: Size, aspect: AspectOverride) -> Size {
    match aspect.ratio() {
        Some(ratio) => Size { width: video.height * ratio, height: video.height },
        None => video,
    }
}

/// Scales `video` by one factor chosen with `pick` (min = fit, max = fill).
fn scale_uniformly(video: Size, window: Size, pick: fn(f32, f32) -> f32) -> Size {
    let factor = pick(window.width / video.width, window.height / video.height);
    Size { width: video.width * factor, height: video.height * factor }
}

/// Largest whole multiple of the video, in real pixels, that fits the window.
/// `None` if not even 1× fits; the caller falls back to Fit.
fn integer_scale(video: Size, window: Size, scale_factor: f32) -> Option<Size> {
    let window_pixels =
        Size { width: window.width * scale_factor, height: window.height * scale_factor };
    let multiple =
        (window_pixels.width / video.width).min(window_pixels.height / video.height).floor();
    (multiple >= 1.0).then(|| Size {
        width: video.width * multiple / scale_factor,
        height: video.height * multiple / scale_factor,
    })
}

/// Places a rectangle of `size` in the middle of `window`. Negative offsets are fine:
/// they mean the picture overflows the window (fill and 1:1 modes).
fn centre(size: Size, window: Size) -> Rect {
    Rect {
        x: (window.width - size.width) / 2.0,
        y: (window.height - size.height) / 2.0,
        width: size.width,
        height: size.height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL_HD: Size = Size { width: 1920.0, height: 1080.0 };
    const HD: Size = Size { width: 1280.0, height: 720.0 };
    /// MacBook Pro 14" default "looks like" size, in points.
    const LAPTOP_WINDOW: Size = Size { width: 1512.0, height: 982.0 };

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.01
    }

    #[test]
    fn fit_letterboxes_top_and_bottom() {
        let rect =
            place_video(FULL_HD, LAPTOP_WINDOW, 2.0, ScalingMode::Fit, AspectOverride::Source);
        assert!(close(rect.width, 1512.0));
        assert!(close(rect.height, 850.5));
        assert!(close(rect.x, 0.0));
        assert!(close(rect.y, (982.0 - 850.5) / 2.0));
    }

    #[test]
    fn fill_covers_and_crops_sides() {
        let rect =
            place_video(FULL_HD, LAPTOP_WINDOW, 2.0, ScalingMode::Fill, AspectOverride::Source);
        assert!(close(rect.height, 982.0));
        assert!(rect.width > LAPTOP_WINDOW.width);
        assert!(rect.x < 0.0);
    }

    #[test]
    fn stretch_matches_window() {
        let rect =
            place_video(HD, LAPTOP_WINDOW, 2.0, ScalingMode::Stretch, AspectOverride::Source);
        assert_eq!(rect, Rect { x: 0.0, y: 0.0, width: 1512.0, height: 982.0 });
    }

    #[test]
    fn integer_uses_whole_multiples_of_real_pixels() {
        // 1512×982 points = 3024×1964 pixels. 720p fits twice (2560×1440).
        let rect =
            place_video(HD, LAPTOP_WINDOW, 2.0, ScalingMode::Integer, AspectOverride::Source);
        assert!(close(rect.width, 1280.0));
        assert!(close(rect.height, 720.0));
    }

    #[test]
    fn integer_falls_back_to_fit_when_too_big() {
        let small = Size { width: 800.0, height: 450.0 };
        let fit = place_video(FULL_HD, small, 1.0, ScalingMode::Fit, AspectOverride::Source);
        let integer =
            place_video(FULL_HD, small, 1.0, ScalingMode::Integer, AspectOverride::Source);
        assert_eq!(fit, integer);
    }

    #[test]
    fn native_maps_pixels_to_points() {
        let rect =
            place_video(FULL_HD, LAPTOP_WINDOW, 2.0, ScalingMode::Native, AspectOverride::Source);
        assert!(close(rect.width, 960.0));
        assert!(close(rect.height, 540.0));
    }

    #[test]
    fn four_by_three_override_pillarboxes() {
        let rect =
            place_video(FULL_HD, LAPTOP_WINDOW, 2.0, ScalingMode::Fit, AspectOverride::Standard);
        assert!(close(rect.width / rect.height, 4.0 / 3.0));
        assert!(rect.x > 0.0);
    }

    #[test]
    fn degenerate_input_does_not_panic_or_nan() {
        let rect = place_video(
            Size { width: 0.0, height: 0.0 },
            LAPTOP_WINDOW,
            0.0,
            ScalingMode::Fit,
            AspectOverride::Source,
        );
        assert!(rect.width.is_finite() && rect.height.is_finite());
    }

    #[test]
    fn labels_round_trip_and_cycle() {
        for mode in ScalingMode::ALL {
            assert_eq!(ScalingMode::from_label(mode.label()), Some(mode));
        }
        assert_eq!(ScalingMode::Native.next(), ScalingMode::Fit);
        assert_eq!(AspectOverride::Standard.next(), AspectOverride::Source);
    }
}
