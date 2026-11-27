//! Reading which Windows the app runs on.

use windows::Wdk::System::SystemServices::RtlGetVersion;
use windows::Win32::System::SystemInformation::OSVERSIONINFOW;

use crate::windows_release::release_description;

/// The Windows version for the About window and bug reports, such as "11 (build 26200)".
/// Says "unknown version" if the system does not answer.
pub fn windows_version() -> String {
    let mut information = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    // `RtlGetVersion` reports the real version; `GetVersionExW` reports an older one to apps
    // whose manifest does not name newer systems.
    // SAFETY: valid out pointer with its size set.
    let status = unsafe { RtlGetVersion(&raw mut information) };
    if status.is_err() {
        return "unknown version".to_string();
    }
    release_description(
        information.dwMajorVersion,
        information.dwMinorVersion,
        information.dwBuildNumber,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_running_system_has_a_build_number() {
        assert!(windows_version().contains("(build "));
    }
}
