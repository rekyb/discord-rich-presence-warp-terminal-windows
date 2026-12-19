//! Focus rules from `focus.json` and folder-pattern matching.
use std::{fs, io, path::Path};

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

/// Reads the rules from `path`; a missing or bad file yields no rules.
pub fn load_rules(path: &Path) -> Vec<FocusRule> {
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Vec::new(),
        Err(e) => {
            log::info!("[!] Cannot read focus config {}: {e}", path.display());
            return Vec::new();
        }
    };
    let text = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    match serde_json::from_slice::<FocusFile>(text) {
        Ok(file) => file.rules,
        Err(e) => {
            log::info!("[!] Bad focus config {}: {e}", path.display());
            Vec::new()
        }
    }
}

/// Matching needs one slash style and no trailing slash.
fn normalize(path: &str) -> String {
    path.replace('\\', "/").trim_end_matches('/').to_string()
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

    /// Whether `cwd` matches any pattern; an empty `cwd` never does.
    pub fn matches(&self, cwd: &str) -> bool {
        !cwd.is_empty() && self.set.is_match(normalize(cwd))
    }
}

/// Returns the first rule with a pattern matching `cwd`.
pub fn match_rule<'a>(cwd: &str, rules: &'a [FocusRule]) -> Option<&'a FocusRule> {
    if cwd.is_empty() {
        return None;
    }
    rules
        .iter()
        .find(|rule| PathMatcher::new(&rule.patterns).matches(cwd))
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

    #[test]
    fn first_rule_wins() {
        let rules = vec![
            FocusRule {
                name: "a".into(),
                patterns: vec!["C:/projects/*".into()],
                ..FocusRule::default()
            },
            FocusRule {
                name: "b".into(),
                patterns: vec!["C:/projects/special/*".into()],
                ..FocusRule::default()
            },
        ];
        let hit = match_rule(r"C:\projects\special\x", &rules).expect("a rule matches");
        assert_eq!(hit.name, "a");
        assert!(match_rule(r"E:\nope", &rules).is_none());
        assert!(match_rule("", &rules).is_none());
    }

    #[test]
    fn examples_focus_json_parses() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/focus.json");
        let rules = load_rules(&path);
        assert_eq!(rules.len(), 2);
        assert_eq!(rules[0].name, "Company Work");
        assert_eq!(rules[0].patterns, ["~/work/*", "D:/company/*"]);
        assert_eq!(rules[0].buttons[0].label, "Docs");
        assert!(rules[0].reset_timer_on_enter);
        assert_eq!(rules[1].small_image, None);
    }

    #[test]
    fn load_rules_tolerates_bom_missing_and_bad_json() {
        let dir = tempfile::tempdir().expect("tempdir");
        let good = dir.path().join("good.json");
        fs::write(&good, b"\xEF\xBB\xBF{\"rules\":[{\"name\":\"x\"}]}").expect("write");
        assert_eq!(load_rules(&good).len(), 1);
        assert_eq!(load_rules(&dir.path().join("missing.json")).len(), 0);
        let bad = dir.path().join("bad.json");
        fs::write(&bad, "{nope").expect("write");
        assert_eq!(load_rules(&bad).len(), 0);
    }
}
