//! Discord Rich Presence for Warp Terminal: tray app entry point.
#![windows_subsystem = "windows"]

mod daemon;
mod focus;
mod git;
mod logging;
mod paths;
mod presence;
mod procs;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "current and save are used by the tray task")
)]
mod settings;
mod status;
mod win;

use std::sync::{Arc, Mutex, atomic::AtomicBool};

use clap::Parser;

use settings::Settings;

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
    /// Update once and exit.
    #[arg(long)]
    once: bool,
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    if cli.dry_run {
        win::attach_parent_console();
    }
    logging::init(cli.dry_run)?;
    log::info!("[*] Status file: {}", paths::status_file().display());
    log::info!("[*] Focus config: {}", paths::focus_file().display());
    let client_id = cli.client_id.unwrap_or_default();
    if !cli.dry_run && (client_id.is_empty() || !client_id.bytes().all(|b| b.is_ascii_digit())) {
        log::info!("[!] Set your Discord Application ID: --client-id 123... or DISCORD_CLIENT_ID");
        std::process::exit(2);
    }
    let opts = daemon::RunOptions {
        client_id,
        dry_run: cli.dry_run,
        once: cli.once,
        stop: Arc::new(AtomicBool::new(false)),
    };
    let shared = Arc::new(Mutex::new(Settings::default()));
    daemon::run(opts, shared, || {})
}
