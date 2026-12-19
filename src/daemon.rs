//! The presence loop: scan, build the card, and keep Discord in sync with it.

use std::{
    path::Path,
    sync::{
        Arc, Mutex, PoisonError,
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
/// Seconds after which an unchanged card is sent again, in case Discord reloaded unseen.
const RESEND_EVERY: i64 = 60;

/// What the loop was told last, so unchanged cards are not resent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Last {
    Nothing,
    /// The card and the Unix second it was sent.
    Sent(Card, i64),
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

/// Decides this tick's action from the scan, settings, card, connection state and clock.
pub fn next_action(
    scan: &Scan,
    enabled: bool,
    card: Option<&Card>,
    connected: bool,
    last: &Last,
    now: i64,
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
        // Clear only what this connection actually showed.
        return if matches!(last, Last::Sent(..)) {
            Action::Clear
        } else {
            Action::Wait
        };
    }
    match (card, last) {
        (Some(c), Last::Sent(sent, at)) if c == sent && now - at < RESEND_EVERY => Action::Wait,
        (Some(c), _) => Action::Send(c.clone()),
        (None, _) => Action::Wait,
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

/// The Discord connection, abstracted so the tick logic can be tested.
trait Rpc {
    fn connect(&mut self) -> Result<(), String>;
    fn send(&mut self, card: &Card) -> Result<(), String>;
    fn clear(&mut self) -> Result<(), String>;
    fn close(&mut self);
}

/// The real Discord IPC client.
struct Ipc(DiscordIpcClient);

impl Rpc for Ipc {
    fn connect(&mut self) -> Result<(), String> {
        self.0.connect().map_err(|e| e.to_string())
    }
    fn send(&mut self, card: &Card) -> Result<(), String> {
        self.0
            .set_activity(to_activity(card))
            .map_err(|e| e.to_string())
    }
    fn clear(&mut self) -> Result<(), String> {
        self.0.clear_activity().map_err(|e| e.to_string())
    }
    fn close(&mut self) {
        let _ = self.0.close();
    }
}

/// Connection state plus what was last shown; drives one tick's Discord I/O.
struct Link<R: Rpc> {
    make: Box<dyn Fn() -> R>,
    client: Option<R>,
    last: Last,
    last_connect_error: Option<String>,
    /// Whether a card has been sent on the current connection.
    sent_on_connection: bool,
    /// Whether the wrong-Application-ID hint has been logged.
    id_hint_logged: bool,
}

impl<R: Rpc> Link<R> {
    fn new(make: Box<dyn Fn() -> R>) -> Self {
        Self {
            make,
            client: None,
            last: Last::Nothing,
            last_connect_error: None,
            sent_on_connection: false,
            id_hint_logged: false,
        }
    }

    fn drop_client(&mut self) {
        if let Some(mut c) = self.client.take() {
            c.close();
        }
        self.last = Last::Nothing;
    }

    fn fail(&mut self, e: &str) {
        log::info!("[!] Error: {e}");
        self.drop_client();
    }

    fn connect(&mut self) {
        let mut client = (self.make)();
        match client.connect() {
            Ok(()) => {
                log::info!("[+] Connected to Discord RPC");
                self.last_connect_error = None;
                self.sent_on_connection = false;
                self.client = Some(client);
            }
            Err(msg) => {
                if self.last_connect_error.as_deref() != Some(msg.as_str()) {
                    log::info!("[!] Connect failed: {msg}");
                    self.last_connect_error = Some(msg);
                }
            }
        }
    }

    /// Runs one tick's actions; a fresh connection sends its card in the same tick.
    fn sync(&mut self, scan: &Scan, enabled: bool, now: i64, build: &mut dyn FnMut() -> Card) {
        loop {
            let connected = self.client.is_some();
            let card = (scan.discord_up && scan.warp_up && enabled && connected).then(&mut *build);
            match next_action(scan, enabled, card.as_ref(), connected, &self.last, now) {
                Action::Connect => {
                    self.connect();
                    if self.client.is_none() {
                        return;
                    }
                }
                Action::Wait => return,
                Action::Disconnect => {
                    log::info!("[!] Discord closed, disconnecting RPC");
                    self.drop_client();
                    return;
                }
                Action::Send(card) => {
                    let Some(client) = self.client.as_mut() else {
                        return;
                    };
                    match client.send(&card) {
                        Ok(()) => {
                            // A periodic resend of the same card is not news.
                            if !matches!(&self.last, Last::Sent(sent, _) if *sent == card) {
                                log::info!("[*] Updated: {} | {}", card.details, card.state);
                            }
                            self.sent_on_connection = true;
                            self.last = Last::Sent(card, now);
                        }
                        Err(e) => {
                            let first_send = !self.sent_on_connection;
                            self.fail(&e);
                            if first_send && !self.id_hint_logged {
                                log::info!(
                                    "[!] Discord dropped the first update after connecting; \
                                     if this repeats, check the Application ID"
                                );
                                self.id_hint_logged = true;
                            }
                        }
                    }
                    return;
                }
                Action::Clear => {
                    let Some(client) = self.client.as_mut() else {
                        return;
                    };
                    match client.clear() {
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
                    return;
                }
            }
        }
    }

    fn shutdown(&mut self) {
        if let (Some(client), Last::Sent(..)) = (self.client.as_mut(), &self.last) {
            let _ = client.clear();
        }
        self.drop_client();
    }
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
    scan_failed: bool,
}

impl Daemon {
    fn new(opts: RunOptions, settings_store: SettingsStore, shared: Arc<Mutex<Settings>>) -> Self {
        Self {
            opts,
            shared,
            settings_store,
            status: StatusReader::new(paths::status_file()),
            focus: FocusStore::new(paths::focus_file()),
            timer: Timer::default(),
            warp_names: procs::warp_names_from_env(),
            home: std::env::var("USERPROFILE").unwrap_or_default(),
            hidden: (Vec::new(), PathMatcher::new(&[])),
            scan_failed: false,
        }
    }

    /// Picks up settings-file edits, publishes them to the tray, and returns a copy.
    fn refresh_settings(&mut self, notify: &impl Fn()) -> Settings {
        if self.settings_store.refresh() {
            *self.shared.lock().unwrap_or_else(PoisonError::into_inner) =
                self.settings_store.effective();
            // Also sent when only the file error changed, so the tray tooltip follows.
            notify();
        }
        self.shared
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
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

    fn tick(&mut self, link: &mut Link<Ipc>, notify: &impl Fn()) {
        let settings = self.refresh_settings(notify);
        let Some(scan) = procs::scan(&self.warp_names) else {
            if !self.scan_failed {
                log::info!("[!] Process scan failed, will retry");
                self.scan_failed = true;
            }
            return;
        };
        self.scan_failed = false;

        if self.opts.dry_run {
            if !settings.enabled {
                log::info!("[dry-run] paused");
                return;
            }
            let card = scan.warp_up.then(|| self.build(&scan, &settings));
            log::info!(
                "[dry-run] discord={} warp={} -> {card:?}",
                scan.discord_up,
                scan.warp_up
            );
            return;
        }

        // Built lazily: building advances the elapsed timer.
        link.sync(&scan, settings.enabled, unix_now(), &mut || {
            self.build(&scan, &settings)
        });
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
    settings_store: SettingsStore,
    shared: Arc<Mutex<Settings>>,
    notify: impl Fn(),
) -> anyhow::Result<()> {
    let once = opts.once;
    let stop = Arc::clone(&opts.stop);
    let client_id = opts.client_id.clone();
    let mut link = Link::new(Box::new(move || Ipc(DiscordIpcClient::new(&client_id))));
    let mut daemon = Daemon::new(opts, settings_store, shared);
    loop {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        daemon.tick(&mut link, &notify);
        if once || sleep_or_stop(&stop) {
            break;
        }
    }
    link.shutdown();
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
        let first = next_action(&up(), false, Some(&c), true, &Last::Sent(c.clone(), 0), 0);
        assert_eq!(first, Action::Clear);
        let second = next_action(&up(), false, Some(&c), true, &Last::Cleared, 0);
        assert_eq!(second, Action::Wait);
    }

    #[test]
    fn unchanged_card_is_not_resent() {
        let c = card("a");
        let same = next_action(&up(), true, Some(&c), true, &Last::Sent(c.clone(), 0), 0);
        assert_eq!(same, Action::Wait);
        let other = card("b");
        let changed = next_action(&up(), true, Some(&other), true, &Last::Sent(c, 0), 0);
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
            next_action(&gone, true, Some(&c), true, &Last::Sent(c.clone(), 0), 0),
            Action::Disconnect
        );
        // ...then reconnect once it is back, and the reset `last` forces a resend.
        assert_eq!(
            next_action(&up(), true, Some(&c), false, &Last::Nothing, 0),
            Action::Connect
        );
        assert_eq!(
            next_action(&up(), true, Some(&c), true, &Last::Nothing, 0),
            Action::Send(c)
        );
        assert_eq!(
            next_action(&gone, true, None, false, &Last::Nothing, 0),
            Action::Wait
        );
    }

    #[derive(Default)]
    struct Calls(std::rc::Rc<std::cell::RefCell<Vec<String>>>);

    struct Fake(std::rc::Rc<std::cell::RefCell<Vec<String>>>);

    impl Rpc for Fake {
        fn connect(&mut self) -> Result<(), String> {
            self.0.borrow_mut().push("connect".to_owned());
            Ok(())
        }
        fn send(&mut self, card: &Card) -> Result<(), String> {
            self.0.borrow_mut().push(format!("send {}", card.state));
            Ok(())
        }
        fn clear(&mut self) -> Result<(), String> {
            self.0.borrow_mut().push("clear".to_owned());
            Ok(())
        }
        fn close(&mut self) {
            self.0.borrow_mut().push("close".to_owned());
        }
    }

    fn link() -> (Link<Fake>, std::rc::Rc<std::cell::RefCell<Vec<String>>>) {
        let calls = Calls::default().0;
        let shared = std::rc::Rc::clone(&calls);
        (
            Link::new(Box::new(move || Fake(std::rc::Rc::clone(&shared)))),
            calls,
        )
    }

    #[test]
    fn connect_and_send_in_one_tick() {
        let (mut link, calls) = link();
        link.sync(&up(), true, 0, &mut || card("a"));
        assert_eq!(*calls.borrow(), ["connect", "send a"]);
    }

    #[test]
    fn warp_back_after_clear_sends_again() {
        let (mut link, calls) = link();
        link.sync(&up(), true, 0, &mut || card("a"));
        let warp_down = Scan {
            warp_up: false,
            ..up()
        };
        link.sync(&warp_down, true, 0, &mut || card("a"));
        link.sync(&warp_down, true, 0, &mut || card("a"));
        link.sync(&up(), true, 0, &mut || card("a"));
        assert_eq!(*calls.borrow(), ["connect", "send a", "clear", "send a"]);
    }

    #[test]
    fn fresh_connection_with_warp_down_clears_nothing() {
        let (mut link, calls) = link();
        let warp_down = Scan {
            warp_up: false,
            ..up()
        };
        link.sync(&warp_down, true, 0, &mut || card("a"));
        assert_eq!(*calls.borrow(), ["connect"]);
    }

    #[test]
    fn unchanged_card_is_resent_every_minute() {
        let c = card("a");
        let sent = Last::Sent(c.clone(), 100);
        assert_eq!(
            next_action(&up(), true, Some(&c), true, &sent, 159),
            Action::Wait
        );
        assert_eq!(
            next_action(&up(), true, Some(&c), true, &sent, 160),
            Action::Send(c)
        );
    }

    #[test]
    fn link_resends_after_a_minute() {
        let (mut link, calls) = link();
        link.sync(&up(), true, 0, &mut || card("a"));
        link.sync(&up(), true, 30, &mut || card("a"));
        link.sync(&up(), true, 60, &mut || card("a"));
        link.sync(&up(), true, 65, &mut || card("a"));
        assert_eq!(*calls.borrow(), ["connect", "send a", "send a"]);
    }
}
