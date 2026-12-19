//! The presence loop: scan, build the card, and keep Discord in sync with it.

use std::{
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use discord_rich_presence::{
    DiscordIpc, DiscordIpcClient,
    activity::{Activity, Assets, Button, Timestamps},
};

use crate::{
    focus::{FocusStore, PathMatcher, match_rule},
    git, paths,
    presence::{Card, CardInput, Privacy, Timer, build_card},
    procs::{self, Scan},
    settings::{Settings, SettingsStore},
    status::StatusReader,
};

const CHECK_EVERY: Duration = Duration::from_secs(5);
const SLEEP_SLICE: Duration = Duration::from_millis(250);

/// What the loop was told last, so unchanged cards are not resent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Last {
    Nothing,
    Sent(Card),
    Cleared,
}

/// The one thing to do on this tick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Wait,
    Connect,
    Send(Card),
    Clear,
    Disconnect,
}

/// How the loop runs.
#[derive(Debug, Clone)]
pub struct RunOptions {
    pub client_id: String,
    pub dry_run: bool,
    pub once: bool,
    /// Set to true to stop the loop; the card is cleared on the way out.
    pub stop: Arc<AtomicBool>,
}

/// Decides this tick's action from the scan, settings, card and connection state.
pub fn next_action(
    scan: &Scan,
    enabled: bool,
    card: Option<&Card>,
    connected: bool,
    last: &Last,
) -> Action {
    if !scan.discord_up {
        return if connected {
            Action::Disconnect
        } else {
            Action::Wait
        };
    }
    if !connected {
        return Action::Connect;
    }
    if !scan.warp_up || !enabled {
        return if *last == Last::Cleared {
            Action::Wait
        } else {
            Action::Clear
        };
    }
    match card {
        Some(c) if *last != Last::Sent(c.clone()) => Action::Send(c.clone()),
        _ => Action::Wait,
    }
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// Sleeps up to `CHECK_EVERY` in short slices; returns true if asked to stop.
fn sleep_or_stop(stop: &AtomicBool) -> bool {
    let mut waited = Duration::ZERO;
    while waited < CHECK_EVERY {
        if stop.load(Ordering::Relaxed) {
            return true;
        }
        thread::sleep(SLEEP_SLICE);
        waited += SLEEP_SLICE;
    }
    stop.load(Ordering::Relaxed)
}

fn to_activity(card: &Card) -> Activity<'_> {
    let mut assets = Assets::new()
        .large_image(card.large_image.as_str())
        .large_text(card.large_text.as_str());
    if let Some((image, text)) = &card.small_image {
        assets = assets.small_image(image.as_str()).small_text(text.as_str());
    }
    let mut activity = Activity::new()
        .details(card.details.as_str())
        .state(card.state.as_str())
        .assets(assets);
    if let Some(start) = card.start {
        activity = activity.timestamps(Timestamps::new().start(start));
    }
    if !card.buttons.is_empty() {
        let buttons = card
            .buttons
            .iter()
            .map(|(label, url)| Button::new(label.as_str(), url.as_str()))
            .collect();
        activity = activity.buttons(buttons);
    }
    activity
}

/// Everything the loop carries between ticks.
struct Daemon {
    opts: RunOptions,
    shared: Arc<Mutex<Settings>>,
    settings_store: SettingsStore,
    status: StatusReader,
    focus: FocusStore,
    timer: Timer,
    warp_names: std::collections::HashSet<String>,
    home: String,
    hidden: (Vec<String>, PathMatcher),
    client: Option<DiscordIpcClient>,
    last: Last,
    last_connect_error: Option<String>,
}

impl Daemon {
    fn new(opts: RunOptions, shared: Arc<Mutex<Settings>>) -> Self {
        Self {
            opts,
            shared,
            settings_store: SettingsStore::new(paths::settings_file()),
            status: StatusReader::new(paths::status_file()),
            focus: FocusStore::new(paths::focus_file()),
            timer: Timer::default(),
            warp_names: procs::warp_names_from_env(),
            home: std::env::var("USERPROFILE").unwrap_or_default(),
            hidden: (Vec::new(), PathMatcher::new(&[])),
            client: None,
            last: Last::Nothing,
            last_connect_error: None,
        }
    }

    /// Picks up settings-file edits, publishes them to the tray, and returns a copy.
    fn refresh_settings(&mut self, notify: &impl Fn()) -> Settings {
        let changed = self.settings_store.load_if_changed();
        let mut guard = self.shared.lock().expect("settings lock poisoned");
        if let Some(s) = changed {
            *guard = s;
            drop(guard);
            notify();
            return self.shared.lock().expect("settings lock poisoned").clone();
        }
        guard.clone()
    }

    fn privacy(&mut self, settings: &Settings, cwd: &str) -> Privacy {
        if self.hidden.0 != settings.hidden_folders {
            self.hidden = (
                settings.hidden_folders.clone(),
                PathMatcher::new(&settings.hidden_folders),
            );
        }
        if !cwd.is_empty() && self.hidden.1.matches(cwd) {
            Privacy::HiddenFolder
        } else {
            Privacy::Visible
        }
    }

    fn build(&mut self, scan: &Scan, settings: &Settings) -> Card {
        let status = self.status.read();
        let branch = git::git_branch(Path::new(&status.cwd));
        let privacy = self.privacy(settings, &status.cwd);
        let rules = self.focus.rules();
        let rule = match_rule(&status.cwd, rules);
        let input = CardInput {
            status: &status,
            detected_shell: &scan.shell,
            branch: &branch,
            rule,
            privacy,
            home: &self.home,
        };
        build_card(&input, settings, &mut self.timer, unix_now())
    }

    fn drop_client(&mut self) {
        if let Some(mut c) = self.client.take() {
            let _ = c.close();
        }
        self.last = Last::Nothing;
    }

    fn connect(&mut self) {
        let mut client = DiscordIpcClient::new(&self.opts.client_id);
        match client.connect() {
            Ok(()) => {
                log::info!("[+] Connected to Discord RPC");
                self.last_connect_error = None;
                self.client = Some(client);
            }
            Err(e) => {
                let msg = e.to_string();
                if self.last_connect_error.as_deref() != Some(msg.as_str()) {
                    log::info!("[!] Connect failed: {msg}");
                    self.last_connect_error = Some(msg);
                }
            }
        }
    }

    fn apply(&mut self, action: Action, enabled: bool) {
        match action {
            Action::Wait => {}
            Action::Connect => self.connect(),
            Action::Disconnect => {
                log::info!("[!] Discord closed, disconnecting RPC");
                self.drop_client();
            }
            Action::Send(card) => {
                let Some(client) = self.client.as_mut() else {
                    return;
                };
                match client.set_activity(to_activity(&card)) {
                    Ok(()) => {
                        log::info!("[*] Updated: {} | {}", card.details, card.state);
                        self.last = Last::Sent(card);
                    }
                    Err(e) => self.fail(&e),
                }
            }
            Action::Clear => {
                let Some(client) = self.client.as_mut() else {
                    return;
                };
                match client.clear_activity() {
                    Ok(()) => {
                        let why = if enabled {
                            "Warp not running"
                        } else {
                            "paused"
                        };
                        log::info!("[*] Cleared presence ({why})");
                        self.last = Last::Cleared;
                    }
                    Err(e) => self.fail(&e),
                }
            }
        }
    }

    fn fail(&mut self, e: &impl std::fmt::Display) {
        log::info!("[!] Error: {e}");
        self.drop_client();
    }

    fn tick(&mut self, notify: &impl Fn()) {
        let settings = self.refresh_settings(notify);
        let Some(scan) = procs::scan(&self.warp_names) else {
            return;
        };

        if self.opts.dry_run {
            let card = scan.warp_up.then(|| self.build(&scan, &settings));
            log::info!(
                "[dry-run] discord={} warp={} -> {card:?}",
                scan.discord_up,
                scan.warp_up
            );
            return;
        }

        // Only build when it can be sent; building advances the elapsed timer.
        let card = (scan.discord_up && scan.warp_up && settings.enabled && self.client.is_some())
            .then(|| self.build(&scan, &settings));
        let action = next_action(
            &scan,
            settings.enabled,
            card.as_ref(),
            self.client.is_some(),
            &self.last,
        );
        self.apply(action, settings.enabled);
    }

    /// Clears the card on the way out so Quit does not leave a stale presence.
    fn shutdown(&mut self) {
        if let (Some(client), Last::Sent(_)) = (self.client.as_mut(), &self.last) {
            let _ = client.clear_activity();
        }
        self.drop_client();
    }
}

/// Runs the presence loop until stopped (or after one pass with `once`).
///
/// # Errors
/// Currently never fails; the result leaves room for startup errors.
#[expect(
    clippy::unnecessary_wraps,
    reason = "the public signature is fixed for the tray task"
)]
pub fn run(
    opts: RunOptions,
    shared: Arc<Mutex<Settings>>,
    notify: impl Fn(),
) -> anyhow::Result<()> {
    let once = opts.once;
    let stop = Arc::clone(&opts.stop);
    let mut daemon = Daemon::new(opts, shared);
    loop {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        daemon.tick(&notify);
        if once || sleep_or_stop(&stop) {
            break;
        }
    }
    daemon.shutdown();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(state: &str) -> Card {
        Card {
            details: "command line".to_owned(),
            state: state.to_owned(),
            large_image: "warp".to_owned(),
            large_text: "Warp Terminal".to_owned(),
            small_image: None,
            buttons: Vec::new(),
            start: Some(1),
        }
    }

    fn up() -> Scan {
        Scan {
            discord_up: true,
            warp_up: true,
            shell: String::new(),
        }
    }

    #[test]
    fn paused_clears_once() {
        let c = card("a");
        let first = next_action(&up(), false, Some(&c), true, &Last::Sent(c.clone()));
        assert_eq!(first, Action::Clear);
        let second = next_action(&up(), false, Some(&c), true, &Last::Cleared);
        assert_eq!(second, Action::Wait);
    }

    #[test]
    fn unchanged_card_is_not_resent() {
        let c = card("a");
        let same = next_action(&up(), true, Some(&c), true, &Last::Sent(c.clone()));
        assert_eq!(same, Action::Wait);
        let other = card("b");
        let changed = next_action(&up(), true, Some(&other), true, &Last::Sent(c));
        assert_eq!(changed, Action::Send(other));
    }

    #[test]
    fn after_disconnect_card_is_resent() {
        let c = card("a");
        // Discord went away while connected: drop the connection...
        let gone = Scan {
            discord_up: false,
            ..up()
        };
        assert_eq!(
            next_action(&gone, true, Some(&c), true, &Last::Sent(c.clone())),
            Action::Disconnect
        );
        // ...then reconnect once it is back, and the reset `last` forces a resend.
        assert_eq!(
            next_action(&up(), true, Some(&c), false, &Last::Nothing),
            Action::Connect
        );
        assert_eq!(
            next_action(&up(), true, Some(&c), true, &Last::Nothing),
            Action::Send(c)
        );
        assert_eq!(
            next_action(&gone, true, None, false, &Last::Nothing),
            Action::Wait
        );
    }
}
