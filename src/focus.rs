//! Focus rules from `focus.json` and folder-pattern matching.
use std::{fs, io, path::PathBuf, time::SystemTime};

use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use serde::{Deserialize, Serialize};

/// A button shown on the card.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FocusButton {
    pub label: String,
    pub url: String,
}

/// One user rule: folder patterns plus the card fields it overrides.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FocusRule {
    pub name: String,
    #[serde(rename = "match")]
    pub patterns: Vec<String>,
    pub details: Option<String>,
    pub state: Option<String>,
    pub large_image: Option<String>,
    pub large_text: Option<String>,
    pub small_image: Option<String>,
    pub small_text: Option<String>,
    pub buttons: Vec<FocusButton>,
    pub reset_timer_on_enter: bool,
}

#[derive(Debug, Deserialize)]
struct FocusFile {
    #[serde(default)]
    rules: Vec<FocusRule>,
}

/// A rule with its folder patterns compiled once, at load time.
#[derive(Debug, Clone)]
pub struct CompiledRule {
    pub rule: FocusRule,
    matcher: PathMatcher,
}

impl CompiledRule {
    /// Compiles the rule's patterns, logging each bad one.
    pub fn new(rule: FocusRule) -> Self {
        let matcher = PathMatcher::new(&rule.patterns);
        Self { rule, matcher }
    }
}

/// Modification time plus length: coarse clocks can give two writes the same mtime.
type Stamp = (SystemTime, u64);

/// Reads `focus.json` and reloads it only when the file changes.
#[derive(Debug)]
pub struct FocusStore {
    path: PathBuf,
    rules: Vec<CompiledRule>,
    /// Stamp of the content `rules` came from.
    seen: Option<Stamp>,
    /// Stamp of the last unparsable content, so it is logged once.
    bad: Option<Stamp>,
    /// Last I/O error seen, so a persistent one is logged once.
    io_error: Option<String>,
}

impl FocusStore {
    /// Creates a store for `path`; nothing is read until `rules` is called.
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            rules: Vec::new(),
            seen: None,
            bad: None,
            io_error: None,
        }
    }

    /// Returns the last good rules, reloading first if the file changed.
    pub fn rules(&mut self) -> &[CompiledRule] {
        self.refresh();
        &self.rules
    }

    fn refresh(&mut self) {
        let stamp = match fs::metadata(&self.path) {
            Ok(meta) => meta.modified().ok().map(|m| (m, meta.len())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                self.io_error = None;
                self.rules.clear();
                self.seen = None;
                self.bad = None;
                return;
            }
            Err(e) => {
                self.note_io_error("stat", &e);
                return;
            }
        };
        if stamp.is_some() && (stamp == self.seen || stamp == self.bad) {
            return;
        }
        let bytes = match fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(e) => {
                // Possibly a transient lock: retry on the next call.
                self.note_io_error("read", &e);
                return;
            }
        };
        self.io_error = None;
        let text = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
        match serde_json::from_slice::<FocusFile>(text) {
            Ok(file) => {
                self.rules = file.rules.into_iter().map(CompiledRule::new).collect();
                self.seen = stamp;
                self.bad = None;
            }
            Err(e) => {
                // Keep the last good rules and never touch the user's file.
                log::info!("[!] Bad focus config {}: {e}", self.path.display());
                self.bad = stamp;
            }
        }
    }

    fn note_io_error(&mut self, what: &str, e: &io::Error) {
        let msg = format!("{what} {}: {e}", self.path.display());
        if self.io_error.as_deref() != Some(&msg) {
            log::info!("[!] Cannot {msg}");
            self.io_error = Some(msg);
        }
    }
}

/// Matching needs one slash style and no trailing slash, except on a drive root (`C:/`).
fn normalize(path: &str) -> String {
    let mut p = path.replace('\\', "/").trim_end_matches('/').to_string();
    if p.len() == 2 && p.ends_with(':') {
        p.push('/');
    }
    p
}

/// Case-insensitive folder globs that treat `/` and `\` alike.
#[derive(Debug, Clone)]
pub struct PathMatcher {
    set: GlobSet,
}

impl PathMatcher {
    /// Builds a matcher, expanding `~` from `USERPROFILE`.
    pub fn new(patterns: &[String]) -> Self {
        let home = std::env::var("USERPROFILE").unwrap_or_default();
        Self::with_home(patterns, &home)
    }

    /// Like `new`, with an explicit home directory.
    pub fn with_home(patterns: &[String], home: &str) -> Self {
        let mut builder = GlobSetBuilder::new();
        for raw in patterns {
            let pattern = match raw.strip_prefix('~') {
                Some(rest) if rest.is_empty() || rest.starts_with(['/', '\\']) => {
                    format!("{home}{rest}")
                }
                _ => raw.clone(),
            };
            let pattern = normalize(&pattern);
            match GlobBuilder::new(&pattern).case_insensitive(true).build() {
                Ok(glob) => {
                    builder.add(glob);
                }
                Err(e) => log::info!("[!] Ignoring bad folder pattern {raw:?}: {e}"),
            }
        }
        let set = builder.build().unwrap_or_else(|e| {
            log::info!("[!] Folder patterns unusable: {e}");
            GlobSet::empty()
        });
        Self { set }
    }

    /// Whether `cwd` or any of its ancestors matches; an empty `cwd` never does.
    ///
    /// Ancestors count so that a pattern naming a folder hides everything below it.
    pub fn matches(&self, cwd: &str) -> bool {
        if cwd.is_empty() {
            return false;
        }
        let mut current = normalize(cwd);
        loop {
            if self.set.is_match(&current) {
                return true;
            }
            let Some(i) = current.rfind('/') else {
                return false;
            };
            let parent = normalize(&current[..i]);
            if parent.is_empty() || parent == current {
                return false;
            }
            current = parent;
        }
    }
}

/// Returns the first rule with a pattern matching `cwd`.
pub fn match_rule<'a>(cwd: &str, rules: &'a [CompiledRule]) -> Option<&'a FocusRule> {
    rules
        .iter()
        .find(|c| c.matcher.matches(cwd))
        .map(|c| &c.rule)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: &str = r"C:\Users\Test";

    fn m(patterns: &[&str]) -> PathMatcher {
        let p: Vec<String> = patterns.iter().map(|s| (*s).to_string()).collect();
        PathMatcher::with_home(&p, HOME)
    }

    #[test]
    fn matches_case_insensitive() {
        assert!(m(&["C:/Projects/*"]).matches(r"c:\PROJECTS\App"));
    }

    #[test]
    fn matches_mixed_slashes_and_trailing_backslash() {
        assert!(m(&[r"C:\projects\app/"]).matches("C:/projects/app\\"));
        assert!(m(&["C:/projects/*"]).matches(r"C:\projects\a/b\"));
    }

    #[test]
    fn tilde_expands_to_home() {
        let matcher = m(&["~/work/*"]);
        assert!(matcher.matches(r"C:\Users\Test\work\api"));
        assert!(!matcher.matches(r"C:\Users\Other\work\api"));
    }

    #[test]
    fn star_matches_child_not_unrelated_sibling() {
        let matcher = m(&["C:/projects/*"]);
        assert!(matcher.matches(r"C:\projects\x"));
        assert!(matcher.matches(r"C:\projects\a\b"));
        assert!(!matcher.matches(r"C:\projectsX\y"));
        assert!(!matcher.matches(r"D:\projects\x"));
    }

    #[test]
    fn empty_cwd_and_bad_pattern_are_safe() {
        assert!(!m(&["*"]).matches(""));
        let matcher = m(&["[unclosed", "C:/ok/*"]);
        assert!(matcher.matches(r"C:\ok\x"));
    }

    fn compiled(rules: Vec<FocusRule>) -> Vec<CompiledRule> {
        rules.into_iter().map(CompiledRule::new).collect()
    }

    fn rule(name: &str, patterns: &[&str]) -> FocusRule {
        FocusRule {
            name: name.into(),
            patterns: patterns.iter().map(|s| (*s).to_string()).collect(),
            ..FocusRule::default()
        }
    }

    #[test]
    fn first_rule_wins() {
        let rules = compiled(vec![
            rule("a", &["C:/projects/*"]),
            rule("b", &["C:/projects/special/*"]),
        ]);
        let hit = match_rule(r"C:\projects\special\x", &rules).expect("a rule matches");
        assert_eq!(hit.name, "a");
        assert!(match_rule(r"E:\nope", &rules).is_none());
        assert!(match_rule("", &rules).is_none());
    }

    #[test]
    fn trailing_backslash_pattern_hides_children() {
        let matcher = m(&[r"C:\Projects\Secret\"]);
        assert!(matcher.matches(r"C:\projects\secret\x"));
        assert!(matcher.matches(r"C:\projects\secret\"));
    }

    #[test]
    fn bare_folder_pattern_hides_children() {
        let matcher = m(&[r"C:\Projects\Secret"]);
        assert!(matcher.matches(r"C:\Projects\Secret\a\b"));
        assert!(matcher.matches(r"C:\Projects\Secret\"));
        assert!(!matcher.matches(r"C:\Projects\SecretOther\a"));
    }

    #[test]
    fn bad_pattern_rule_is_skipped_by_match_rule() {
        let rules = compiled(vec![rule("bad", &["[unclosed"]), rule("ok", &["C:/ok/*"])]);
        assert_eq!(
            match_rule(r"C:\ok\x", &rules).expect("ok matches").name,
            "ok"
        );
        assert!(match_rule(r"C:\elsewhere", &rules).is_none());
    }

    #[test]
    fn drive_root_cwd_matches() {
        assert!(m(&["C:/*"]).matches(r"C:\"));
        assert!(m(&["C:/"]).matches(r"C:\projects\x"));
        assert!(m(&["C:/*"]).matches("C:"));
        assert!(!m(&["D:/*"]).matches(r"C:\"));
    }

    #[test]
    fn examples_focus_json_parses() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/focus.json");
        let mut store = FocusStore::new(path);
        let rules = store.rules();
        assert_eq!(rules.len(), 2);
        let first = &rules[0].rule;
        assert_eq!(first.name, "Company Work");
        assert_eq!(first.patterns, ["~/work/*", "D:/company/*"]);
        assert_eq!(first.buttons[0].label, "Docs");
        assert!(first.reset_timer_on_enter);
        assert_eq!(rules[1].rule.small_image, None);
    }

    #[test]
    fn focus_store_reloads_only_on_change() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("focus.json");
        let mut store = FocusStore::new(path.clone());
        assert_eq!(store.rules().len(), 0, "missing file gives no rules");

        fs::write(&path, b"\xEF\xBB\xBF{\"rules\":[{\"name\":\"x\"}]}").expect("write");
        assert_eq!(store.rules().len(), 1, "BOM accepted");
        let seen = store.seen;
        assert_eq!(store.rules().len(), 1);
        assert_eq!(store.seen, seen);

        fs::write(&path, "{nope, longer than before").expect("write");
        assert_eq!(store.rules().len(), 1, "bad JSON keeps last good rules");
        assert_eq!(store.rules().len(), 1);
        assert!(store.bad.is_some());
        assert_eq!(
            fs::read_to_string(&path).expect("read"),
            "{nope, longer than before"
        );

        fs::write(&path, "{\"rules\":[{\"name\":\"a\"},{\"name\":\"b\"}]}").expect("write");
        assert_eq!(store.rules().len(), 2);
        assert!(store.bad.is_none());

        fs::remove_file(&path).expect("remove");
        assert_eq!(store.rules().len(), 0);
    }
}
