//! Downloading NVIDIA's runtime when the user asks for it in the settings sheet (D-020).

use std::path::PathBuf;
use std::time::Duration;

use futures::channel::oneshot;
use gpui::Context;
use nvidia_frame_generation::{InstallError, LICENCE_PAGES};

use super::PlayerView;
use crate::platform;
use crate::player_state::Command;

/// How often the sheet is redrawn to show how far a download is.
const PROGRESS_REFRESH: Duration = Duration::from_millis(200);

impl PlayerView {
    /// Opens one of NVIDIA's licence texts in the browser.
    pub(super) fn open_nvidia_licence(index: usize, cx: &mut Context<Self>) {
        if let Some(page) = LICENCE_PAGES.get(index) {
            cx.open_url(page.address);
        }
    }

    /// Downloads and unpacks NVIDIA's files on a thread of their own, then puts them to use.
    /// Does nothing until the licence is accepted.
    pub(super) fn download_nvidia_runtime(&mut self, cx: &mut Context<Self>) {
        let Some((progress, folder)) = self.nvidia_setup.begin() else { return };
        let (sender, receiver) = oneshot::channel();
        // Not the background executor: this blocks for minutes.
        let worker = std::thread::Builder::new().name("nvidia-download".into()).spawn(move || {
            // Nobody is listening once the window has closed.
            let _ = sender.send(platform::install_nvidia_runtime(&folder, &progress));
        });
        if let Err(error) = worker {
            self.finish_nvidia_download(Err(InstallError::Download(error.to_string())), cx);
            return;
        }
        cx.spawn(async move |player, cx| {
            let mut receiver = receiver;
            loop {
                cx.background_executor().timer(PROGRESS_REFRESH).await;
                let result = match receiver.try_recv() {
                    Ok(None) => None,
                    Ok(Some(result)) => Some(result),
                    Err(oneshot::Canceled) => {
                        let reason = "the download stopped unexpectedly".to_string();
                        Some(Err(InstallError::Download(reason)))
                    }
                };
                let is_finished = result.is_some();
                let updated = player.update(cx, |view, cx| match result {
                    Some(result) => view.finish_nvidia_download(result, cx),
                    None => cx.notify(),
                });
                if is_finished || updated.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    /// Reports how the download ended and, if it worked, uses the files.
    fn finish_nvidia_download(
        &mut self,
        result: Result<PathBuf, InstallError>,
        cx: &mut Context<Self>,
    ) {
        match &result {
            Ok(folder) => tracing::info!(folder = %folder.display(), "NVIDIA files installed"),
            Err(error) => tracing::warn!(%error, "NVIDIA files not installed"),
        }
        // A folder with a problem has already put that problem on the status line; the
        // "installed" message must not replace it.
        if let Some(folder) = self.nvidia_setup.finish(result)
            && self.accept_nvidia_folder(folder, cx)
        {
            let text = if self.state.settings().frame_generation {
                "NVIDIA frame generation installed"
            } else {
                "NVIDIA files installed; switch In-between pictures on to use them"
            };
            self.send(Command::ShowStatus(text.into()), cx);
        }
        cx.notify();
    }

    /// Uses the files downloaded earlier.
    pub(super) fn use_downloaded_nvidia_runtime(&mut self, cx: &mut Context<Self>) {
        if let Some(folder) = self.nvidia_setup.find_downloaded() {
            self.accept_nvidia_folder(folder, cx);
        } else {
            let text = "The downloaded NVIDIA files are no longer there";
            self.send(Command::ShowStatus(text.into()), cx);
        }
    }
}
