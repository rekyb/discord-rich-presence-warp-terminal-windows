//! Discord Rich Presence for Warp Terminal: tray app entry point.
#![windows_subsystem = "windows"]

mod daemon;
mod focus;
mod git;
mod logging;
mod paths;
mod presence;
mod procs;
mod settings;
mod single_instance;
mod status;
mod tray;
mod win;

use std::{
    sync::{Arc, Mutex, atomic::AtomicBool},
    thread,
};

use anyhow::Context;
use clap::Parser;

use settings::{Reporting, SettingsStore};

/// Command-line flags.
#[derive(Debug, Parser)]
#[command(version, about)]
struct Cli {
    /// Discord Application ID.
    #[arg(long, env = "DISCORD_CLIENT_ID", hide_env_values = true)]
    client_id: Option<String>,
    /// Print what would be shown instead of talking to Discord.
    #[arg(long)]
    dry_run: bool,
    /// With --dry-run: print one update and exit.
    #[arg(long)]
    once: bool,
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    // A lone --once is refused below; let that message reach the terminal too.
    let console = cli.dry_run || cli.once;
    if console {
        win::attach_parent_console();
    }
    logging::init(console)?;
    // Release builds abort on panic; leave a trace in the log first.
    std::panic::set_hook(Box::new(|info| log::info!("[!] Panic: {info}")));
    if cli.once && !cli.dry_run {
        log::info!(
            "[!] --once only works with --dry-run (a single live update would be cleared on exit)"
        );
        std::process::exit(2);
    }
    // Held until exit; dry runs may sit beside the live copy.
    let _instance = if cli.dry_run {
        None
    } else {
        let Some(guard) = single_instance::acquire(single_instance::MUTEX_NAME)? else {
            log::info!("[!] Already running, exiting");
            return Ok(());
        };
        Some(guard)
    };
    log::info!("[*] Status file: {}", paths::status_file().display());
    log::info!("[*] Focus config: {}", paths::focus_file().display());
    let client_id = cli.client_id.unwrap_or_default();
    if !cli.dry_run && (client_id.is_empty() || !client_id.bytes().all(|b| b.is_ascii_digit())) {
        log::info!("[!] Set your Discord Application ID: --client-id 123... or DISCORD_CLIENT_ID");
        std::process::exit(2);
    }
    let stop = Arc::new(AtomicBool::new(false));
    let opts = daemon::RunOptions {
        client_id,
        dry_run: cli.dry_run,
        once: cli.once,
        stop: Arc::clone(&stop),
    };
    // Start from the real settings so the tray's first check marks are right. A bad file is
    // logged here; the daemon's copy has already seen it and the tray's copy stays quiet.
    let mut store = SettingsStore::new(paths::settings_file(), Reporting::Log);
    store.refresh();
    let shared = Arc::new(Mutex::new(store.effective()));
    if cli.dry_run {
        return daemon::run(opts, store, shared, || {});
    }
    let daemon_store = store.clone();
    let store = store.with_reporting(Reporting::Quiet);

    let icon = tray::icon_image().context("can't decode the tray icon")?;
    let (event_loop, proxy) = tray::event_loop()?;
    let daemon_shared = Arc::clone(&shared);
    let daemon = thread::Builder::new()
        .name("presence".to_owned())
        .spawn(move || {
            // Dropped on return or unwind, so the tray always learns the loop ended.
            let _exit_notice = tray::DaemonExitNotice(proxy.clone());
            daemon::run(opts, daemon_store, daemon_shared, move || {
                let _ = proxy.send_event(tray::UserEvent::SettingsChanged);
            })
        })
        .context("can't start the presence thread")?;
    tray::run(
        event_loop,
        tray::Tray {
            shared,
            store,
            stop,
            daemon,
            icon,
        },
    )
}
