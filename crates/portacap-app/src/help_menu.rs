//! The Help menu: report an issue, open source licences, check for updates, about.
//!
//! Its actions are handled at the application level, not by the player view, so they work
//! from the menu bar whatever has focus. Each one shows a gpui-kit dialog in the main window.

use gpui::{
    AnyElement, App, ClickEvent, ClipboardItem, ElementId, FontWeight, IntoElement, SharedString,
    Window, div, prelude::*, px,
};
use gpui_kit::component::{
    ActiveTheme, WindowExt,
    button::{Button, ButtonVariants},
};

use crate::actions::{CheckForUpdates, ReportIssue, ShowAbout, ShowLicenses};
use crate::build_info;
use crate::help_text;
use crate::platform;
use crate::update_check::{self, UpdateCheck};

/// Width of the Help dialogs.
const DIALOG_WIDTH: f32 = 460.0;
/// Height of the scrolling library list in the licences dialog.
const LICENSE_LIST_HEIGHT: f32 = 380.0;

/// Installs the handlers for the Help menu's actions.
pub fn register(cx: &mut App) {
    cx.on_action(|_: &ReportIssue, cx: &mut App| cx.open_url(build_info::ISSUES_URL));
    cx.on_action(|_: &ShowAbout, cx: &mut App| show_about(cx));
    cx.on_action(|_: &ShowLicenses, cx: &mut App| show_licenses(cx));
    cx.on_action(|_: &CheckForUpdates, cx: &mut App| check_for_updates(cx));
}

/// Runs `show` in the window the user is looking at, or the first window.
///
/// Deferred to the end of the current update: a menu action is dispatched while GPUI is
/// updating the window, and a window cannot be updated again from inside its own update.
fn in_main_window(cx: &mut App, show: impl FnOnce(&mut Window, &mut App) + 'static) {
    cx.defer(move |cx| {
        let Some(handle) = cx.active_window().or_else(|| cx.windows().into_iter().next()) else {
            tracing::warn!("no window to show the Help dialog in");
            return;
        };
        if let Err(error) = handle.update(cx, |_, window, cx| show(window, cx)) {
            tracing::warn!(%error, "could not show the Help dialog");
        }
    });
}

/// Opens a dialog with a title, a body and buttons. `body` and `buttons` run on every frame
/// the dialog is drawn.
fn open_dialog(
    window: &mut Window,
    cx: &mut App,
    title: &'static str,
    body: impl Fn(&mut App) -> AnyElement + 'static,
    buttons: impl Fn() -> Vec<Button> + 'static,
) {
    window.open_dialog(cx, move |dialog, _, cx| {
        let footer = div().flex().justify_end().gap_2().children(buttons());
        dialog.title(title).w(px(DIALOG_WIDTH)).child(body(cx)).footer(footer)
    });
}

/// A "Close" button for the dialog footer.
fn close_button() -> Button {
    Button::new("dialog-close")
        .label("Close")
        .on_click(|_: &ClickEvent, window, cx| window.close_dialog(cx))
}

/// A button that opens `url` in the browser and closes the dialog.
fn link_button(id: &'static str, label: &'static str, url: String) -> Button {
    Button::new(id).primary().label(label).on_click(move |_: &ClickEvent, window, cx| {
        cx.open_url(&url);
        window.close_dialog(cx);
    })
}

/// Lines of plain text, the first one bold.
fn text_block(lines: &[String], cx: &App) -> AnyElement {
    let muted = cx.theme().muted_foreground;
    div()
        .flex()
        .flex_col()
        .gap_1()
        .text_sm()
        .children(lines.iter().enumerate().map(|(index, line)| {
            let row = div().child(SharedString::from(line.clone()));
            if index == 0 { row.font_weight(FontWeight::SEMIBOLD) } else { row.text_color(muted) }
        }))
        .into_any_element()
}

// ----- About --------------------------------------------------------------------------------

fn show_about(cx: &mut App) {
    let summary = build_info::summary(&platform::system_description());
    in_main_window(cx, move |window, cx| {
        let lines: Vec<String> = std::iter::once(format!("PortaCap {}", build_info::VERSION))
            .chain([help_text::ABOUT_DESCRIPTION.into()])
            .chain(summary.lines().skip(1).map(str::to_string))
            .chain([format!("Free software under {}.", build_info::LICENSE)])
            .collect();
        let copied = summary.clone();
        open_dialog(
            window,
            cx,
            "About PortaCap",
            move |cx| text_block(&lines, cx),
            move || {
                let copied = copied.clone();
                vec![
                    Button::new("about-copy").label("Copy Build Info").on_click(
                        move |_: &ClickEvent, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
                        },
                    ),
                    link_button("about-source", "Source Code", build_info::REPOSITORY_URL.into()),
                    close_button(),
                ]
            },
        );
    });
}

// ----- Open source licences -----------------------------------------------------------------

fn show_licenses(cx: &mut App) {
    in_main_window(cx, |window, cx| {
        open_dialog(window, cx, "Open Source Licenses", license_list, || vec![close_button()]);
    });
}

/// An introduction and a scrolling list of every library, each linking to its source.
fn license_list(cx: &mut App) -> AnyElement {
    let libraries = build_info::libraries();
    let theme = cx.theme();
    let (muted, hover) = (theme.muted_foreground, theme.secondary_hover);
    let verb = if crate::touch_layout::IS_TOUCH_FIRST { "tap" } else { "click" };
    let introduction = format!(
        "PortaCap is free software under {}. It is built with these {} open source \
         libraries; {verb} one to open its source.",
        build_info::LICENSE,
        libraries.len()
    );
    let rows = libraries.into_iter().enumerate().map(move |(index, library)| {
        let repository = library.repository.to_string();
        div()
            .id(ElementId::NamedInteger("library".into(), index as u64))
            .flex()
            .justify_between()
            .gap_3()
            .px_2()
            .py_0p5()
            .rounded_sm()
            .hover(|style| style.bg(hover))
            .when(!repository.is_empty(), |row| {
                row.cursor_pointer().on_click(move |_: &ClickEvent, _, cx| cx.open_url(&repository))
            })
            .child(SharedString::from(format!("{} {}", library.name, library.version)))
            .child(div().text_color(muted).child(library.license))
    });
    div()
        .flex()
        .flex_col()
        .gap_2()
        .text_sm()
        .child(div().text_color(muted).child(SharedString::from(introduction)))
        .child(
            div()
                .id("library-list")
                .h(px(LICENSE_LIST_HEIGHT))
                .overflow_y_scroll()
                .text_xs()
                .children(rows),
        )
        .into_any_element()
}

// ----- Check for updates --------------------------------------------------------------------

fn check_for_updates(cx: &mut App) {
    in_main_window(cx, |window, cx| {
        let lines = vec!["Checking for updates…".to_string(), "Asking GitHub.".to_string()];
        open_dialog(window, cx, "Check for Updates", move |cx| text_block(&lines, cx), Vec::new);
    });
    let checking = cx
        .background_executor()
        .spawn(async { update_check::check_for_updates(build_info::VERSION) });
    cx.spawn(async move |cx| {
        let result = checking.await;
        tracing::info!(?result, "update check");
        cx.update(|cx| show_update_result(result, cx));
    })
    .detach();
}

fn show_update_result(result: UpdateCheck, cx: &mut App) {
    in_main_window(cx, move |window, cx| {
        window.close_dialog(cx);
        let current = build_info::VERSION;
        let (lines, link) = match result {
            UpdateCheck::Newer { version, page } => (
                vec![format!("PortaCap {version} is available."), format!("You have {current}.")],
                Some(("Open Download Page", page)),
            ),
            UpdateCheck::UpToDate => {
                (vec![format!("PortaCap {current} is the newest version.")], None)
            }
            UpdateCheck::NoReleases => (
                vec![
                    "No releases are published on GitHub yet.".to_string(),
                    format!("You have {current}."),
                ],
                Some(("Open Releases Page", update_check::RELEASES_PAGE.to_string())),
            ),
            UpdateCheck::Failed(reason) => {
                (vec!["Could not check for updates.".to_string(), reason], None)
            }
        };
        open_dialog(
            window,
            cx,
            "Check for Updates",
            move |cx| text_block(&lines, cx),
            move || {
                let mut buttons = Vec::new();
                if let Some((label, url)) = &link {
                    buttons.push(link_button("update-link", label, url.clone()));
                }
                buttons.push(close_button());
                buttons
            },
        );
    });
}
