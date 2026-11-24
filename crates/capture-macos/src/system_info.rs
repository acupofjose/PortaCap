//! Facts about the Mac itself, for the About window and bug reports.

use objc2_foundation::NSProcessInfo;

/// The macOS version as the system describes it, for example "Version 26.1 (Build 25B78)".
pub fn macos_version() -> String {
    NSProcessInfo::processInfo().operatingSystemVersionString().to_string()
}
