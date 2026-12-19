//! One running copy per session, through the named mutex the Python version also uses.
#![expect(unsafe_code, reason = "this module wraps the Win32 named-mutex calls")]

use anyhow::Context;
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, GetLastError, HANDLE,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::core::HSTRING;

/// The mutex name shared with `warp_discord_presence.py`, so the two never run at once.
pub const MUTEX_NAME: &str = r"Local\warp_discord_presence";

/// Holds the named mutex open; another instance exists for as long as this lives.
#[derive(Debug)]
pub struct InstanceGuard(HANDLE);

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        // SAFETY: the handle came from CreateMutexW, is owned only by this guard
        // and is closed exactly once here.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Claims the named mutex; returns `None` when another instance already holds it.
pub fn acquire(name: &str) -> anyhow::Result<Option<InstanceGuard>> {
    let wide = HSTRING::from(name);
    // SAFETY: `wide` is a NUL-terminated wide string that outlives the call, and
    // no security attributes are passed. GetLastError is read straight after,
    // before any other API call can overwrite it.
    let (handle, last) = unsafe {
        let handle = CreateMutexW(None, false, &wide);
        (handle, GetLastError())
    };
    match handle {
        Ok(h) if last == ERROR_ALREADY_EXISTS => {
            drop(InstanceGuard(h));
            Ok(None)
        }
        Ok(h) => Ok(Some(InstanceGuard(h))),
        // A copy started elevated owns a mutex this process may not open.
        Err(_) if last == ERROR_ACCESS_DENIED => Ok(None),
        Err(e) => Err(e).context("can't create the single-instance mutex"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_acquire_sees_the_first_and_release_frees_it() {
        let name = format!(r"Local\warp_rpc_test_{}", std::process::id());
        let first = acquire(&name).unwrap();
        assert!(first.is_some());
        assert!(acquire(&name).unwrap().is_none());
        drop(first);
        assert!(acquire(&name).unwrap().is_some());
    }
}
