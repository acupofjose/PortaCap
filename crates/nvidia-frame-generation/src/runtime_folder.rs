//! Which files the folder chosen by the user must hold.

use std::path::Path;

/// The libraries PortaCap loads, in an order where each one's NVIDIA dependencies that are
/// also listed come first. Their further dependencies must be in the same folder.
pub const RUNTIME_LIBRARIES: [&str; 3] =
    ["NVCVImage.dll", "NVVideoEffects.dll", "nvVFXVideoFrameGeneration.dll"];

/// The names from [`RUNTIME_LIBRARIES`] that are not files in `folder`.
pub fn missing_libraries(folder: &Path) -> Vec<&'static str> {
    RUNTIME_LIBRARIES.into_iter().filter(|name| !folder.join(name).is_file()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_or_absent_folder_misses_everything() {
        let absent = Path::new("no such folder for PortaCap tests");
        assert_eq!(missing_libraries(absent), RUNTIME_LIBRARIES.to_vec());
    }

    #[test]
    fn present_files_are_not_missing() {
        let folder = std::env::temp_dir().join(format!("portacap-runtime-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("temporary folder");
        std::fs::write(folder.join(RUNTIME_LIBRARIES[0]), b"").expect("temporary file");
        let missing = missing_libraries(&folder);
        std::fs::remove_dir_all(&folder).expect("temporary folder is removed");
        assert_eq!(missing, RUNTIME_LIBRARIES[1..].to_vec());
    }
}
