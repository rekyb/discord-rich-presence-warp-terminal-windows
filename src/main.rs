//! Discord Rich Presence for Warp Terminal: tray app entry point.
#![windows_subsystem = "windows"]

#[cfg_attr(not(test), expect(dead_code, reason = "used by the presence task"))]
mod focus;
#[cfg_attr(not(test), expect(dead_code, reason = "used by the presence task"))]
mod git;
mod logging;
#[expect(
    dead_code,
    reason = "settings_file is used by the daemon and tray tasks"
)]
mod paths;
#[cfg_attr(not(test), expect(dead_code, reason = "used by the daemon task"))]
mod presence;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "used by the daemon and tray tasks")
)]
mod settings;
#[cfg_attr(not(test), expect(dead_code, reason = "used by the daemon task"))]
mod status;
mod win;

use clap::Parser;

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
    // Wired up by the daemon task.
    let _ = (cli.client_id, cli.once);
    Ok(())
}
