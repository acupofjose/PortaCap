//! How far an installation of NVIDIA's runtime is, why one failed, and how to stop one.
//! Shared by the thread that installs (`install.rs`) and the window that shows it.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};

/// What an installation is busy with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallStep {
    /// Fetching the file from NVIDIA.
    Downloading,
    /// Comparing its fingerprint.
    Checking,
    /// Unzipping the libraries.
    Unpacking,
}

/// Shared between the thread that installs and the one that shows how far it is.
#[derive(Debug, Default)]
pub struct InstallProgress {
    step: AtomicU8,
    downloaded_bytes: AtomicU64,
    is_cancelled: AtomicBool,
}

impl InstallProgress {
    /// What is being done now.
    pub fn step(&self) -> InstallStep {
        match self.step.load(Ordering::Relaxed) {
            0 => InstallStep::Downloading,
            1 => InstallStep::Checking,
            _ => InstallStep::Unpacking,
        }
    }

    /// How much of the file is here.
    pub fn downloaded_bytes(&self) -> u64 {
        self.downloaded_bytes.load(Ordering::Relaxed)
    }

    /// Asks the installation to stop. What was downloaded is kept for next time.
    pub fn cancel(&self) {
        self.is_cancelled.store(true, Ordering::Relaxed);
    }

    /// Whether [`InstallProgress::cancel`] was called.
    pub fn is_cancelled(&self) -> bool {
        self.is_cancelled.load(Ordering::Relaxed)
    }
}

/// What the installing thread records. Only Windows installs.
#[cfg(any(target_os = "windows", test))]
impl InstallProgress {
    pub(crate) fn set_downloaded_bytes(&self, bytes: u64) {
        self.downloaded_bytes.store(bytes, Ordering::Relaxed);
    }

    pub(crate) fn add_downloaded_bytes(&self, bytes: u64) {
        self.downloaded_bytes.fetch_add(bytes, Ordering::Relaxed);
    }

    /// Records the step being started.
    pub(crate) fn enter(&self, step: InstallStep) {
        self.step.store(step as u8, Ordering::Relaxed);
    }

    pub(crate) fn check_cancelled(&self) -> Result<(), InstallError> {
        if self.is_cancelled() { Err(InstallError::Cancelled) } else { Ok(()) }
    }
}

/// Why the runtime was not installed. The messages are shown to the user.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InstallError {
    /// The user stopped it.
    #[error("cancelled")]
    Cancelled,
    /// A file or folder could not be used, for instance because the disk is full.
    #[error("{} cannot be written: {reason}", path.display())]
    File {
        /// The file or folder.
        path: PathBuf,
        /// What Windows said.
        reason: String,
    },
    /// The transfer failed.
    #[error("the download failed: {0}")]
    Download(String),
    /// The file is not the one expected.
    #[error("the downloaded file is not the expected one, so it was deleted")]
    WrongContent,
    /// The file could not be unzipped.
    #[error("unpacking failed: {0}")]
    Unpack(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_starts_downloading_and_counts_up() {
        let progress = InstallProgress::default();
        assert_eq!(progress.step(), InstallStep::Downloading);
        progress.set_downloaded_bytes(10);
        progress.add_downloaded_bytes(5);
        assert_eq!(progress.downloaded_bytes(), 15);
        for step in [InstallStep::Checking, InstallStep::Unpacking] {
            progress.enter(step);
            assert_eq!(progress.step(), step);
        }
    }

    #[test]
    fn a_cancelled_installation_is_noticed() {
        let progress = InstallProgress::default();
        assert_eq!(progress.check_cancelled(), Ok(()));
        progress.cancel();
        assert!(progress.is_cancelled());
        assert_eq!(progress.check_cancelled(), Err(InstallError::Cancelled));
    }
}
