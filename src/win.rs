//! Thin safe wrappers over the Win32 calls this app needs.
#![expect(unsafe_code, reason = "this module wraps Win32 FFI")]

use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Console::{
    ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_ERROR_HANDLE, STD_HANDLE,
    STD_OUTPUT_HANDLE, SetStdHandle,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, w};

/// Attaches to the parent's console so `--dry-run` output reaches the terminal.
pub fn attach_parent_console() {
    // SAFETY: AttachConsole takes a plain process id constant and no pointers;
    // failure (no parent console) is harmless and ignored.
    if unsafe { AttachConsole(ATTACH_PARENT_PROCESS) }.is_err() {
        return;
    }
    // A GUI-subsystem process started without redirection has null std handles,
    // and attaching alone does not fill them in, so point them at the console.
    if !std_handle_is_valid(STD_OUTPUT_HANDLE) {
        redirect_to_console(STD_OUTPUT_HANDLE);
    }
    if !std_handle_is_valid(STD_ERROR_HANDLE) {
        redirect_to_console(STD_ERROR_HANDLE);
    }
}

fn std_handle_is_valid(which: STD_HANDLE) -> bool {
    // SAFETY: GetStdHandle only reads the process's std handle table.
    unsafe { GetStdHandle(which) }.is_ok_and(|h| !h.is_invalid() && !h.0.is_null())
}

fn redirect_to_console(which: STD_HANDLE) {
    // SAFETY: the path is a static NUL-terminated wide string, the other
    // pointer arguments are None, and the returned handle is handed straight
    // to SetStdHandle, which keeps it open for the life of the process.
    unsafe {
        let Ok(h): Result<HANDLE, _> = CreateFileW(
            w!("CONOUT$"),
            GENERIC_READ.0 | GENERIC_WRITE.0,
            FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        ) else {
            return;
        };
        let _ = SetStdHandle(which, h);
    }
}

/// Opens `path` with its associated program; returns false when Windows can't.
pub fn shell_open(path: &std::path::Path) -> bool {
    let file = HSTRING::from(path.as_os_str());
    // SAFETY: both strings are NUL-terminated wide strings that outlive the call;
    // no window, parameters or directory are passed.
    let result = unsafe { ShellExecuteW(None, w!("open"), &file, None, None, SW_SHOWNORMAL) };
    // ShellExecuteW reports success as a pseudo-handle greater than 32.
    result.0 as usize > 32
}
