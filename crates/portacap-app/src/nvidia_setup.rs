//! Getting NVIDIA's runtime from inside the app (D-020): what the settings sheet offers for
//! this computer's graphics card, and the state of a download in progress.
//!
//! Only decides and remembers. The player view starts the download (`nvidia_actions.rs`) and
//! the settings sheet draws the offer (`nvidia_rows.rs`).

use std::path::PathBuf;
use std::sync::Arc;

use nvidia_frame_generation::{
    CardAdvice, GraphicsCard, InstallError, InstallProgress, InstallStep, OLDEST_DRIVER,
    RUNTIME_PACKAGE, card_advice,
};

use crate::platform;

/// A megabyte as download sizes are usually given.
const BYTES_PER_MEGABYTE: u64 = 1_000_000;

/// What can be done about getting the files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadOffer {
    /// Nothing to download: no suitable card, or nowhere to put the files.
    Unavailable,
    /// The files were downloaded before and only need to be put to use.
    Downloaded,
    /// The download can start once the licence is accepted.
    Available {
        /// Whether the user has said they accept NVIDIA's terms.
        is_licence_accepted: bool,
    },
    /// Being installed.
    Installing {
        /// How far it is, in words.
        status: String,
    },
}

/// What the settings sheet shows about getting the files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NvidiaSetupView {
    /// What this computer's graphics card can do.
    pub card_line: String,
    /// What can be done.
    pub offer: DownloadOffer,
    /// Why the last attempt failed.
    pub failure: Option<String>,
}

/// The state behind [`NvidiaSetupView`].
pub struct NvidiaSetup {
    advice: CardAdvice,
    download_folder: Option<PathBuf>,
    /// Noted rather than looked up each time: the sheet asks on every frame it draws.
    is_downloaded: bool,
    is_licence_accepted: bool,
    progress: Option<Arc<InstallProgress>>,
    failure: Option<String>,
}

impl NvidiaSetup {
    /// For a computer with these graphics cards, downloading into `download_folder`.
    pub fn new(cards: &[GraphicsCard], download_folder: Option<PathBuf>) -> Self {
        let mut setup = Self {
            advice: card_advice(cards),
            download_folder,
            is_downloaded: false,
            is_licence_accepted: false,
            progress: None,
            failure: None,
        };
        setup.find_downloaded();
        setup
    }

    /// What to show.
    pub fn view(&self) -> NvidiaSetupView {
        NvidiaSetupView {
            card_line: card_line(&self.advice),
            offer: self.offer(),
            failure: self.failure.clone(),
        }
    }

    fn offer(&self) -> DownloadOffer {
        if let Some(progress) = &self.progress {
            return DownloadOffer::Installing { status: status_line(progress) };
        }
        if !self.advice.allows_download() || self.download_folder.is_none() {
            return DownloadOffer::Unavailable;
        }
        if self.is_downloaded {
            return DownloadOffer::Downloaded;
        }
        DownloadOffer::Available { is_licence_accepted: self.is_licence_accepted }
    }

    /// Whether an installation is running.
    pub fn is_installing(&self) -> bool {
        self.progress.is_some()
    }

    /// Notes that the user accepts NVIDIA's terms, or takes that back.
    pub fn toggle_licence_accepted(&mut self) {
        self.is_licence_accepted = !self.is_licence_accepted;
    }

    /// Starts an installation, if one is on offer and the licence is accepted: returns what
    /// to report progress to and the folder to install into.
    pub fn begin(&mut self) -> Option<(Arc<InstallProgress>, PathBuf)> {
        let is_accepted =
            matches!(self.offer(), DownloadOffer::Available { is_licence_accepted: true });
        if !is_accepted {
            return None;
        }
        let folder = self.download_folder.clone()?;
        let progress = Arc::new(InstallProgress::default());
        self.progress = Some(Arc::clone(&progress));
        self.failure = None;
        Some((progress, folder))
    }

    /// Asks the running installation to stop.
    pub fn cancel(&self) {
        if let Some(progress) = &self.progress {
            progress.cancel();
        }
    }

    /// Takes the installation's result. Returns the folder of libraries to use, if it worked.
    pub fn finish(&mut self, result: Result<PathBuf, InstallError>) -> Option<PathBuf> {
        self.progress = None;
        match result {
            Ok(folder) => {
                self.is_downloaded = true;
                Some(folder)
            }
            // Stopping was the user's own doing; there is nothing to report.
            Err(InstallError::Cancelled) => None,
            Err(error) => {
                self.failure = Some(format!("Not installed: {error}"));
                None
            }
        }
    }

    /// The folder of libraries downloaded earlier, looked up on disk now.
    pub fn find_downloaded(&mut self) -> Option<PathBuf> {
        let folder = self.download_folder.as_deref().and_then(platform::downloaded_nvidia_runtime);
        self.is_downloaded = folder.is_some();
        folder
    }
}

/// A download must not outlive the window that asked for it.
impl Drop for NvidiaSetup {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// Says what the card can do, and what is suggested.
fn card_line(advice: &CardAdvice) -> String {
    let version = RUNTIME_PACKAGE.version;
    match advice {
        CardAdvice::Suggested { card } => format!(
            "Your {card} can use NVIDIA frame generation. Suggested for it: NVIDIA Video \
             Effects {version}."
        ),
        CardAdvice::DriverTooOld { card, installed } => format!(
            "Your {card} needs NVIDIA driver {OLDEST_DRIVER} or later for NVIDIA frame \
             generation, and has {installed}. Update the driver as well as downloading NVIDIA \
             Video Effects {version}."
        ),
        CardAdvice::Untried { card } => format!(
            "Your {card} is newer than the cards PortaCap knows. NVIDIA Video Effects {version} \
             may work with it."
        ),
        CardAdvice::CardTooOld { card } => format!(
            "Your {card} cannot do NVIDIA frame generation, which needs an RTX 40 or 50 series \
             card. The blend still works."
        ),
        CardAdvice::NoNvidiaCard => "NVIDIA frame generation needs an RTX 40 or 50 series card, \
                                     and none was found. The blend still works."
            .to_string(),
    }
}

/// How big the download is.
pub fn package_line() -> String {
    format!(
        "{} MB to download from NVIDIA, {} MB once unpacked.",
        megabytes(RUNTIME_PACKAGE.download_bytes),
        megabytes(RUNTIME_PACKAGE.installed_bytes)
    )
}

fn status_line(progress: &InstallProgress) -> String {
    if progress.is_cancelled() {
        return "Stopping…".to_string();
    }
    match progress.step() {
        InstallStep::Downloading => format!(
            "Downloading from NVIDIA: {} of {} MB",
            megabytes(progress.downloaded_bytes()),
            megabytes(RUNTIME_PACKAGE.download_bytes)
        ),
        InstallStep::Checking => "Checking the downloaded file…".to_string(),
        InstallStep::Unpacking => "Unpacking…".to_string(),
    }
}

/// `bytes` to the nearest megabyte.
fn megabytes(bytes: u64) -> u64 {
    (bytes + BYTES_PER_MEGABYTE / 2) / BYTES_PER_MEGABYTE
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A computer with one NVIDIA card of this device number.
    pub(crate) fn computer_with(device_id: u32) -> Vec<GraphicsCard> {
        vec![GraphicsCard {
            name: "NVIDIA test card".to_string(),
            vendor_id: 0x10DE,
            device_id,
            windows_driver_version: None,
        }]
    }

    /// A setup that is offered the download, into a folder that does not exist.
    pub(crate) fn offered_setup() -> NvidiaSetup {
        let folder = std::env::temp_dir().join("portacap-tests-nothing-downloaded");
        NvidiaSetup::new(&computer_with(0x2F04), Some(folder))
    }

    #[test]
    fn nothing_starts_before_the_licence_is_accepted() {
        let mut setup = offered_setup();
        assert_eq!(setup.view().offer, DownloadOffer::Available { is_licence_accepted: false });
        assert!(setup.begin().is_none());
        setup.toggle_licence_accepted();
        assert!(setup.begin().is_some());
        assert!(setup.is_installing());
        assert!(setup.begin().is_none(), "one at a time");
    }

    #[test]
    fn an_unsuitable_computer_is_offered_nothing() {
        for cards in [computer_with(0x1B80), Vec::new()] {
            let mut setup = NvidiaSetup::new(&cards, Some(PathBuf::from("anywhere")));
            setup.toggle_licence_accepted();
            assert_eq!(setup.view().offer, DownloadOffer::Unavailable);
            assert!(setup.begin().is_none());
        }
        let nowhere = NvidiaSetup::new(&computer_with(0x2F04), None);
        assert_eq!(nowhere.view().offer, DownloadOffer::Unavailable);
    }

    #[test]
    fn the_card_is_named_with_the_suggestion() {
        let line = offered_setup().view().card_line;
        assert!(line.contains("NVIDIA test card"), "{line}");
        assert!(line.contains(RUNTIME_PACKAGE.version), "{line}");
        assert_eq!(package_line(), "436 MB to download from NVIDIA, 563 MB once unpacked.");
    }

    #[test]
    fn progress_is_put_into_words_and_cancel_is_passed_on() {
        let mut setup = offered_setup();
        setup.toggle_licence_accepted();
        let (progress, _) = setup.begin().expect("starts");
        let status = |setup: &NvidiaSetup| match setup.view().offer {
            DownloadOffer::Installing { status } => status,
            other => panic!("{other:?}"),
        };
        assert_eq!(status(&setup), "Downloading from NVIDIA: 0 of 436 MB");
        setup.cancel();
        assert!(progress.is_cancelled());
        assert_eq!(status(&setup), "Stopping…");
    }

    #[test]
    fn a_failure_is_reported_and_a_cancel_is_not() {
        let mut setup = offered_setup();
        setup.toggle_licence_accepted();
        for (error, is_reported) in
            [(InstallError::Cancelled, false), (InstallError::WrongContent, true)]
        {
            setup.begin().expect("starts");
            assert_eq!(setup.finish(Err(error)), None);
            assert!(!setup.is_installing());
            assert_eq!(setup.view().failure.is_some(), is_reported);
        }
        setup.begin().expect("can try again");
        assert_eq!(setup.view().failure, None);
    }

    #[test]
    fn dropping_the_setup_stops_the_download() {
        let mut setup = offered_setup();
        setup.toggle_licence_accepted();
        let (progress, _) = setup.begin().expect("starts");
        drop(setup);
        assert!(progress.is_cancelled());
    }
}
