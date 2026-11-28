//! Loading one dynamic library and looking up its functions.

use std::ffi::CStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
    LoadLibraryExW,
};
use windows::core::{PCSTR, PCWSTR};

use crate::GeneratorError;

/// A loaded library. It is never unloaded: the graphics runtimes it brings along keep
/// threads and state of their own, so unloading them while the app runs is not safe.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Library {
    module: HMODULE,
}

impl Library {
    /// Loads the library at `path`, which must be absolute. Windows looks for the libraries it
    /// depends on in the same folder and in the system folders, not in the current folder or
    /// the search path.
    pub(crate) fn load(path: &Path) -> Result<Self, GeneratorError> {
        let wide_path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let search = LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS;
        // SAFETY: `wide_path` is a zero-terminated string that outlives the call. Loading runs
        // the library's start-up code, which is why only a folder the user chose is used.
        let module = unsafe { LoadLibraryExW(PCWSTR(wide_path.as_ptr()), None, search) };
        match module {
            Ok(module) => Ok(Self { module }),
            Err(error) => Err(GeneratorError::LibraryNotLoaded {
                path: path.to_path_buf(),
                reason: error.message(),
            }),
        }
    }

    /// The function called `name`.
    ///
    /// # Safety
    /// `Function` must be a function pointer type with the signature the library gives `name`.
    pub(crate) unsafe fn function<Function: Copy>(
        &self,
        name: &CStr,
    ) -> Result<Function, GeneratorError> {
        // SAFETY: the module stays loaded, and `name` is zero-terminated.
        let address = unsafe { GetProcAddress(self.module, PCSTR(name.as_ptr().cast())) };
        let Some(address) = address else {
            let function = name.to_string_lossy().into_owned();
            return Err(GeneratorError::MissingFunction { function });
        };
        assert_eq!(size_of::<Function>(), size_of_val(&address), "not a function pointer");
        // SAFETY: both are function pointers of the same size, and the caller vouches for the
        // signature.
        Ok(unsafe { std::mem::transmute_copy(&address) })
    }
}
