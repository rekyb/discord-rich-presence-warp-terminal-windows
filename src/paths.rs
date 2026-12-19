//! Locations of the files shared with the shell hooks.

use std::env;
use std::path::PathBuf;

fn base(var: &str, fallback: &[&str]) -> PathBuf {
    env::var_os(var).map_or_else(
        || {
            let mut p = env::home_dir().unwrap_or_default();
            p.extend(fallback);
            p
        },
        PathBuf::from,
    )
}

/// Directory for machine-local state: status and log (`%LOCALAPPDATA%\warp_rpc`).
pub fn local_dir() -> PathBuf {
    base("LOCALAPPDATA", &["AppData", "Local"]).join("warp_rpc")
}

fn roaming_dir() -> PathBuf {
    base("APPDATA", &["AppData", "Roaming"]).join("warp_rpc")
}

fn env_or(var: &str, default: impl FnOnce() -> PathBuf) -> PathBuf {
    env::var_os(var).map_or_else(default, PathBuf::from)
}

/// The shell hook's status file; `RPC_STATUS_FILE` overrides it.
pub fn status_file() -> PathBuf {
    env_or("RPC_STATUS_FILE", || local_dir().join("status.json"))
}

/// The user's focus rules; `FOCUS_CFG` overrides it.
pub fn focus_file() -> PathBuf {
    env_or("FOCUS_CFG", || roaming_dir().join("focus.json"))
}

/// The tray app's settings file.
pub fn settings_file() -> PathBuf {
    roaming_dir().join("settings.json")
}

/// The rotating log file.
pub fn log_file() -> PathBuf {
    local_dir().join("warp_rpc.log")
}
