//! Frame generation on NVIDIA graphics cards (D-020): makes the picture halfway between two
//! captured ones with the "Video Frame Generation" effect of NVIDIA's Video Effects runtime.
//!
//! Nothing of NVIDIA's is in this repository or in the app download. The user installs the
//! runtime, under NVIDIA's own licence, and tells PortaCap which folder holds its libraries.
//! They are loaded while the app runs, so a computer without them loses only this feature.
//!
//! The function and structure declarations follow the headers NVIDIA publishes under the MIT
//! licence in <https://github.com/NVIDIA-Maxine/Maxine-VFX-SDK>. The parameter names of the
//! frame generation effect are not in those headers; they come from the effect's
//! documentation.
//!
//! All `unsafe` code is in the modules built only on Windows.

#[cfg(target_os = "windows")]
mod effect;
mod error;
#[cfg(target_os = "windows")]
mod ffi;
#[cfg(target_os = "windows")]
mod generator;
#[cfg(target_os = "windows")]
mod gpu_image;
#[cfg(target_os = "windows")]
mod library;
#[cfg(target_os = "windows")]
mod runtime;
mod runtime_folder;
mod yuv_colour_space;

pub use error::GeneratorError;
#[cfg(target_os = "windows")]
pub use generator::FrameGenerator;
pub use runtime_folder::{RUNTIME_LIBRARIES, missing_libraries};
