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

/// Whether a store writes its read problems to the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reporting {
    /// Log each new problem once.
    Log,
    /// Stay silent; another store watching the same file already logs.
    Quiet,
}

/// Owns the settings file path, the last good settings and what was last seen on disk.
#[derive(Debug, Clone)]
pub struct SettingsStore {
    path: PathBuf,
    reporting: Reporting,
    current: Settings,
    /// Stamp of the content `current` came from; `None` while the file is absent.
    seen: Option<Stamp>,
    /// Whether the first refresh has happened, so the first one always reports a change.
    primed: bool,
    /// Whether the file has parsed (or been saved) at least once in this process.
    good: bool,
    /// Stamp of the last unparsable content, so it is parsed and logged once.
    bad: Option<Stamp>,
    /// Why the file on disk can't be used right now (bad JSON or an I/O error).
    file_error: Option<String>,
    /// Whether the content on disk fails to parse; an edit in progress must not stay visible.
    parse_broken: bool,
    /// Consecutive checks that found the file missing after it had been seen.
    missing_checks: u8,
}

/// Modification time plus length: coarse clocks can give two writes the same mtime.
type Stamp = (SystemTime, u64);

/// Checks in a row a once-seen file must be missing before defaults apply.
const MISSING_CHECKS_FOR_DEFAULTS: u8 = 2;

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
    /// Creates a store for `path`; nothing is read until the first refresh.
    pub fn new(path: PathBuf, reporting: Reporting) -> SettingsStore {
        SettingsStore {
            path,
            reporting,
            current: Settings::default(),
            seen: None,
            primed: false,
            good: false,
            bad: None,
            file_error: None,
            parse_broken: false,
            missing_checks: 0,
        }
    }

    /// The same store state, logging per `reporting`.
    pub fn with_reporting(mut self, reporting: Reporting) -> SettingsStore {
        self.reporting = reporting;
        self
    }

    /// The settings to act on: paused while the file's content is unparsable (fail closed).
    ///
    /// A transient I/O error after a good load keeps the last good settings unchanged.
    pub fn effective(&self) -> Settings {
        if self.parse_broken || self.file_error.is_some() && !self.good {
            Settings {
                enabled: false,
                ..self.current.clone()
            }
        } else {
            self.current.clone()
        }
    }

    /// Why the file on disk can't be used, or `None` when it is fine or absent.
    pub fn file_error(&self) -> Option<&str> {
        self.file_error.as_deref()
    }

    /// Where the settings live.
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }

    /// Rereads the file if it changed; true when the effective settings or file error changed.
    pub fn refresh(&mut self) -> bool {
        let before = (self.effective(), self.file_error.clone());
        let first = !self.primed;
        self.reload();
        self.primed = true;
        first || before != (self.effective(), self.file_error.clone())
    }

    fn reload(&mut self) {
        let stamp = match fs::metadata(&self.path) {
            Ok(meta) => stamp_of(&meta),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                self.on_missing();
                return;
            }
            Err(e) => {
                self.note_error(format!("Can't stat {}: {e}", self.path.display()));
                return;
            }
        };
        self.missing_checks = 0;
        if self.primed && stamp == self.seen && self.file_error.is_none()
            || stamp.is_some() && stamp == self.bad
        {
            return;
        }
        let bytes = match fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(e) => {
                // Possibly a transient lock (sharing violation, antivirus): retry next call.
                self.note_error(format!("Can't read {}: {e}", self.path.display()));
                return;
            }
        };
        match parse(&bytes) {
            Ok(settings) => {
                self.good = true;
                self.seen = stamp;
                self.bad = None;
                self.parse_broken = false;
                self.file_error = None;
                self.current = settings;
            }
            Err(e) => {
                // Never touch the user's file; pause on the last good settings (or defaults).
                self.bad = stamp;
                self.parse_broken = true;
                self.note_error(format!("Ignoring {}: {e:#}", self.path.display()));
            }
        }
    }

    /// Records a file problem, logging it only when it differs from the previous one.
    fn note_error(&mut self, msg: String) {
        if self.file_error.as_deref() != Some(&msg) {
            if self.reporting == Reporting::Log {
                if self.good && !self.parse_broken {
                    log::info!("[!] {msg} (keeping the last good settings)");
                } else {
                    log::info!("[!] {msg} (presence paused until it is fixed)");
                }
            }
            self.file_error = Some(msg);
        }
    }

    fn on_missing(&mut self) {
        self.file_error = None;
        self.bad = None;
        // Editors may delete and then rename a new file in: give it one more check.
        if self.seen.is_some() {
            self.missing_checks = self.missing_checks.saturating_add(1);
            if self.missing_checks < MISSING_CHECKS_FOR_DEFAULTS {
                return;
            }
        }
        self.seen = None;
        self.parse_broken = false;
        self.current = Settings::default();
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
        self.good = true;
        self.bad = None;
        self.parse_broken = false;
        self.file_error = None;
        self.missing_checks = 0;
        self.current = settings.clone();
        Ok(())
    }

    /// Where the previous file is kept by [`restore_defaults`](Self::restore_defaults).
    pub fn backup_path(&self) -> PathBuf {
        let mut bak = self.path.clone().into_os_string();
        bak.push(".bak");
        PathBuf::from(bak)
    }

    /// Backs the file up to `settings.json.bak`, then writes the defaults, even if it is broken.
    /// A file that already holds the defaults is not backed up.
    ///
    /// If the backup fails, the file is left alone and the error is returned.
    pub fn restore_defaults(&mut self) -> io::Result<RestoreOutcome> {
        // A file that already holds the defaults must not overwrite the real backup.
        let already_default = fs::read(&self.path)
            .is_ok_and(|bytes| parse(&bytes).is_ok_and(|s| s == Settings::default()));
        let outcome = if already_default {
            RestoreOutcome::AlreadyDefault
        } else {
            match fs::copy(&self.path, self.backup_path()) {
                Ok(_) => RestoreOutcome::BackedUp,
                Err(e) if e.kind() == io::ErrorKind::NotFound => RestoreOutcome::NoFile,
                Err(e) => return Err(e),
            }
        };
        self.save(&Settings::default())?;
        Ok(outcome)
    }
}

/// What [`SettingsStore::restore_defaults`] did with the old file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoreOutcome {
    /// The old file was copied to `settings.json.bak` first.
    BackedUp,
    /// There was no file to back up.
    NoFile,
    /// The file already held the defaults, so the existing backup was kept.
    AlreadyDefault,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn store_in(dir: &tempfile::TempDir) -> SettingsStore {
        SettingsStore::new(dir.path().join("settings.json"), Reporting::Quiet)
    }

    #[test]
    fn missing_file_gives_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = store_in(&dir);
        assert!(store.refresh());
        assert!(!store.refresh());
        assert_eq!(store.effective(), Settings::default());
        assert_eq!(store.file_error(), None);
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
        assert!(store.refresh());
        assert_eq!(
            store.effective(),
            Settings {
                folder: FolderMode::Name,
                show_timer: false,
                ..Settings::default()
            }
        );
    }

    #[test]
    fn bad_json_pauses_on_last_good_and_leaves_file_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, "{\"show_branch\": false}").unwrap();
        let mut store = store_in(&dir);
        store.refresh();
        let good = store.effective();
        assert!(!good.show_branch);

        let bad = "{ this is not json, and longer than before";
        fs::write(&path, bad).unwrap();
        // Paused on the last good settings.
        assert!(store.refresh());
        assert!(!store.refresh());
        assert_eq!(
            store.effective(),
            Settings {
                enabled: false,
                ..good
            }
        );
        assert!(store.file_error().is_some());
        assert_eq!(fs::read_to_string(&path).unwrap(), bad);
    }

    #[test]
    fn bad_file_at_startup_pauses() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        // Windows path with single backslashes: not valid JSON.
        fs::write(&path, "{\"hidden_folders\": [\"C:\\clients\\acme\"]}").unwrap();
        let mut store = store_in(&dir);
        assert!(store.refresh());
        assert!(!store.effective().enabled);
        assert!(store.file_error().is_some());
        // Retried every tick, still paused.
        assert!(!store.refresh());
        assert!(!store.effective().enabled);
    }

    #[test]
    fn bad_file_at_startup_recovers_once_fixed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, "{ broken").unwrap();
        let mut store = store_in(&dir);
        store.refresh();
        assert!(!store.effective().enabled);
        fs::write(&path, "{\"hidden_folders\": [\"C:/clients/acme\"]}").unwrap();
        assert!(store.refresh());
        let fixed = store.effective();
        assert!(fixed.enabled);
        assert_eq!(fixed.hidden_folders, ["C:/clients/acme"]);
        assert_eq!(store.file_error(), None);
    }

    #[test]
    fn delete_then_recreate_within_one_check_keeps_last_good() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let content = "{\"hidden_folders\": [\"C:/secret\"]}";
        fs::write(&path, content).unwrap();
        let mut store = store_in(&dir);
        store.refresh();
        let good = store.effective();

        fs::remove_file(&path).unwrap();
        assert!(!store.refresh());
        assert_eq!(store.effective(), good);
        fs::write(&path, content).unwrap();
        store.refresh();
        assert_eq!(store.effective(), good);
    }

    #[test]
    fn file_missing_on_two_checks_gives_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, "{\"hidden_folders\": [\"C:/secret\"]}").unwrap();
        let mut store = store_in(&dir);
        store.refresh();
        fs::remove_file(&path).unwrap();
        assert!(!store.refresh());
        assert!(store.refresh());
        assert_eq!(store.effective(), Settings::default());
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
        SettingsStore::new(path.clone(), Reporting::Quiet)
            .save(&wanted)
            .unwrap();

        let raw = fs::read(&path).unwrap();
        assert!(!raw.starts_with(&[0xEF, 0xBB, 0xBF]));
        assert!(!path.with_extension("json.tmp").exists());

        let mut fresh = SettingsStore::new(path, Reporting::Quiet);
        assert!(fresh.refresh());
        assert_eq!(fresh.effective(), wanted);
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
        assert!(!store.refresh());
        assert_eq!(store.effective(), wanted);
    }

    #[test]
    fn bad_edit_after_good_load_pauses() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, "{\"enabled\": true, \"show_branch\": false}").unwrap();
        let mut store = store_in(&dir);
        store.refresh();
        let good = store.effective();
        assert!(good.enabled);

        fs::write(&path, "{\"hidden_folders\": [\"C:\\clients\\acme\"]}").unwrap();
        assert!(store.refresh());
        assert!(store.file_error().is_some());
        assert_eq!(
            store.effective(),
            Settings {
                enabled: false,
                ..good
            }
        );
        // Stays paused on later ticks.
        assert!(!store.refresh());
        assert!(!store.effective().enabled);
    }

    #[test]
    fn fixed_edit_resumes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, "{}").unwrap();
        let mut store = store_in(&dir);
        store.refresh();
        fs::write(&path, "{ broken").unwrap();
        store.refresh();
        assert!(!store.effective().enabled);

        fs::write(&path, "{\"hidden_folders\": [\"C:/clients/acme\"]}").unwrap();
        assert!(store.refresh());
        let fixed = store.effective();
        assert!(fixed.enabled);
        assert_eq!(fixed.hidden_folders, ["C:/clients/acme"]);
        assert_eq!(store.file_error(), None);

        // A fixed file that itself says enabled=false stays paused.
        fs::write(&path, "{ broken again").unwrap();
        store.refresh();
        fs::write(&path, "{\"enabled\": false}").unwrap();
        store.refresh();
        assert!(!store.effective().enabled);
        assert_eq!(store.file_error(), None);
    }

    #[test]
    fn io_error_after_good_load_keeps_last_good() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, "{\"show_timer\": false}").unwrap();
        let mut store = store_in(&dir);
        store.refresh();
        let good = store.effective();
        assert!(good.enabled);

        // Swap the file for a directory: stat works, read fails, like a locked file.
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        store.refresh();
        assert!(store.file_error().is_some());
        assert_eq!(store.effective(), good);
    }

    #[test]
    fn recovers_after_bad_json_is_fixed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, "{\"show_branch\": false}").unwrap();
        let mut store = store_in(&dir);
        store.refresh();
        fs::write(&path, "{ broken").unwrap();
        store.refresh();
        assert!(!store.effective().enabled, "a broken edit pauses");
        fs::write(&path, "{\"show_shell\": false, \"show_timer\": false}").unwrap();
        assert!(store.refresh());
        let fixed = store.effective();
        assert!(!fixed.show_shell && fixed.show_branch);
        assert_eq!(store.file_error(), None);
    }

    #[test]
    fn save_over_existing_file_is_not_reported_as_change() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("settings.json"), "{}").unwrap();
        let mut store = store_in(&dir);
        store.refresh();
        let wanted = Settings {
            folder: FolderMode::Name,
            ..Settings::default()
        };
        store.save(&wanted).unwrap();
        assert!(!store.refresh());
        assert_eq!(store.effective(), wanted);
    }

    #[test]
    fn external_edit_after_own_save_is_detected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut store = store_in(&dir);
        store.save(&Settings::default()).unwrap();
        fs::write(&path, "{\"enabled\": false}").unwrap();
        assert!(store.refresh());
        assert!(!store.effective().enabled);
    }

    #[test]
    fn unreadable_path_is_retried_and_pauses() {
        let dir = tempfile::tempdir().unwrap();
        // A directory where the file should be: stat works, read fails.
        let path = dir.path().join("settings.json");
        fs::create_dir(&path).unwrap();
        let mut store = store_in(&dir);
        store.refresh();
        assert!(!store.refresh());
        assert!(store.bad.is_none());
        assert!(store.file_error().is_some());
        assert!(!store.effective().enabled);
        fs::remove_dir(&path).unwrap();
        fs::write(&path, "{\"show_timer\": false}").unwrap();
        assert!(store.refresh());
        assert!(store.file_error().is_none());
        assert!(store.effective().enabled);
    }

    #[test]
    fn restore_defaults_backs_up_and_writes_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let bad = b"{\"hidden_folders\": [\"C:\\clients\\acme\"]}";
        fs::write(&path, bad).unwrap();
        let mut store = store_in(&dir);
        store.refresh();
        assert!(store.file_error().is_some());

        assert_eq!(store.restore_defaults().unwrap(), RestoreOutcome::BackedUp);
        assert_eq!(fs::read(dir.path().join("settings.json.bak")).unwrap(), bad);
        let mut fresh = store_in(&dir);
        fresh.refresh();
        assert_eq!(fresh.effective(), Settings::default());
        assert_eq!(store.file_error(), None);
        assert!(store.effective().enabled);
        assert!(!store.refresh());
        assert!(!dir.path().join("settings.json.tmp").exists());
    }

    #[test]
    fn restore_defaults_without_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = store_in(&dir);
        assert_eq!(store.restore_defaults().unwrap(), RestoreOutcome::NoFile);
        assert!(!dir.path().join("settings.json.bak").exists());
        let mut fresh = store_in(&dir);
        fresh.refresh();
        assert_eq!(fresh.effective(), Settings::default());
        assert!(dir.path().join("settings.json").exists());
    }

    #[test]
    fn restore_defaults_overwrites_old_backup() {
        let dir = tempfile::tempdir().unwrap();
        let bak = dir.path().join("settings.json.bak");
        fs::write(&bak, "old backup").unwrap();
        fs::write(dir.path().join("settings.json"), "{\"show_shell\": false}").unwrap();
        let mut store = store_in(&dir);
        store.refresh();
        store.restore_defaults().unwrap();
        assert_eq!(fs::read_to_string(&bak).unwrap(), "{\"show_shell\": false}");
        assert_eq!(store.effective(), Settings::default());
    }

    #[test]
    fn restore_defaults_leaves_file_alone_when_backup_fails() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, "{ broken").unwrap();
        // A directory where the backup should go makes the copy fail.
        fs::create_dir(dir.path().join("settings.json.bak")).unwrap();
        let mut store = store_in(&dir);
        store.refresh();
        assert!(store.restore_defaults().is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "{ broken");
        assert!(store.file_error().is_some());
    }

    #[test]
    fn restore_twice_keeps_real_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let real = "{\"show_shell\": false}";
        fs::write(&path, real).unwrap();
        let mut store = store_in(&dir);
        store.refresh();
        assert_eq!(store.restore_defaults().unwrap(), RestoreOutcome::BackedUp);
        assert_eq!(
            store.restore_defaults().unwrap(),
            RestoreOutcome::AlreadyDefault
        );
        assert_eq!(
            fs::read_to_string(dir.path().join("settings.json.bak")).unwrap(),
            real
        );
        assert_eq!(store.effective(), Settings::default());
    }
}
