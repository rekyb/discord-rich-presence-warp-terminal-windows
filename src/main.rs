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
    #[arg(long)]
    client_id: Option<String>,
    /// Print what would be shown instead of talking to Discord.
    #[arg(long)]
    dry_run: bool,
    /// With --dry-run: print one update and exit.
    #[arg(long)]
    once: bool,
}

/// Where an Application ID came from, named as the user would type it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IdSource {
    Cli,
    Env,
    Builtin,
}

impl IdSource {
    /// The flag, variable or build that supplied the ID, for log lines.
    fn as_str(self) -> &'static str {
        match self {
            Self::Cli => "--client-id",
            Self::Env => "DISCORD_CLIENT_ID",
            Self::Builtin => "the build",
        }
    }
}

/// The chosen Application ID and the sources passed over because they were not digits only.
#[derive(Debug, Default, PartialEq)]
struct ResolvedId {
    chosen: Option<(IdSource, String)>,
    ignored: Vec<IdSource>,
}

/// Picks the Application ID: `--client-id`, then `DISCORD_CLIENT_ID`, then the built-in one.
///
/// An empty value counts as not given. A value that isn't digits only is skipped and reported in
/// `ignored`, so the caller can say so without logging the value itself.
fn resolve_client_id(
    cli: Option<String>,
    env: Option<String>,
    builtin: Option<&str>,
) -> ResolvedId {
    let mut resolved = ResolvedId::default();
    let candidates = [
        (IdSource::Cli, cli),
        (IdSource::Env, env),
        (IdSource::Builtin, builtin.map(str::to_owned)),
    ];
    for (source, id) in candidates {
        let Some(id) = id.filter(|id| !id.is_empty()) else {
            continue;
        };
        if id.bytes().all(|b| b.is_ascii_digit()) {
            resolved.chosen = Some((source, id));
            break;
        }
        resolved.ignored.push(source);
    }
    resolved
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
    let builtin = option_env!("WARP_RPC_CLIENT_ID");
    let resolved = resolve_client_id(
        cli.client_id,
        std::env::var("DISCORD_CLIENT_ID").ok(),
        builtin,
    );
    // Name the source, never the value: the ID is not logged.
    for source in &resolved.ignored {
        log::info!(
            "[!] Ignoring the Application ID from {}: it must be digits only",
            source.as_str()
        );
    }
    let client_id = resolved.chosen.map(|(source, id)| {
        log::info!("[*] Using the Application ID from {}", source.as_str());
        id
    });
    let Some(client_id) = client_id.or_else(|| cli.dry_run.then(String::new)) else {
        log::info!("[!] Set your Discord Application ID: --client-id 123... or DISCORD_CLIENT_ID");
        std::process::exit(2);
    };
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

#[cfg(test)]
mod tests {
    use super::{IdSource, ResolvedId, resolve_client_id};

    #[expect(clippy::unnecessary_wraps, reason = "keeps the call sites short")]
    fn some(s: &str) -> Option<String> {
        Some(s.to_owned())
    }

    fn chosen(source: IdSource, id: &str, ignored: Vec<IdSource>) -> ResolvedId {
        ResolvedId {
            chosen: Some((source, id.to_owned())),
            ignored,
        }
    }

    #[test]
    fn cli_wins() {
        assert_eq!(
            resolve_client_id(some("111"), some("222"), Some("333")),
            chosen(IdSource::Cli, "111", vec![])
        );
    }

    #[test]
    fn env_beats_builtin() {
        assert_eq!(
            resolve_client_id(None, some("222"), Some("333")),
            chosen(IdSource::Env, "222", vec![])
        );
    }

    #[test]
    fn builtin_used_when_others_missing() {
        assert_eq!(
            resolve_client_id(None, None, Some("333")),
            chosen(IdSource::Builtin, "333", vec![])
        );
    }

    #[test]
    fn none_when_all_missing() {
        assert_eq!(resolve_client_id(None, None, None), ResolvedId::default());
    }

    #[test]
    fn empty_values_count_as_not_given() {
        assert_eq!(
            resolve_client_id(some(""), some(""), Some("333")),
            chosen(IdSource::Builtin, "333", vec![])
        );
    }

    #[test]
    fn invalid_cli_is_reported_and_env_used() {
        assert_eq!(
            resolve_client_id(some("12a"), some("222"), Some("333")),
            chosen(IdSource::Env, "222", vec![IdSource::Cli])
        );
    }

    #[test]
    fn invalid_cli_and_env_fall_back_to_builtin() {
        assert_eq!(
            resolve_client_id(some("12a"), some("12 3"), Some("333")),
            chosen(IdSource::Builtin, "333", vec![IdSource::Cli, IdSource::Env])
        );
    }

    #[test]
    fn invalid_sources_after_the_chosen_one_are_not_reported() {
        assert_eq!(
            resolve_client_id(some("111"), some("12a"), Some("x")),
            chosen(IdSource::Cli, "111", vec![])
        );
    }

    #[test]
    fn all_invalid_reports_every_source() {
        assert_eq!(
            resolve_client_id(some("x"), some("y"), Some(" ")),
            ResolvedId {
                chosen: None,
                ignored: vec![IdSource::Cli, IdSource::Env, IdSource::Builtin],
            }
        );
    }
}
