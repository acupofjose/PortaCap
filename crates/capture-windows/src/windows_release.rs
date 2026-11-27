//! Wording a Windows version number the way people name it.

/// The first build of Windows 11. Windows 11 still reports major version 10, so only the
/// build number tells it apart from Windows 10. See
/// <https://learn.microsoft.com/windows/release-health/windows11-release-information>.
const FIRST_WINDOWS_11_BUILD: u32 = 22_000;

/// "11 (build 26200)" for the version numbers the system reports.
pub(crate) fn release_description(major: u32, minor: u32, build: u32) -> String {
    let release = match (major, minor) {
        (10, 0) if build >= FIRST_WINDOWS_11_BUILD => "11".to_string(),
        (10, 0) => "10".to_string(),
        _ => format!("{major}.{minor}"),
    };
    format!("{release} (build {build})")
}

#[cfg(test)]
mod tests {
    use super::release_description;

    #[test]
    fn windows_11_is_told_apart_by_its_build() {
        assert_eq!(release_description(10, 0, 26_200), "11 (build 26200)");
        assert_eq!(release_description(10, 0, 22_000), "11 (build 22000)");
    }

    #[test]
    fn windows_10_and_older_keep_their_names() {
        assert_eq!(release_description(10, 0, 19_045), "10 (build 19045)");
        assert_eq!(release_description(6, 3, 9600), "6.3 (build 9600)");
    }
}
