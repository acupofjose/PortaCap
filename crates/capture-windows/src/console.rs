//! Sending log output to the console PortaCap was started from.
//!
//! A release build uses the "windows" subsystem, so starting it from Explorer opens no
//! console window. The price is that a start from a terminal is silent too, unless the app
//! attaches to that terminal's console itself. See
//! <https://learn.microsoft.com/windows/console/attachconsole>.

use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TYPE_UNKNOWN,
    GetFileType, OPEN_EXISTING,
};
use windows::Win32::System::Console::{
    ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_ERROR_HANDLE, STD_HANDLE,
    STD_OUTPUT_HANDLE, SetStdHandle,
};
use windows::core::w;

/// The streams the app writes to.
const OUTPUT_STREAMS: [STD_HANDLE; 2] = [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE];

/// Attaches to the console of the process that started this one, if it has one, so standard
/// output and standard error show there. Streams that already lead somewhere (a file, a pipe,
/// or a console of our own) are left as they are. Does nothing when there is no parent
/// console, for example after a start from Explorer.
///
/// Call it before the first line is written.
pub fn attach_parent_console() {
    // Attaching may replace the standard handles, so remember the ones that work.
    let before = OUTPUT_STREAMS.map(|stream| (stream, working_handle(stream)));
    // SAFETY: no pointers; fails harmlessly if there is no parent console or this process
    // already has a console.
    if unsafe { AttachConsole(ATTACH_PARENT_PROCESS) }.is_err() {
        return;
    }
    for (stream, handle) in before {
        match handle {
            Some(handle) => set_handle(stream, handle),
            None if working_handle(stream).is_none() => connect_to_console(stream),
            None => {}
        }
    }
}

/// The handle behind `stream`, if writing to it can work.
fn working_handle(stream: STD_HANDLE) -> Option<HANDLE> {
    // SAFETY: asks for one of this process's standard handles; no pointers.
    let handle = unsafe { GetStdHandle(stream) }.ok()?;
    if handle.is_invalid() {
        return None;
    }
    // SAFETY: querying the type of any handle value is safe; a stale one reads as unknown.
    let kind = unsafe { GetFileType(handle) };
    (kind != FILE_TYPE_UNKNOWN).then_some(handle)
}

/// Points `stream` at the screen of the console attached just now.
fn connect_to_console(stream: STD_HANDLE) {
    // SAFETY: `CONOUT$` is a static NUL-terminated name; no other pointers are passed.
    let console = unsafe {
        CreateFileW(
            w!("CONOUT$"),
            (GENERIC_READ | GENERIC_WRITE).0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    };
    // The handle stays open for the life of the process, like any standard handle.
    if let Ok(console) = console {
        set_handle(stream, console);
    }
}

/// Makes `handle` the process's handle for `stream`.
fn set_handle(stream: STD_HANDLE, handle: HANDLE) {
    // SAFETY: `handle` is an open handle that this process keeps open.
    if let Err(error) = unsafe { SetStdHandle(stream, handle) } {
        tracing::debug!(%error, "could not set a standard handle");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streams_that_work_are_left_alone() {
        let before = OUTPUT_STREAMS.map(working_handle);
        attach_parent_console();
        for (stream, handle) in OUTPUT_STREAMS.into_iter().zip(before) {
            if handle.is_some() {
                assert_eq!(working_handle(stream), handle);
            }
        }
    }
}
