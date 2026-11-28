//! Sizes that differ between a pointer and a touch screen.
//!
//! The desktop apps are used with a mouse or trackpad, so their controls are compact. On iPad
//! they are tapped with a finger, and Apple asks for targets of about 44 × 44 points
//! (<https://developer.apple.com/design/human-interface-guidelines/accessibility#Buttons-and-controls>).
//! gpui-kit's largest size sets the text and padding, but its large buttons are only 32 pixels
//! tall, so [`touch_target`] raises the height on iPad.

use gpui::{Styled, px};
use gpui_kit::component::Size;

/// Whether the app is used mainly by touch.
pub const IS_TOUCH_FIRST: bool = cfg!(target_os = "ios");

/// Buttons, selects and button groups in the settings sheet and over the picture.
pub const CONTROL_SIZE: Size = if IS_TOUCH_FIRST { Size::Large } else { Size::Small };

/// The settings sheet's tabs. The desktop keeps gpui-kit's default size for them.
pub const TAB_SIZE: Size = if IS_TOUCH_FIRST { Size::Large } else { Size::Medium };

/// Secondary buttons (− and +, "Look again"), a step smaller than [`CONTROL_SIZE`].
pub const SECONDARY_CONTROL_SIZE: Size = if IS_TOUCH_FIRST { Size::Medium } else { Size::XSmall };

/// Least height and width of a control drawn at [`CONTROL_SIZE`] on a touch screen, in logical
/// pixels. A little over Apple's 44 points, which felt small on an iPad Pro.
pub const TOUCH_TARGET: f32 = 48.0;

/// Least height and width of a control drawn at [`SECONDARY_CONTROL_SIZE`] on a touch screen.
pub const SECONDARY_TOUCH_TARGET: f32 = 40.0;

/// Gives `control` at least `size` × `size` logical pixels on a touch screen; does nothing on
/// the desktop. gpui-kit applies a caller's style after its own, so the minimum wins over the
/// kit's fixed button height.
pub fn touch_target<T: Styled>(control: T, size: f32) -> T {
    if IS_TOUCH_FIRST { control.min_h(px(size)).min_w(px(size)) } else { control }
}

/// Space between the status bar's text and the window's left and right edges, on top of the
/// safe area. On the desktop it is gpui-kit's own (8 pixels); iPad corners are rounded, so text
/// that close to the edge looks cut off.
pub const STATUS_BAR_SIDE_PADDING: f32 = if IS_TOUCH_FIRST { 24.0 } else { 8.0 };

/// Height of the status bar under the picture, in logical pixels, without the safe area
/// below it. Fixed so the picture can be placed exactly in the space left over (see
/// `VideoView::reserved_height`).
pub const STATUS_BAR_HEIGHT: f32 = if IS_TOUCH_FIRST { 36.0 } else { 28.0 };

/// Width of the settings sheet. Wide enough for the row of scaling modes and for long device
/// names, with larger controls on iPad.
pub const SHEET_WIDTH: f32 = if IS_TOUCH_FIRST { 500.0 } else { 440.0 };

/// Extra space above the settings sheet's title. On iPadOS 26 a windowed app gets the
/// window buttons drawn over its top-left corner, and they are not part of the safe area.
pub const SHEET_HEADER_TOP_PADDING: f32 = if IS_TOUCH_FIRST { 28.0 } else { 0.0 };

/// How close to the window's left edge a finger must start for its swipe to open the settings
/// sheet, in logical pixels. Used when iPadOS does not report its screen-edge gesture.
pub const EDGE_SWIPE_START_ZONE: f32 = 32.0;

/// How far to the right such a swipe must travel to open the sheet, in logical pixels.
pub const EDGE_SWIPE_OPEN_DISTANCE: f32 = 60.0;
