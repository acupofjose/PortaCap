use crate::{
    App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, LayoutId, ObjectFit,
    Pixels, Style, StyleRefinement, Styled, Window,
};
#[cfg(any(target_os = "macos", target_os = "ios"))]
use objc2_core_foundation::CFRetained;
#[cfg(any(target_os = "macos", target_os = "ios"))]
use objc2_core_video::{CVPixelBuffer, CVPixelBufferGetHeight, CVPixelBufferGetWidth};
use refineable::Refineable;
#[cfg(target_os = "windows")]
use std::sync::Arc;

/// PortaCap patch: an NV12 picture in memory, drawn by the DirectX renderer without any
/// conversion on the CPU. The planes are tightly packed: `width * height` luma bytes, then
/// `width * height / 2` bytes of interleaved Cb, Cr pairs. Cloning only bumps a reference
/// count.
///
/// A picture may carry an earlier one of the same size, which the renderer then mixes into it.
#[cfg(target_os = "windows")]
#[derive(Clone)]
pub struct Nv12Frame {
    bytes: Arc<[u8]>,
    width: u32,
    height: u32,
    is_full_range: bool,
    earlier: Option<Arc<[u8]>>,
    earlier_share: f32,
}

#[cfg(target_os = "windows")]
impl Nv12Frame {
    /// The largest side a Direct3D 11 texture may have.
    const MAXIMUM_SIDE: u32 = 16_384;

    /// Wraps `bytes`, with BT.601 colour in the full (0-255) or the video (16-235) range.
    /// Returns `None` unless both sides are even, not zero and small enough for a texture,
    /// and `bytes` has exactly the length of the two planes.
    pub fn new(width: u32, height: u32, bytes: Arc<[u8]>, is_full_range: bool) -> Option<Self> {
        let is_usable_side =
            |side: u32| side > 0 && side <= Self::MAXIMUM_SIDE && side.is_multiple_of(2);
        if !is_usable_side(width) || !is_usable_side(height) {
            return None;
        }
        let luma_length = width as usize * height as usize;
        (bytes.len() == luma_length + luma_length / 2).then_some(Self {
            bytes,
            width,
            height,
            is_full_range,
            earlier: None,
            earlier_share: 0.0,
        })
    }

    /// This picture with `earlier` mixed into it: `earlier_share` of each pixel (0 to 1) comes
    /// from `earlier`, the rest from this picture. Returns this picture unchanged if the two
    /// differ in size or range.
    pub fn mixed_with(mut self, earlier: &Self, earlier_share: f32) -> Self {
        let can_mix = (earlier.width, earlier.height) == (self.width, self.height)
            && earlier.is_full_range == self.is_full_range;
        if can_mix {
            self.earlier = Some(Arc::clone(&earlier.bytes));
            self.earlier_share = earlier_share.clamp(0.0, 1.0);
        }
        self
    }

    /// The earlier picture mixed into this one, on its own, if there is one.
    pub fn earlier(&self) -> Option<Self> {
        let bytes = Arc::clone(self.earlier.as_ref()?);
        Self::new(self.width, self.height, bytes, self.is_full_range)
    }

    /// How much of the earlier picture is mixed in, from 0 (none) to 1.
    pub fn earlier_share(&self) -> f32 {
        self.earlier_share
    }

    /// Width in pixels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Height in pixels.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Whether luma and colour use the full 0-255 range.
    pub fn is_full_range(&self) -> bool {
        self.is_full_range
    }

    /// The luma plane, `width` bytes per row.
    pub fn luma(&self) -> &[u8] {
        &self.bytes[..self.width as usize * self.height as usize]
    }

    /// The interleaved Cb, Cr plane, `width` bytes per row and half as many rows.
    pub fn chroma(&self) -> &[u8] {
        &self.bytes[self.width as usize * self.height as usize..]
    }

    /// Whether both are the same picture in memory, so a renderer need not upload it again.
    /// What is mixed into either does not count.
    pub fn is_same_picture(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.bytes, &other.bytes) && self.is_full_range == other.is_full_range
    }
}

#[cfg(target_os = "windows")]
impl PartialEq for Nv12Frame {
    fn eq(&self, other: &Self) -> bool {
        let has_same_earlier = match (&self.earlier, &other.earlier) {
            (Some(mine), Some(theirs)) => Arc::ptr_eq(mine, theirs),
            (mine, theirs) => mine.is_none() && theirs.is_none(),
        };
        self.is_same_picture(other) && has_same_earlier && self.earlier_share == other.earlier_share
    }
}

#[cfg(target_os = "windows")]
impl Eq for Nv12Frame {}

#[cfg(target_os = "windows")]
impl std::fmt::Debug for Nv12Frame {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Nv12Frame")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("is_full_range", &self.is_full_range)
            .finish_non_exhaustive()
    }
}

/// A source of a surface's content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SurfaceSource {
    /// A CoreVideo image buffer
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    Surface(CFRetained<CVPixelBuffer>),
    /// PortaCap patch: an NV12 picture in memory.
    #[cfg(target_os = "windows")]
    Nv12(Nv12Frame),
}

#[cfg(target_os = "windows")]
impl From<Nv12Frame> for SurfaceSource {
    fn from(value: Nv12Frame) -> Self {
        SurfaceSource::Nv12(value)
    }
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
impl From<CFRetained<CVPixelBuffer>> for SurfaceSource {
    fn from(value: CFRetained<CVPixelBuffer>) -> Self {
        SurfaceSource::Surface(value)
    }
}

/// A surface element.
pub struct Surface {
    source: SurfaceSource,
    object_fit: ObjectFit,
    style: StyleRefinement,
}

/// Create a new surface element.
#[cfg(any(target_os = "macos", target_os = "ios", target_os = "windows"))]
pub fn surface(source: impl Into<SurfaceSource>) -> Surface {
    Surface {
        source: source.into(),
        object_fit: ObjectFit::Contain,
        style: Default::default(),
    }
}

impl Surface {
    /// Set the object fit for the image.
    pub fn object_fit(mut self, object_fit: ObjectFit) -> Self {
        self.object_fit = object_fit;
        self
    }
}

impl Element for Surface {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.refine(&self.style);
        let layout_id = window.request_layout(style, [], cx);
        (layout_id, ())
    }

    fn prepaint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
    }

    fn paint(
        &mut self,
        _global_id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        #[cfg_attr(
            not(any(target_os = "macos", target_os = "ios", target_os = "windows")),
            allow(unused_variables)
        )]
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        _: &mut Self::PrepaintState,
        #[cfg_attr(
            not(any(target_os = "macos", target_os = "ios", target_os = "windows")),
            allow(unused_variables)
        )]
        window: &mut Window,
        _: &mut App,
    ) {
        match &self.source {
            #[cfg(any(target_os = "macos", target_os = "ios"))]
            SurfaceSource::Surface(surface) => {
                let size = crate::size(
                    CVPixelBufferGetWidth(surface).into(),
                    CVPixelBufferGetHeight(surface).into(),
                );
                let new_bounds = self.object_fit.get_bounds(bounds, size);
                // TODO: Add support for corner_radii
                window.paint_surface(new_bounds, surface.clone());
            }
            #[cfg(target_os = "windows")]
            SurfaceSource::Nv12(frame) => {
                let size = crate::size(
                    crate::DevicePixels(frame.width() as i32),
                    crate::DevicePixels(frame.height() as i32),
                );
                let new_bounds = self.object_fit.get_bounds(bounds, size);
                window.paint_nv12_surface(new_bounds, frame.clone());
            }
            #[allow(unreachable_patterns)]
            _ => {}
        }
    }
}

impl Styled for Surface {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}
