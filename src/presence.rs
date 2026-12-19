//! Builds the Discord card from status, settings and focus rule, applying privacy last.

use crate::focus::FocusRule;
use crate::settings::{FolderMode, Settings};
use crate::status::Status;

const MAX_FIELD_CHARS: usize = 128;
const MAX_LABEL_CHARS: usize = 32;
const MAX_PATH_CHARS: usize = 40;
const MAX_BUTTONS: usize = 2;
const DEFAULT_BUTTON: (&str, &str) = ("Warp", "https://warp.dev");

/// Shell label to small-image asset key, matching the Python version.
const SMALL_IMAGES: [(&str, &str); 5] = [
    ("powershell", "powershell"),
    ("pwsh", "powershell"),
    ("bash", "bash"),
    ("zsh", "zsh"),
    ("fish", "fish"),
];

/// What Discord shows, ready to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    pub details: String,
    pub state: String,
    pub large_image: String,
    pub large_text: String,
    /// `(image key, hover text)`.
    pub small_image: Option<(String, String)>,
    /// `(label, url)`, at most two.
    pub buttons: Vec<(String, String)>,
    /// Unix seconds the elapsed timer counts from.
    pub start: Option<i64>,
}

/// Whether the working directory matched one of the user's hidden folders.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Privacy {
    Visible,
    HiddenFolder,
}

/// When a changed timer key restarts the elapsed timer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerReset {
    /// Restart whenever the key changes.
    OnChange,
    /// Keep counting across key changes.
    Never,
}

/// Remembers the timer key and start time between ticks.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Timer {
    key: Option<String>,
    start: Option<i64>,
}

impl Timer {
    /// Returns the timer start, restarting it per `reset` when `key` changed.
    pub fn start_for(&mut self, key: &str, reset: TimerReset, now: i64) -> i64 {
        let changed = self.key.as_deref() != Some(key);
        if changed {
            self.key = Some(key.to_owned());
        }
        match self.start {
            Some(start) if !(changed && reset == TimerReset::OnChange) => start,
            _ => {
                self.start = Some(now);
                now
            }
        }
    }
}

/// Everything about the current moment that the card depends on.
#[derive(Debug, Clone, Copy)]
pub struct CardInput<'a> {
    pub status: &'a Status,
    /// Shell found by walking Warp's child processes, used when the status has none.
    pub detected_shell: &'a str,
    pub branch: &'a str,
    pub rule: Option<&'a FocusRule>,
    pub privacy: Privacy,
    pub home: &'a str,
}

/// Replaces the home prefix with `~` and keeps long paths to 40 characters.
pub fn shorten_path(path: &str, home: &str) -> String {
    let mut out = path.to_owned();
    if !home.is_empty()
        && let Some(prefix) = path.get(..home.len())
        && prefix.eq_ignore_ascii_case(home)
        && path[home.len()..]
            .chars()
            .next()
            .is_none_or(|c| c == '\\' || c == '/')
    {
        out = format!("~{}", &path[home.len()..]);
    }
    truncate_front(&out, MAX_PATH_CHARS)
}

/// Keeps the last `max - 1` characters behind a leading ellipsis when `s` is too long.
fn truncate_front(s: &str, max: usize) -> String {
    let count = s.chars().count();
    if count <= max {
        return s.to_owned();
    }
    let tail: String = s.chars().skip(count - (max - 1)).collect();
    format!("…{tail}")
}

/// Cuts `s` to at most `max` characters without splitting one.
fn truncate_chars(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

/// The last path component, or the whole path for a drive root such as `C:\`.
fn folder_name(cwd: &str) -> String {
    let trimmed = cwd.trim_end_matches(['\\', '/']);
    match trimmed.rsplit(['\\', '/']).next() {
        Some(name) if !name.is_empty() && !name.ends_with(':') => name.to_owned(),
        _ => cwd.to_owned(),
    }
}

/// Small-image asset key for a shell label; only these shells have artwork.
fn small_image_for(shell: &str) -> Option<&'static str> {
    SMALL_IMAGES
        .iter()
        .find(|(name, _)| *name == shell)
        .map(|(_, asset)| *asset)
}

/// Decides what the card says; privacy is applied after any focus rule.
pub fn build_card(input: &CardInput<'_>, s: &Settings, timer: &mut Timer, now: i64) -> Card {
    let cwd = input.status.cwd.as_str();
    let hidden_folder = input.privacy == Privacy::HiddenFolder;
    // The branch name often reveals the project, so it goes wherever the folder does.
    let folder_hidden = hidden_folder || s.folder == FolderMode::Hidden;
    let cwd_hidden = folder_hidden || s.folder == FolderMode::Name;
    let branch_hidden = folder_hidden || !s.show_branch;
    let branch = if branch_hidden { "" } else { input.branch };

    let shell = if input.status.shell.is_empty() {
        input.detected_shell
    } else {
        input.status.shell.as_str()
    }
    .to_lowercase();
    let shell_upper = if s.show_shell {
        shell.to_uppercase()
    } else {
        String::new()
    };

    let folder = if cwd.is_empty() || folder_hidden {
        None
    } else if s.folder == FolderMode::Name {
        Some(folder_name(cwd))
    } else {
        Some(shorten_path(cwd, input.home))
    };

    let mut parts = Vec::new();
    if s.show_shell && !shell.is_empty() {
        parts.push(format!("Using {shell_upper}"));
    }
    parts.push("On Warp".to_owned());
    parts.extend(folder.clone());
    if !branch.is_empty() {
        parts.push(format!("git:{branch}"));
    }
    if hidden_folder && !s.hidden_text.is_empty() {
        parts.push(s.hidden_text.clone());
    }
    let mut details = "command line".to_owned();
    let mut state = parts.join(" • ");

    let mut card = Card {
        details: String::new(),
        state: String::new(),
        large_image: "warp".to_owned(),
        large_text: "Warp Terminal".to_owned(),
        small_image: if s.show_shell {
            small_image_for(&shell).map(|img| (img.to_owned(), shell_upper.clone()))
        } else {
            None
        },
        buttons: Vec::new(),
        start: None,
    };
    let mut rule_buttons: &[crate::focus::FocusButton] = &[];

    // In a hidden folder the rule's texts, images and buttons may name the project, so none
    // of them is used; the rule still drives the timer below.
    if let Some(rule) = input.rule.filter(|_| !hidden_folder) {
        let vars = Vars {
            cwd: (!cwd_hidden).then_some(cwd),
            cwd_short: folder.as_deref().filter(|_| !folder_hidden),
            branch: (!branch_hidden).then_some(branch),
            shell: s.show_shell.then_some(shell_upper.as_str()),
        };
        if let Some(text) = rule.details.as_deref().and_then(|t| vars.render(t)) {
            details = text;
        }
        if let Some(text) = rule.state.as_deref().and_then(|t| vars.render(t)) {
            state = text;
        }
        if let Some(v) = non_empty(rule.large_image.as_deref()) {
            v.clone_into(&mut card.large_image);
        }
        if let Some(v) = non_empty(rule.large_text.as_deref()) {
            card.large_text = truncate_chars(v, MAX_FIELD_CHARS);
        }
        if let Some(img) = non_empty(rule.small_image.as_deref()) {
            let text = truncate_chars(
                non_empty(rule.small_text.as_deref()).unwrap_or(&shell_upper),
                MAX_FIELD_CHARS,
            );
            card.small_image = Some((img.to_owned(), text));
        }
        // A rule's button URL may point at the project, so a hidden folder mode never uses it.
        if !folder_hidden {
            rule_buttons = &rule.buttons;
        }
    }

    if s.show_button {
        card.buttons = buttons_for(rule_buttons);
    }
    // Always tick the timer so re-enabling it later doesn't show a stale start.
    let start = start_time(input, timer, now);
    card.start = s.show_timer.then_some(start);
    card.details = truncate_chars(&details, MAX_FIELD_CHARS);
    card.state = truncate_chars(&state, MAX_FIELD_CHARS);
    card
}

/// Rule buttons (max two, labels capped), or the default Warp button.
fn buttons_for(rule_buttons: &[crate::focus::FocusButton]) -> Vec<(String, String)> {
    if rule_buttons.is_empty() {
        return vec![(DEFAULT_BUTTON.0.to_owned(), DEFAULT_BUTTON.1.to_owned())];
    }
    rule_buttons
        .iter()
        .take(MAX_BUTTONS)
        .map(|b| (truncate_chars(&b.label, MAX_LABEL_CHARS), b.url.clone()))
        .collect()
}

/// Updates the timer for this tick; the key uses the real cwd and branch, never shown.
fn start_time(input: &CardInput<'_>, timer: &mut Timer, now: i64) -> i64 {
    let cwd = &input.status.cwd;
    let (key, reset) = match input.rule {
        Some(rule) => (
            format!("FOCUS:{}|{cwd}|{}", rule.name, input.branch),
            if rule.reset_timer_on_enter {
                TimerReset::OnChange
            } else {
                TimerReset::Never
            },
        ),
        None => (
            format!("NORMAL|{cwd}|{}", input.branch),
            TimerReset::OnChange,
        ),
    };
    timer.start_for(&key, reset, now)
}

fn non_empty(v: Option<&str>) -> Option<&str> {
    v.filter(|s| !s.is_empty())
}

/// Template variables; `None` means the value is hidden from the card.
#[derive(Debug)]
struct Vars<'a> {
    cwd: Option<&'a str>,
    cwd_short: Option<&'a str>,
    branch: Option<&'a str>,
    shell: Option<&'a str>,
}

impl Vars<'_> {
    /// Fills in the template, or returns `None` if it names a hidden variable.
    fn render(&self, template: &str) -> Option<String> {
        let mut out = template.to_owned();
        for (name, value) in [
            ("{cwd_short}", self.cwd_short),
            ("{cwd}", self.cwd),
            ("{branch}", self.branch),
            ("{shell}", self.shell),
        ] {
            if out.contains(name) {
                out = out.replace(name, value?);
            }
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::focus::FocusButton;

    const HOME: &str = r"C:\Users\me";

    fn status(cwd: &str, shell: &str) -> Status {
        Status {
            cwd: cwd.to_owned(),
            shell: shell.to_owned(),
        }
    }

    fn card(
        st: &Status,
        branch: &str,
        rule: Option<&FocusRule>,
        privacy: Privacy,
        s: &Settings,
    ) -> Card {
        let input = CardInput {
            status: st,
            detected_shell: "",
            branch,
            rule,
            privacy,
            home: HOME,
        };
        build_card(&input, s, &mut Timer::default(), 1000)
    }

    fn rule_with_state(state: &str) -> FocusRule {
        FocusRule {
            name: "r".to_owned(),
            state: Some(state.to_owned()),
            ..FocusRule::default()
        }
    }

    #[test]
    fn default_card_matches_python_output() {
        let st = status(r"C:\projects", "PowerShell");
        let c = card(&st, "main", None, Privacy::Visible, &Settings::default());
        assert_eq!(c.details, "command line");
        assert_eq!(
            c.state,
            "Using POWERSHELL • On Warp • C:\\projects • git:main"
        );
        assert_eq!(c.large_image, "warp");
        assert_eq!(c.large_text, "Warp Terminal");
        assert_eq!(
            c.small_image,
            Some(("powershell".to_owned(), "POWERSHELL".to_owned()))
        );
        assert_eq!(
            c.buttons,
            vec![("Warp".to_owned(), "https://warp.dev".to_owned())]
        );
        assert_eq!(c.start, Some(1000));
    }

    #[test]
    fn detected_shell_used_when_status_has_none_and_unmapped_shell_has_no_image() {
        let st = status(r"C:\p", "");
        let input = CardInput {
            status: &st,
            detected_shell: "cmd",
            branch: "",
            rule: None,
            privacy: Privacy::Visible,
            home: HOME,
        };
        let c = build_card(&input, &Settings::default(), &mut Timer::default(), 0);
        assert_eq!(c.state, "Using CMD • On Warp • C:\\p");
        assert_eq!(c.small_image, None);
    }

    #[test]
    fn folder_name_mode_shows_last_component() {
        let s = Settings {
            folder: FolderMode::Name,
            ..Settings::default()
        };
        let st = status(r"C:\projects\secret-app", "pwsh");
        let c = card(&st, "main", None, Privacy::Visible, &s);
        assert_eq!(c.state, "Using PWSH • On Warp • secret-app • git:main");
        let root = card(&status(r"C:\", "pwsh"), "", None, Privacy::Visible, &s);
        assert_eq!(root.state, "Using PWSH • On Warp • C:\\");
    }

    #[test]
    fn hidden_folder_shows_hidden_text_and_no_branch() {
        let st = status(r"C:\clients\acme", "pwsh");
        let c = card(
            &st,
            "main",
            None,
            Privacy::HiddenFolder,
            &Settings::default(),
        );
        assert_eq!(
            c.state,
            "Using PWSH • On Warp • Working on something private"
        );
        assert!(!c.state.contains("acme") && !c.state.contains("main"));
    }

    #[test]
    fn rule_template_with_hidden_var_falls_back() {
        let st = status(r"C:\clients\acme", "pwsh");
        let mut rule = rule_with_state("{cwd_short} on {branch}");
        rule.buttons = vec![FocusButton {
            label: "Repo".to_owned(),
            url: "https://example.com/acme".to_owned(),
        }];
        let c = card(
            &st,
            "main",
            Some(&rule),
            Privacy::HiddenFolder,
            &Settings::default(),
        );
        assert!(!c.state.contains("acme") && !c.state.contains("main"));
        assert!(c.state.contains("Working on something private"));
        assert_eq!(c.buttons[0].1, "https://warp.dev");

        // Global Hidden folder mode: the template names a hidden variable and falls back.
        let hidden_mode = Settings {
            folder: FolderMode::Hidden,
            ..Settings::default()
        };
        let c = card(&st, "main", Some(&rule), Privacy::Visible, &hidden_mode);
        assert_eq!(c.state, "Using PWSH • On Warp");

        // Visible folder with branch hidden: only the branch template falls back.
        let s = Settings {
            show_branch: false,
            ..Settings::default()
        };
        let c = card(&st, "main", Some(&rule), Privacy::Visible, &s);
        assert_eq!(c.state, "Using PWSH • On Warp • C:\\clients\\acme");
        let ok = rule_with_state("in {cwd_short}");
        let c = card(&st, "main", Some(&ok), Privacy::Visible, &s);
        assert_eq!(c.state, "in C:\\clients\\acme");
        assert_eq!(c.buttons[0].0, "Warp");
    }

    #[test]
    fn folder_mode_hidden_hides_folder_branch_and_rule_buttons() {
        let s = Settings {
            folder: FolderMode::Hidden,
            ..Settings::default()
        };
        let mut rule = rule_with_state("x");
        rule.buttons = vec![FocusButton {
            label: "Repo".to_owned(),
            url: "https://example.com/acme".to_owned(),
        }];
        let c = card(
            &status(r"C:\clients\acme", "pwsh"),
            "main",
            Some(&rule),
            Privacy::Visible,
            &s,
        );
        assert_eq!(c.buttons[0].1, "https://warp.dev");
        let c = card(
            &status(r"C:\clients\acme", "pwsh"),
            "main",
            None,
            Privacy::Visible,
            &s,
        );
        assert_eq!(c.state, "Using PWSH • On Warp");
    }

    #[test]
    fn empty_hidden_text_leaves_no_trailing_separator() {
        let s = Settings {
            hidden_text: String::new(),
            ..Settings::default()
        };
        let st = status(r"C:\x", "pwsh");
        let c = card(&st, "main", None, Privacy::HiddenFolder, &s);
        assert_eq!(c.state, "Using PWSH • On Warp");
        let rule = rule_with_state("static");
        let c = card(&st, "main", Some(&rule), Privacy::HiddenFolder, &s);
        assert_eq!(c.state, "Using PWSH • On Warp");
    }

    #[test]
    fn hidden_folder_ignores_all_rule_fields() {
        let rule = FocusRule {
            name: "acme".to_owned(),
            details: Some("Acme details".to_owned()),
            state: Some("Acme state".to_owned()),
            large_image: Some("acme_large".to_owned()),
            large_text: Some("Acme large text".to_owned()),
            small_image: Some("acme_small".to_owned()),
            small_text: Some("Acme small text".to_owned()),
            buttons: vec![FocusButton {
                label: "Acme repo".to_owned(),
                url: "https://example.com/acme".to_owned(),
            }],
            reset_timer_on_enter: true,
            ..FocusRule::default()
        };
        let st = status(r"C:\clients\acme", "pwsh");
        let with_rule = card(
            &st,
            "main",
            Some(&rule),
            Privacy::HiddenFolder,
            &Settings::default(),
        );
        let without = card(
            &st,
            "main",
            None,
            Privacy::HiddenFolder,
            &Settings::default(),
        );
        assert_eq!(with_rule, without);
        let shown = format!("{with_rule:?}").to_lowercase();
        assert!(!shown.contains("acme"), "{shown}");

        // The rule still drives the timer: entering it restarts the clock.
        let mut timer = Timer::default();
        let input = |rule| CardInput {
            status: &st,
            detected_shell: "",
            branch: "main",
            rule,
            privacy: Privacy::HiddenFolder,
            home: HOME,
        };
        let s = Settings::default();
        assert_eq!(build_card(&input(None), &s, &mut timer, 10).start, Some(10));
        assert_eq!(
            build_card(&input(Some(&rule)), &s, &mut timer, 20).start,
            Some(20)
        );
    }

    #[test]
    fn rule_image_texts_capped_at_128_chars() {
        let mut rule = rule_with_state("x");
        rule.large_text = Some("é".repeat(200));
        rule.small_image = Some("img".to_owned());
        rule.small_text = Some("é".repeat(200));
        let c = card(
            &status(r"C:\p", "pwsh"),
            "",
            Some(&rule),
            Privacy::Visible,
            &Settings::default(),
        );
        assert_eq!(c.large_text.chars().count(), 128);
        assert_eq!(c.small_image.expect("small image").1.chars().count(), 128);
    }

    #[test]
    fn toggles_remove_shell_timer_button() {
        let s = Settings {
            show_shell: false,
            show_timer: false,
            show_button: false,
            ..Settings::default()
        };
        let c = card(&status(r"C:\p", "pwsh"), "", None, Privacy::Visible, &s);
        assert_eq!(c.state, "On Warp • C:\\p");
        assert_eq!(c.small_image, None);
        assert_eq!(c.start, None);
        assert_eq!(c.buttons.len(), 0);
    }

    #[test]
    fn long_state_truncated_to_128_chars_on_char_boundary() {
        let rule = rule_with_state(&"é•".repeat(100));
        let c = card(
            &status(r"C:\p", "pwsh"),
            "",
            Some(&rule),
            Privacy::Visible,
            &Settings::default(),
        );
        assert_eq!(c.state.chars().count(), 128);
        let mut long = rule_with_state("x");
        long.buttons = vec![FocusButton {
            label: "L".repeat(40),
            url: "https://a.b".to_owned(),
        }];
        let c = card(
            &status(r"C:\p", "pwsh"),
            "",
            Some(&long),
            Privacy::Visible,
            &Settings::default(),
        );
        assert_eq!(c.buttons[0].0.chars().count(), 32);
    }

    #[test]
    fn timer_resets_on_folder_change_unless_focus_rule() {
        let mut t = Timer::default();
        assert_eq!(t.start_for("NORMAL|a|", TimerReset::OnChange, 10), 10);
        assert_eq!(t.start_for("NORMAL|a|", TimerReset::OnChange, 20), 10);
        assert_eq!(t.start_for("NORMAL|b|", TimerReset::OnChange, 30), 30);
        assert_eq!(t.start_for("FOCUS:r|b|", TimerReset::Never, 40), 30);
        assert_eq!(t.start_for("FOCUS:r|c|", TimerReset::OnChange, 50), 50);
    }

    #[test]
    fn shorten_path_replaces_home_and_truncates() {
        assert_eq!(shorten_path(r"c:\users\ME\code", HOME), r"~\code");
        assert_eq!(
            shorten_path(r"C:\Users\mer\code", HOME),
            r"C:\Users\mer\code"
        );
        let long = format!(r"D:\{}", "a".repeat(60));
        let out = shorten_path(&long, HOME);
        assert_eq!(out.chars().count(), 40);
        assert!(out.starts_with('…'));
    }
}
