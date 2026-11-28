//! The rows of the Experimental section that get NVIDIA's runtime for the user (D-020): the
//! suggestion for the graphics card, NVIDIA's licence, and the download.

use gpui::{AnyElement, IntoElement, SharedString, WeakEntity};
use gpui_kit::component::{Disableable, Sizable, button::Button, button::ButtonVariants};
use nvidia_frame_generation::LICENCE_PAGES;

use super::{PanelAction, button_row, dispatch, setting_line, switch, text_line};
use crate::nvidia_setup::{DownloadOffer, NvidiaSetupView, package_line};
use crate::player_view::PlayerView;

/// The rows for `setup`.
pub(super) fn rows(setup: &NvidiaSetupView, player: &WeakEntity<PlayerView>) -> Vec<AnyElement> {
    let mut rows = vec![text_line(&setup.card_line)];
    match &setup.offer {
        DownloadOffer::Unavailable => {}
        DownloadOffer::Downloaded => {
            let use_files = button(
                "settings-nvidia-use",
                "Use the downloaded NVIDIA files",
                PanelAction::UseDownloadedNvidiaRuntime,
                player,
            );
            rows.push(button_row(vec![use_files.into_any_element()]));
        }
        DownloadOffer::Available { is_licence_accepted } => {
            rows.extend(offer_rows(*is_licence_accepted, player));
        }
        DownloadOffer::Installing { status } => {
            rows.push(text_line(status));
            let cancel = button(
                "settings-nvidia-cancel",
                "Cancel",
                PanelAction::CancelNvidiaDownload,
                player,
            );
            rows.push(button_row(vec![cancel.into_any_element()]));
        }
    }
    if let Some(failure) = &setup.failure {
        rows.push(text_line(failure));
    }
    rows
}

/// The size, the licence texts, the acceptance switch and the download button.
fn offer_rows(is_licence_accepted: bool, player: &WeakEntity<PlayerView>) -> Vec<AnyElement> {
    let licences = LICENCE_PAGES
        .iter()
        .enumerate()
        .map(|(index, page)| {
            Button::new(("settings-nvidia-licence", index))
                .link()
                .xsmall()
                .label(SharedString::from(page.title))
                .on_click(dispatch(PanelAction::OpenNvidiaLicence(index), player))
                .into_any_element()
        })
        .collect();
    let accept = switch(
        "settings-nvidia-accept",
        is_licence_accepted,
        PanelAction::ToggleNvidiaLicenceAccepted,
        player,
    );
    let download = button(
        "settings-nvidia-download",
        "Download and install",
        PanelAction::DownloadNvidiaRuntime,
        player,
    )
    .disabled(!is_licence_accepted);
    vec![
        text_line(&package_line()),
        text_line("NVIDIA's software comes under NVIDIA's own terms. Read them first:"),
        button_row(licences),
        setting_line("I accept NVIDIA's licence terms", accept),
        button_row(vec![download.into_any_element()]),
    ]
}

fn button(
    id: &'static str,
    label: &'static str,
    action: PanelAction,
    player: &WeakEntity<PlayerView>,
) -> Button {
    Button::new(id).outline().xsmall().label(label).on_click(dispatch(action, player))
}
