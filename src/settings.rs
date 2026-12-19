//! User settings from `settings.json`: defaults, tolerant parsing and safe reload.
use std::{fs, io, path::PathBuf, time::SystemTime};

use serde::{Deserialize, Serialize};

/// How much of the working directory the card shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FolderMode {
    /// The whole path.
    #[default]
    Full,
    /// Only the last path component.
    Name,
    /// No folder at all.
    Hidden,
}

/// What the user chose to show on the card.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent toggles that mirror the settings.json keys"
)]
pub struct Settings {
    pub enabled: bool,
    pub folder: FolderMode,
    pub show_branch: bool,
    pub show_shell: bool,
    pub show_timer: bool,
    pub show_button: bool,
    pub hidden_folders: Vec<String>,
    pub hidden_text: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: true,
            folder: FolderMode::Full,
            show_branch: true,
            show_shell: true,
            show_timer: true,
            show_button: true,
            hidden_folders: Vec::new(),
            hidden_text: "Working on something private".to_owned(),
        }
    }
}

/// Owns the settings file path, the last good settings and what was last seen on disk.
#[derive(Debug)]
pub struct SettingsStore {
    path: PathBuf,
    current: Settings,
    /// Stamp of the content `current` came from; `None` while the file is absent.
    seen: Option<Stamp>,
    /// Whether the first reload has happened (so missing-file defaults are reported once).
    primed: bool,
    /// Stamp of the last unparsable content, so it is logged once.
    bad: Option<Stamp>,
    /// Last I/O error seen (stat or read), so a persistent one is logged once.
    io_error: Option<String>,
}

/// Modification time plus length: coarse clocks can give two writes the same mtime.
type Stamp = (SystemTime, u64);

fn stamp_of(meta: &fs::Metadata) -> Option<Stamp> {
    Some((meta.modified().ok()?, meta.len()))
}

fn parse(bytes: &[u8]) -> anyhow::Result<Settings> {
    use anyhow::Context;
    let text = std::str::from_utf8(bytes).context("not valid UTF-8")?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    serde_json::from_str(text).context("invalid JSON")
}

impl SettingsStore {
    /// Creates a store for `path`; nothing is read until the first reload.
    pub fn new(path: PathBuf) -> SettingsStore {
        SettingsStore {
            path,
            current: Settings::default(),
            seen: None,
            primed: false,
            bad: None,
            io_error: None,
        }
    }

    /// The last good settings.
    pub fn current(&self) -> &Settings {
        &self.current
    }

    /// Returns new settings only when the file changed on disk and parsed.
    pub fn load_if_changed(&mut self) -> Option<Settings> {
        let stamp = match fs::metadata(&self.path) {
            Ok(meta) => stamp_of(&meta),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                self.io_error = None;
                return self.on_missing();
            }
            Err(e) => {
                self.note_io_error("stat", &e);
                return None;
            }
        };
        if self.primed && stamp == self.seen || stamp.is_some() && stamp == self.bad {
            return None;
        }
        let bytes = match fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(e) => {
                // Possibly a transient lock (sharing violation, antivirus): retry next call.
                self.note_io_error("read", &e);
                return None;
            }
        };
        self.io_error = None;
        match parse(&bytes) {
            Ok(settings) => {
                self.primed = true;
                self.seen = stamp;
                self.bad = None;
                self.current = settings.clone();
                Some(settings)
            }
            Err(e) => {
                // Keep the last good settings and never touch the user's file.
                log::info!("[!] Ignoring {}: {e}", self.path.display());
                self.bad = stamp;
                None
            }
        }
    }

    /// Logs an I/O error only when it differs from the previous one.
    fn note_io_error(&mut self, what: &str, e: &io::Error) {
        let msg = format!("{what} {}: {e}", self.path.display());
        if self.io_error.as_deref() != Some(&msg) {
            log::info!("[!] Can't {msg}");
            self.io_error = Some(msg);
        }
    }

    fn on_missing(&mut self) -> Option<Settings> {
        if self.primed && self.seen.is_none() {
            return None;
        }
        self.primed = true;
        self.seen = None;
        self.bad = None;
        self.current = Settings::default();
        Some(self.current.clone())
    }

    /// Writes `settings` atomically and remembers the file stamp so it isn't reloaded.
    pub fn save(&mut self, settings: &Settings) -> io::Result<()> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let json = serde_json::to_string_pretty(settings).map_err(io::Error::other)?;
        let mut tmp = self.path.clone().into_os_string();
        tmp.push(".tmp");
        let tmp = PathBuf::from(tmp);
        if let Err(e) = fs::write(&tmp, json) {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
        if let Err(e) = fs::rename(&tmp, &self.path) {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
        self.seen = fs::metadata(&self.path).ok().and_then(|m| stamp_of(&m));
        self.primed = true;
        self.bad = None;
        self.io_error = None;
        self.current = settings.clone();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn store_in(dir: &tempfile::TempDir) -> SettingsStore {
        SettingsStore::new(dir.path().join("settings.json"))
    }

    #[test]
    fn missing_file_gives_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = store_in(&dir);
        assert_eq!(store.load_if_changed(), Some(Settings::default()));
        assert_eq!(store.load_if_changed(), None);
        assert_eq!(store.current(), &Settings::default());
    }

    #[test]
    fn partial_file_fills_defaults() {
        let dir = tempfile::tempdir().unwrap();
        // A BOM is accepted, as PowerShell 5.1 writes one.
        fs::write(
            dir.path().join("settings.json"),
            "\u{feff}{\"folder\": \"name\", \"show_timer\": false}",
        )
        .unwrap();
        let mut store = store_in(&dir);
        let loaded = store.load_if_changed().unwrap();
        assert_eq!(
            loaded,
            Settings {
                folder: FolderMode::Name,
                show_timer: false,
                ..Settings::default()
            }
        );
    }

    #[test]
    fn bad_json_keeps_last_good_and_leaves_file_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, "{\"show_branch\": false}").unwrap();
        let mut store = store_in(&dir);
        let good = store.load_if_changed().unwrap();
        assert!(!good.show_branch);

        let bad = "{ this is not json, and longer than before";
        fs::write(&path, bad).unwrap();
        assert_eq!(store.load_if_changed(), None);
        assert_eq!(store.load_if_changed(), None);
        assert_eq!(store.current(), &good);
        assert_eq!(fs::read_to_string(&path).unwrap(), bad);
    }

    #[test]
    fn save_then_load_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("settings.json");
        let wanted = Settings {
            enabled: false,
            folder: FolderMode::Hidden,
            hidden_folders: vec!["C:/secret/**".to_owned()],
            hidden_text: "Nope".to_owned(),
            ..Settings::default()
        };
        SettingsStore::new(path.clone()).save(&wanted).unwrap();

        let raw = fs::read(&path).unwrap();
        assert!(!raw.starts_with(&[0xEF, 0xBB, 0xBF]));
        assert!(!path.with_extension("json.tmp").exists());

        let mut fresh = SettingsStore::new(path);
        assert_eq!(fresh.load_if_changed(), Some(wanted));
    }

    #[test]
    fn own_save_is_not_reported_as_change() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = store_in(&dir);
        let wanted = Settings {
            show_button: false,
            ..Settings::default()
        };
        store.save(&wanted).unwrap();
        assert_eq!(store.load_if_changed(), None);
        assert_eq!(store.current(), &wanted);
    }

    #[test]
    fn recovers_after_bad_json_is_fixed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, "{\"show_branch\": false}").unwrap();
        let mut store = store_in(&dir);
        store.load_if_changed().unwrap();
        fs::write(&path, "{ broken").unwrap();
        assert_eq!(store.load_if_changed(), None);
        fs::write(&path, "{\"show_shell\": false, \"show_timer\": false}").unwrap();
        let fixed = store.load_if_changed().unwrap();
        assert!(!fixed.show_shell && fixed.show_branch);
    }

    #[test]
    fn save_over_existing_file_is_not_reported_as_change() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("settings.json"), "{}").unwrap();
        let mut store = store_in(&dir);
        store.load_if_changed().unwrap();
        let wanted = Settings {
            folder: FolderMode::Name,
            ..Settings::default()
        };
        store.save(&wanted).unwrap();
        assert_eq!(store.load_if_changed(), None);
        assert_eq!(store.current(), &wanted);
    }

    #[test]
    fn external_edit_after_own_save_is_detected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut store = store_in(&dir);
        store.save(&Settings::default()).unwrap();
        fs::write(&path, "{\"enabled\": false}").unwrap();
        let edited = store.load_if_changed().unwrap();
        assert!(!edited.enabled);
    }

    #[test]
    fn unreadable_path_is_retried_not_marked_bad() {
        let dir = tempfile::tempdir().unwrap();
        // A directory where the file should be: stat works, read fails.
        let path = dir.path().join("settings.json");
        fs::create_dir(&path).unwrap();
        let mut store = store_in(&dir);
        assert_eq!(store.load_if_changed(), None);
        assert_eq!(store.load_if_changed(), None);
        assert!(store.bad.is_none());
        assert!(store.io_error.is_some());
        fs::remove_dir(&path).unwrap();
        fs::write(&path, "{\"enabled\": false}").unwrap();
        assert!(store.load_if_changed().is_some());
        assert!(store.io_error.is_none());
    }
}
