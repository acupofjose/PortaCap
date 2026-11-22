//! The application name macOS shows in the menu bar.
//!
//! Inside `PortaCap.app` the name comes from `CFBundleName` in Info.plist. When the binary is
//! started on its own (`cargo run`, or `target/release/portacap`) there is no bundle, so macOS
//! falls back to the executable name and shows "portacap" in lower case. Setting the process
//! name early fixes that for development runs; in a bundle it changes nothing visible.

use objc2_foundation::{NSProcessInfo, NSString};

/// Sets the process name AppKit uses for the application menu title.
///
/// Call before the app creates its windows and menus.
pub fn set_process_name(name: &str) {
    NSProcessInfo::processInfo().setProcessName(&NSString::from_str(name));
}
