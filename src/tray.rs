//! The tray icon and menu that flip the pause and privacy switches.

use std::{
    path::Path,
    process::Command,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
};

use tray_icon::{
    Icon, TrayIcon, TrayIconBuilder,
    menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu},
};
use winit::{
    application::ApplicationHandler,
    event::{StartCause, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy},
    window::WindowId,
};

use crate::{
    paths,
    settings::{FolderMode, Settings, SettingsStore},
    win,
};

const TOOLTIP: &str = "Warp Discord Presence";

/// Events delivered to the tray's event loop from other threads.
#[derive(Debug)]
pub enum UserEvent {
    /// A menu item was clicked.
    Menu(MenuEvent),
    /// The daemon picked up an edit to `settings.json`.
    SettingsChanged,
    /// The presence thread returned on its own.
    DaemonExited,
}

/// A menu click that changes the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    TogglePause,
    Folder(FolderMode),
    ToggleBranch,
    ToggleShell,
    ToggleTimer,
    ToggleButton,
}

/// Returns `settings` with one menu choice applied.
pub fn apply_choice(settings: &Settings, choice: Choice) -> Settings {
    let mut s = settings.clone();
    match choice {
        Choice::TogglePause => s.enabled = !s.enabled,
        Choice::Folder(mode) => s.folder = mode,
        Choice::ToggleBranch => s.show_branch = !s.show_branch,
        Choice::ToggleShell => s.show_shell = !s.show_shell,
        Choice::ToggleTimer => s.show_timer = !s.show_timer,
        Choice::ToggleButton => s.show_button = !s.show_button,
    }
    s
}

/// The tray tooltip, which says when the presence is paused.
pub fn tooltip(settings: &Settings) -> String {
    if settings.enabled {
        TOOLTIP.to_owned()
    } else {
        format!("{TOOLTIP} (paused)")
    }
}

/// Which check marks the menu shows for `settings`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one flag per check item in the menu"
)]
pub struct Marks {
    pub paused: bool,
    pub folder_full: bool,
    pub folder_name: bool,
    pub folder_hidden: bool,
    pub branch: bool,
    pub shell: bool,
    pub timer: bool,
    pub button: bool,
}

impl Marks {
    /// Derives the check marks, with exactly one folder mode checked.
    pub fn of(settings: &Settings) -> Self {
        Self {
            paused: !settings.enabled,
            folder_full: settings.folder == FolderMode::Full,
            folder_name: settings.folder == FolderMode::Name,
            folder_hidden: settings.folder == FolderMode::Hidden,
            branch: settings.show_branch,
            shell: settings.show_shell,
            timer: settings.show_timer,
            button: settings.show_button,
        }
    }
}

/// The menu items, kept so clicks can be matched and check marks resynced.
struct Items {
    pause: CheckMenuItem,
    folder_full: CheckMenuItem,
    folder_name: CheckMenuItem,
    folder_hidden: CheckMenuItem,
    branch: CheckMenuItem,
    shell: CheckMenuItem,
    timer: CheckMenuItem,
    button: CheckMenuItem,
    edit_hidden: MenuItem,
    open_log: MenuItem,
    quit: MenuItem,
}

/// What a click asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Click {
    Change(Choice),
    EditHidden,
    OpenLog,
    Quit,
}

impl Items {
    fn new(settings: &Settings) -> Self {
        let m = Marks::of(settings);
        let check = |text: &str, on: bool| CheckMenuItem::new(text, true, on, None);
        Self {
            pause: check("Pause presence", m.paused),
            folder_full: check("Full path", m.folder_full),
            folder_name: check("Folder name only", m.folder_name),
            folder_hidden: check("Hidden", m.folder_hidden),
            branch: check("Show git branch", m.branch),
            shell: check("Show shell", m.shell),
            timer: check("Show timer", m.timer),
            button: check("Show Warp button", m.button),
            edit_hidden: MenuItem::new("Edit hidden folders\u{2026}", true, None),
            open_log: MenuItem::new("Open log", true, None),
            quit: MenuItem::new("Quit", true, None),
        }
    }

    fn menu(&self) -> anyhow::Result<Menu> {
        let folder = Submenu::new("Folder", true);
        folder.append_items(&[&self.folder_full, &self.folder_name, &self.folder_hidden])?;
        let menu = Menu::new();
        menu.append_items(&[
            &self.pause,
            &folder,
            &self.branch,
            &self.shell,
            &self.timer,
            &self.button,
            &PredefinedMenuItem::separator(),
            &self.edit_hidden,
            &self.open_log,
            &PredefinedMenuItem::separator(),
            &self.quit,
        ])?;
        Ok(menu)
    }

    fn click(&self, id: &MenuId) -> Option<Click> {
        let pairs = [
            (self.pause.id(), Click::Change(Choice::TogglePause)),
            (
                self.folder_full.id(),
                Click::Change(Choice::Folder(FolderMode::Full)),
            ),
            (
                self.folder_name.id(),
                Click::Change(Choice::Folder(FolderMode::Name)),
            ),
            (
                self.folder_hidden.id(),
                Click::Change(Choice::Folder(FolderMode::Hidden)),
            ),
            (self.branch.id(), Click::Change(Choice::ToggleBranch)),
            (self.shell.id(), Click::Change(Choice::ToggleShell)),
            (self.timer.id(), Click::Change(Choice::ToggleTimer)),
            (self.button.id(), Click::Change(Choice::ToggleButton)),
            (self.edit_hidden.id(), Click::EditHidden),
            (self.open_log.id(), Click::OpenLog),
            (self.quit.id(), Click::Quit),
        ];
        pairs
            .into_iter()
            .find_map(|(item, click)| (item == id).then_some(click))
    }

    /// Sets every check mark from `settings`; muda flips a clicked item on its own.
    fn sync(&self, settings: &Settings) {
        let m = Marks::of(settings);
        self.pause.set_checked(m.paused);
        self.folder_full.set_checked(m.folder_full);
        self.folder_name.set_checked(m.folder_name);
        self.folder_hidden.set_checked(m.folder_hidden);
        self.branch.set_checked(m.branch);
        self.shell.set_checked(m.shell);
        self.timer.set_checked(m.timer);
        self.button.set_checked(m.button);
    }
}

/// The decoded tray icon, ready to hand to the main thread.
#[derive(Debug)]
pub struct IconImage {
    rgba: Vec<u8>,
    width: u32,
    height: u32,
}

/// Decodes the bundled Warp icon.
pub fn icon_image() -> anyhow::Result<IconImage> {
    let rgba = image::load_from_memory(include_bytes!("../icon/warp.jpeg"))?.into_rgba8();
    let (width, height) = rgba.dimensions();
    Ok(IconImage {
        rgba: rgba.into_raw(),
        width,
        height,
    })
}

/// Everything the tray needs; the daemon thread is already running.
#[derive(Debug)]
pub struct Tray {
    pub shared: Arc<Mutex<Settings>>,
    pub store: SettingsStore,
    pub stop: Arc<AtomicBool>,
    pub daemon: JoinHandle<anyhow::Result<()>>,
    pub icon: IconImage,
}

struct App {
    shared: Arc<Mutex<Settings>>,
    store: SettingsStore,
    stop: Arc<AtomicBool>,
    daemon: Option<JoinHandle<anyhow::Result<()>>>,
    icon: Option<IconImage>,
    /// Created at `StartCause::Init`; the icon disappears when this is dropped.
    ui: Option<(TrayIcon, Items)>,
    /// Why the tray couldn't be built, returned from `run`.
    failed: Option<anyhow::Error>,
}

/// Tells the tray the presence thread ended, even when it ends by panicking.
#[derive(Debug)]
pub struct DaemonExitNotice(pub EventLoopProxy<UserEvent>);

impl Drop for DaemonExitNotice {
    fn drop(&mut self) {
        let _ = self.0.send_event(UserEvent::DaemonExited);
    }
}

/// Creates the event loop and a proxy the daemon thread can notify through.
pub fn event_loop() -> anyhow::Result<(EventLoop<UserEvent>, EventLoopProxy<UserEvent>)> {
    let event_loop = EventLoop::<UserEvent>::with_user_event().build()?;
    let proxy = event_loop.create_proxy();
    Ok((event_loop, proxy))
}

/// Runs the tray on the main thread until Quit or until the daemon thread ends.
pub fn run(event_loop: EventLoop<UserEvent>, tray: Tray) -> anyhow::Result<()> {
    let proxy = event_loop.create_proxy();
    MenuEvent::set_event_handler(Some(Arc::new(move |e| {
        let _ = proxy.send_event(UserEvent::Menu(e));
    })));
    let mut app = App {
        shared: tray.shared,
        store: tray.store,
        stop: tray.stop,
        daemon: Some(tray.daemon),
        icon: Some(tray.icon),
        ui: None,
        failed: None,
    };
    let result = event_loop.run_app(&mut app);
    app.shutdown();
    if let Some(e) = app.failed.take() {
        return Err(e.context("can't create the tray icon"));
    }
    result?;
    Ok(())
}

impl App {
    fn settings(&self) -> Settings {
        self.shared
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn build_ui(&mut self) -> anyhow::Result<()> {
        let settings = self.settings();
        let image = self
            .icon
            .take()
            .ok_or_else(|| anyhow::anyhow!("tray icon image already used"))?;
        let icon = Icon::from_rgba(image.rgba, image.width, image.height)?;
        let items = Items::new(&settings);
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(items.menu()?))
            .with_tooltip(tooltip(&settings))
            .with_icon(icon)
            .build()?;
        self.ui = Some((tray, items));
        Ok(())
    }

    fn resync(&self) {
        let settings = self.settings();
        if let Some((tray, items)) = &self.ui {
            items.sync(&settings);
            if let Err(e) = tray.set_tooltip(Some(tooltip(&settings))) {
                log::info!("[!] Can't set the tray tooltip: {e}");
            }
        }
    }

    fn change(&mut self, choice: Choice) {
        // Catch an edit the daemon hasn't picked up yet, so it isn't overwritten.
        let on_disk = self.store.load_if_changed();
        let next = {
            let mut guard = self.shared.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(on_disk) = on_disk {
                *guard = on_disk;
            }
            *guard = apply_choice(&guard, choice);
            guard.clone()
        };
        log::info!("[*] Tray: {choice:?}");
        if let Err(e) = self.store.save(&next) {
            log::info!("[!] Can't save {}: {e}", paths::settings_file().display());
        }
    }

    fn edit_hidden_folders(&mut self) {
        let path = paths::settings_file();
        if !path.exists() {
            let current = self.settings();
            if let Err(e) = self.store.save(&current) {
                log::info!("[!] Can't create {}: {e}", path.display());
                return;
            }
        }
        open_file(&path);
    }

    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(daemon) = self.daemon.take() {
            match daemon.join() {
                Ok(Ok(())) => {}
                Ok(Err(e)) => log::info!("[!] Presence loop failed: {e:#}"),
                Err(_) => log::info!("[!] Presence loop panicked"),
            }
        }
        // Dropping the tray icon removes it from the notification area.
        self.ui = None;
    }
}

/// Opens a file with its associated program, falling back to Notepad.
fn open_file(path: &Path) {
    if win::shell_open(path) {
        return;
    }
    if let Err(e) = Command::new("notepad.exe").arg(path).spawn() {
        log::info!("[!] Can't open {}: {e}", path.display());
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: StartCause) {
        if cause == StartCause::Init
            && let Err(e) = self.build_ui()
        {
            log::info!("[!] Can't create the tray icon: {e:#}");
            self.failed = Some(e);
            self.shutdown();
            event_loop.exit();
        }
    }

    fn resumed(&mut self, _event_loop: &ActiveEventLoop) {}

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::SettingsChanged => self.resync(),
            UserEvent::DaemonExited => {
                self.shutdown();
                event_loop.exit();
            }
            UserEvent::Menu(e) => {
                let click = self.ui.as_ref().and_then(|(_, items)| items.click(&e.id));
                match click {
                    Some(Click::Change(choice)) => {
                        self.change(choice);
                        self.resync();
                    }
                    Some(Click::EditHidden) => self.edit_hidden_folders(),
                    Some(Click::OpenLog) => open_file(&paths::log_file()),
                    Some(Click::Quit) => {
                        log::info!("[*] Quit from tray");
                        self.shutdown();
                        event_loop.exit();
                    }
                    None => {}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pause_toggles_enabled_and_keeps_the_rest() {
        let s = Settings::default();
        let paused = apply_choice(&s, Choice::TogglePause);
        assert_eq!(
            paused,
            Settings {
                enabled: false,
                ..Settings::default()
            }
        );
        assert_eq!(apply_choice(&paused, Choice::TogglePause), s);
    }

    #[test]
    fn folder_choice_sets_the_mode_even_when_already_set() {
        let s = Settings::default();
        let hidden = apply_choice(&s, Choice::Folder(FolderMode::Hidden));
        assert_eq!(hidden.folder, FolderMode::Hidden);
        // Clicking the checked radio item keeps it selected rather than toggling it off.
        assert_eq!(
            apply_choice(&hidden, Choice::Folder(FolderMode::Hidden)).folder,
            FolderMode::Hidden
        );
    }

    #[test]
    fn show_toggles_flip_only_their_own_flag() {
        let s = Settings::default();
        assert!(!apply_choice(&s, Choice::ToggleBranch).show_branch);
        assert!(!apply_choice(&s, Choice::ToggleShell).show_shell);
        assert!(!apply_choice(&s, Choice::ToggleTimer).show_timer);
        let no_button = apply_choice(&s, Choice::ToggleButton);
        assert_eq!(
            no_button,
            Settings {
                show_button: false,
                ..Settings::default()
            }
        );
    }

    #[test]
    fn bundled_icon_decodes() {
        let icon = icon_image().unwrap();
        assert!(icon.width > 0 && icon.height > 0);
        assert_eq!(icon.rgba.len(), (icon.width * icon.height * 4) as usize);
    }

    #[test]
    fn tooltip_says_when_paused() {
        let s = Settings::default();
        assert_eq!(tooltip(&s), "Warp Discord Presence");
        let paused = apply_choice(&s, Choice::TogglePause);
        assert_eq!(tooltip(&paused), "Warp Discord Presence (paused)");
    }

    #[test]
    fn marks_check_exactly_one_folder_mode() {
        for mode in [FolderMode::Full, FolderMode::Name, FolderMode::Hidden] {
            let m = Marks::of(&Settings {
                folder: mode,
                ..Settings::default()
            });
            let on = [m.folder_full, m.folder_name, m.folder_hidden];
            assert_eq!(on.iter().filter(|b| **b).count(), 1, "{mode:?}");
        }
    }

    #[test]
    fn marks_follow_the_settings() {
        let s = Settings {
            enabled: false,
            folder: FolderMode::Name,
            show_branch: false,
            show_shell: true,
            show_timer: false,
            show_button: true,
            ..Settings::default()
        };
        assert_eq!(
            Marks::of(&s),
            Marks {
                paused: true,
                folder_full: false,
                folder_name: true,
                folder_hidden: false,
                branch: false,
                shell: true,
                timer: false,
                button: true,
            }
        );
    }
}
