//! Hiding the mouse pointer until the mouse moves.
//!
//! macOS has a call for exactly this; Windows does not. A thread can set "no cursor" with
//! `SetCursor`, and that lasts until the window next answers `WM_SETCURSOR`, which Windows
//! sends when the mouse moves over it. GPUI answers by setting its own cursor again, so the
//! pointer comes back by itself. Windows also sends it at times when the mouse has not moved, so
//! the app repeats the request for as long as the pointer should stay hidden. See
//! <https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setcursor>.

use windows::Win32::UI::WindowsAndMessaging::SetCursor;

/// Hides the pointer, if it is over a window of this app, until the mouse moves.
///
/// Call it from the thread that owns the window (the UI thread): the cursor shape belongs to
/// the thread whose window is under the pointer, so from anywhere else nothing happens.
pub fn hide_pointer_until_mouse_moves() {
    // SAFETY: no cursor handle is passed; this changes only what this thread shows.
    let _ = unsafe { SetCursor(None) };
}
