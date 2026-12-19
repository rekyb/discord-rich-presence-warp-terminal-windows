//! File logger with size-based rotation and optional console mirroring.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

use anyhow::Context;
use log::{LevelFilter, Log, Metadata, Record};

const MAX_BYTES: u64 = 512_000;

struct Sink {
    path: PathBuf,
    file: Option<File>,
    size: u64,
}

impl Sink {
    fn open(path: PathBuf) -> Self {
        let _ = fs::create_dir_all(path.parent().unwrap_or(&path));
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .ok();
        let size = file
            .as_ref()
            .and_then(|f| f.metadata().ok())
            .map_or(0, |m| m.len());
        Self { path, file, size }
    }

    /// Moves the full log to `<name>.1` (replacing the old backup) and starts afresh.
    fn rotate(&mut self) {
        self.file = None;
        let mut backup = self.path.clone().into_os_string();
        backup.push(".1");
        let _ = fs::remove_file(&backup);
        let _ = fs::rename(&self.path, &backup);
        self.file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .ok();
        self.size = 0;
    }

    fn write_line(&mut self, line: &str) {
        if self.size + line.len() as u64 > MAX_BYTES {
            self.rotate();
        }
        if let Some(f) = self.file.as_mut()
            && f.write_all(line.as_bytes()).is_ok()
        {
            self.size += line.len() as u64;
        }
    }
}

#[derive(Debug)]
struct Logger {
    sink: Mutex<Sink>,
    console: bool,
}

impl std::fmt::Debug for Sink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sink")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl Log for Logger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= LevelFilter::Info
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = format!(
            "{} {}\n",
            chrono::Local::now().format("%H:%M:%S"),
            record.args()
        );
        if self.console {
            // Console output is `--dry-run` only; ignore a closed pipe.
            let _ = std::io::stdout().write_all(line.as_bytes());
        }
        self.sink
            .lock()
            .expect("log sink lock poisoned")
            .write_line(&line);
    }

    fn flush(&self) {}
}

/// Installs the global logger writing to the log file, and to stdout if `console`.
pub fn init(console: bool) -> anyhow::Result<()> {
    let logger = Logger {
        sink: Mutex::new(Sink::open(crate::paths::log_file())),
        console,
    };
    log::set_boxed_logger(Box::new(logger)).context("logger already installed")?;
    log::set_max_level(LevelFilter::Info);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotates_at_limit_keeping_one_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.log");
        let mut sink = Sink::open(path.clone());
        let line = "12:00:00 ".to_owned() + &"a".repeat(990) + "\n"; // 1000 bytes
        for _ in 0..600 {
            sink.write_line(&line);
        }
        let backup = dir.path().join("x.log.1");
        assert!(backup.exists());
        assert!(fs::metadata(&backup).unwrap().len() <= MAX_BYTES);
        assert!(fs::metadata(&path).unwrap().len() <= MAX_BYTES);
        assert!(!dir.path().join("x.log.2").exists());
    }
}
