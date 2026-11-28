//! The one NVIDIA download PortaCap can fetch for the user (D-020), and the licence pages
//! the user is asked to accept first.
//!
//! It is NVIDIA's own `nvidia-vfx` Python package, taken straight from NVIDIA's package
//! index: a zip file whose `nvvfx/libs` folder holds the whole runtime. The address, size and
//! fingerprint are fixed here, so only the exact file PortaCap was tried with is ever loaded.
//! Listing: <https://pypi.nvidia.com/nvidia-vfx/>.

/// A download that holds NVIDIA's runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimePackage {
    /// NVIDIA's version number, also the name of the folder it is unpacked into.
    pub version: &'static str,
    /// Name of the downloaded file.
    pub file_name: &'static str,
    /// Where NVIDIA serves it.
    pub address: &'static str,
    /// SHA-256 of the file, in lower-case hexadecimal.
    pub sha256: &'static str,
    /// Size of the file.
    pub download_bytes: u64,
    /// Size of what is kept once it is unpacked.
    pub installed_bytes: u64,
    /// Folder inside the file that holds the libraries.
    pub library_path: &'static str,
    /// Folder inside the file that holds NVIDIA's licence texts, kept beside the libraries.
    pub licence_path: &'static str,
}

/// Video Effects 0.2.0.0 for 64-bit Windows. Its libraries do not depend on the Python
/// version named in the file name.
pub const RUNTIME_PACKAGE: RuntimePackage = RuntimePackage {
    version: "0.2.0.0",
    file_name: "nvidia_vfx-0.2.0.0-cp312-abi3-win_amd64.whl",
    address: "https://pypi.nvidia.com/nvidia-vfx/nvidia_vfx-0.2.0.0-cp312-abi3-win_amd64.whl",
    sha256: "cebaa12411f7e22b39293205c5c4d07b8073d14ca1e0e7727ee4375207a36445",
    download_bytes: 435_807_359,
    installed_bytes: 562_521_313,
    library_path: "nvvfx/libs",
    licence_path: "nvidia_vfx-0.2.0.0.dist-info/licenses",
};

/// One of NVIDIA's licence texts online.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LicencePage {
    /// NVIDIA's name for the text.
    pub title: &'static str,
    /// Its address.
    pub address: &'static str,
}

/// The texts the package comes under. Copies are also inside it.
pub const LICENCE_PAGES: [LicencePage; 3] = [
    LicencePage {
        title: "NVIDIA Software License Agreement",
        address: "https://www.nvidia.com/en-us/agreements/enterprise-software/\
                  nvidia-software-license-agreement/",
    },
    LicencePage {
        title: "Product-Specific Terms for AI Products",
        address: "https://www.nvidia.com/en-us/agreements/enterprise-software/\
                  product-specific-terms-for-ai-products/",
    },
    LicencePage {
        title: "NVIDIA Open Model License",
        address: "https://www.nvidia.com/en-us/agreements/enterprise-software/\
                  nvidia-open-model-license/",
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_package_is_fetched_from_nvidia_over_https() {
        let package = RUNTIME_PACKAGE;
        assert!(package.address.starts_with("https://pypi.nvidia.com/"), "{package:?}");
        assert!(package.address.ends_with(package.file_name), "{package:?}");
        assert!(package.file_name.contains(package.version), "{package:?}");
        assert!(package.licence_path.contains(package.version), "{package:?}");
        assert_eq!(package.sha256.len(), 64);
        assert!(package.sha256.chars().all(|digit| matches!(digit, '0'..='9' | 'a'..='f')));
    }

    #[test]
    fn the_licence_addresses_have_no_gaps() {
        for page in LICENCE_PAGES {
            assert!(page.address.starts_with("https://www.nvidia.com/"), "{page:?}");
            assert!(!page.address.contains(char::is_whitespace), "{page:?}");
        }
    }
}
