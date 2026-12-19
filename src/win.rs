//! Thin safe wrappers over the Win32 calls this app needs.
#![expect(unsafe_code, reason = "this module wraps Win32 FFI")]

use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};

/// Attaches to the parent's console so `--dry-run` output reaches the terminal.
pub fn attach_parent_console() {
    // SAFETY: AttachConsole takes a plain process id constant and no pointers;
    // failure (no parent console) is harmless and ignored.
    let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}
