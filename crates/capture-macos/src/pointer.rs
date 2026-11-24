//! Hides the mouse pointer over a full-screen picture.
//!
//! GPUI 0.3 dropped `CursorStyle::None` and keeps its own pointer hiding private, so the app
//! asks AppKit directly. `+[NSCursor setHiddenUntilMouseMoves:]` brings the pointer back by
//! itself on the next mouse move, which is exactly the behaviour a video player wants.
//! <https://developer.apple.com/documentation/appkit/nscursor/sethiddenuntilmousemoves(_:)>

use objc2::runtime::Bool;
use objc2::{class, msg_send};

/// Hides the pointer until the mouse next moves. Call on the main thread.
pub fn hide_pointer_until_mouse_moves() {
    // SAFETY: `NSCursor` is always present in an AppKit app, and
    // `setHiddenUntilMouseMoves:` takes a single BOOL and returns nothing.
    unsafe {
        let _: () = msg_send![class!(NSCursor), setHiddenUntilMouseMoves: Bool::YES];
    }
}
