//! Frame generation on NVIDIA graphics cards (D-020): makes the picture halfway between two
//! captured ones with the "Video Frame Generation" effect of NVIDIA's Video Effects runtime.
//!
//! Nothing of NVIDIA's is in this repository or in the app download. The user gets the
//! runtime under NVIDIA's own licence, either by installing it and telling PortaCap which
//! folder holds its libraries, or by asking PortaCap to download it from NVIDIA. The libraries
//! are loaded while the app runs, so a computer without them loses only this feature.
//!
//! The function and structure declarations follow the headers NVIDIA publishes under the MIT
//! licence in <https://github.com/NVIDIA-Maxine/Maxine-VFX-SDK>. The parameter names of the
//! frame generation effect are not in those headers; they come from the effect's
//! documentation.
//!
//! All `unsafe` code is in the modules built only on Windows.

#[cfg(target_os = "windows")]
mod adapters;
#[cfg(target_os = "windows")]
mod effect;
mod error;
#[cfg(target_os = "windows")]
mod ffi;
#[cfg(target_os = "windows")]
mod generator;
#[cfg(target_os = "windows")]
mod gpu_image;
mod graphics_card;
#[cfg(target_os = "windows")]
mod install;
mod install_progress;
#[cfg(target_os = "windows")]
mod library;
mod package;
#[cfg(target_os = "windows")]
mod runtime;
mod runtime_folder;
mod yuv_colour_space;

#[cfg(target_os = "windows")]
pub use adapters::graphics_cards;
pub use error::GeneratorError;
#[cfg(target_os = "windows")]
pub use generator::FrameGenerator;
pub use graphics_card::{CardAdvice, DriverVersion, GraphicsCard, OLDEST_DRIVER, card_advice};
#[cfg(target_os = "windows")]
pub use install::{install_runtime, installed_library_folder};
pub use install_progress::{InstallError, InstallProgress, InstallStep};
pub use package::{LICENCE_PAGES, LicencePage, RUNTIME_PACKAGE, RuntimePackage};
pub use runtime_folder::{RUNTIME_LIBRARIES, missing_libraries};
