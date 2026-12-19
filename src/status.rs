//! Reads the shell hook's `status.json`, keeping the last good value on a bad read.

use std::io::ErrorKind;
use std::path::PathBuf;

use serde::Deserialize;

/// What the shell hook last reported.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(default)]
pub struct Status {
    pub cwd: String,
    pub shell: String,
}

/// Re-reads the status file on demand and remembers the last good value.
#[derive(Debug)]
pub struct StatusReader {
    path: PathBuf,
    last: Status,
}

impl StatusReader {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            last: Status::default(),
        }
    }

    /// Returns the current status, or the last good one if the file is mid-write.
    pub fn read(&mut self) -> Status {
        match std::fs::read(&self.path) {
            Ok(bytes) => {
                // Hooks written by Windows PowerShell 5.1 may prepend a UTF-8 BOM.
                let json = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
                if let Ok(status) = serde_json::from_slice(json) {
                    self.last = status;
                }
            }
            Err(e) if e.kind() == ErrorKind::NotFound => self.last = Status::default(),
            Err(_) => {}
        }
        self.last.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn status_keeps_last_good_on_partial_write() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("status.json");
        fs::write(&path, r#"{"cwd":"C:\\a","shell":"pwsh","ts":1}"#).unwrap();
        let mut r = StatusReader::new(path.clone());
        let good = r.read();
        assert_eq!(good.cwd, "C:\\a");
        assert_eq!(good.shell, "pwsh");
        fs::write(&path, r#"{"cwd":"C:\\b","sh"#).unwrap();
        assert_eq!(r.read(), good);
    }

    #[test]
    fn status_missing_file_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("status.json");
        fs::write(&path, r#"{"cwd":"C:\\a","shell":"cmd"}"#).unwrap();
        let mut r = StatusReader::new(path.clone());
        assert_eq!(r.read().cwd, "C:\\a");
        fs::remove_file(&path).unwrap();
        assert_eq!(r.read(), Status::default());
    }

    #[test]
    fn status_accepts_bom() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("status.json");
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(br#"{"cwd":"D:\\x","shell":"bash","ts":2}"#);
        fs::write(&path, bytes).unwrap();
        let s = StatusReader::new(path).read();
        assert_eq!(s.cwd, "D:\\x");
        assert_eq!(s.shell, "bash");
    }
}
