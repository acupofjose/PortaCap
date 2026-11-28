//! Why frame generation cannot be used or has stopped.

use std::path::PathBuf;

/// What went wrong with the NVIDIA runtime. The messages are shown to the user.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GeneratorError {
    /// The chosen folder lacks libraries the effect needs.
    #[error("{} has no {}", folder.display(), missing.join(", "))]
    MissingLibraries {
        /// The folder looked in.
        folder: PathBuf,
        /// File names that are not there.
        missing: Vec<&'static str>,
    },
    /// Windows would not load a library, for instance because one it depends on is missing.
    #[error("{} cannot be loaded: {reason}", path.display())]
    LibraryNotLoaded {
        /// The library file.
        path: PathBuf,
        /// What Windows said.
        reason: String,
    },
    /// A library is not the expected version: a function is missing from it.
    #[error("the NVIDIA runtime has no function {function}")]
    MissingFunction {
        /// The function looked for.
        function: String,
    },
    /// An NVIDIA function reported failure.
    #[error("NVIDIA {step} failed: {description} (status {status})")]
    Call {
        /// What was being done.
        step: &'static str,
        /// The runtime's status number.
        status: i32,
        /// The runtime's words for that number.
        description: String,
    },
    /// The two pictures cannot be used together.
    #[error("the two pictures differ in size or colour range")]
    MismatchedPictures,
}
