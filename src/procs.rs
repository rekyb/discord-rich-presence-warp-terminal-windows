//! Process scan: is Discord up, is Warp up, and which shell runs under Warp.

use std::collections::HashSet;

use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

const DISCORD_EXE_NAMES: [&str; 4] = [
    "discord.exe",
    "discordptb.exe",
    "discordcanary.exe",
    "discorddevelopment.exe",
];

/// Shell executable to the short label used on the card.
const SHELLS: [(&str, &str); 8] = [
    ("powershell.exe", "powershell"),
    ("pwsh.exe", "pwsh"),
    ("cmd.exe", "cmd"),
    ("bash.exe", "bash"),
    ("zsh.exe", "zsh"),
    ("fish.exe", "fish"),
    ("nu.exe", "nu"),
    ("wsl.exe", "wsl"),
];

/// What one pass over the process list found.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Scan {
    pub discord_up: bool,
    pub warp_up: bool,
    /// Short shell label, or empty when no shell runs directly under Warp.
    pub shell: String,
}

/// Warp executable names from `WARP_EXE_NAMES` (comma-separated), default `warp.exe`.
pub fn warp_names_from_env() -> HashSet<String> {
    parse_warp_names(std::env::var("WARP_EXE_NAMES").ok().as_deref())
}

fn parse_warp_names(raw: Option<&str>) -> HashSet<String> {
    let names: HashSet<String> = raw
        .unwrap_or_default()
        .split(',')
        .map(|n| n.trim().to_lowercase())
        .filter(|n| !n.is_empty())
        .collect();
    if names.is_empty() {
        HashSet::from(["warp.exe".to_owned()])
    } else {
        names
    }
}

/// Classifies `(pid, parent pid, name)` triples; names are compared lowercased.
pub fn classify(procs: &[(u32, u32, String)], warp_names: &HashSet<String>) -> Scan {
    let lowered: Vec<(u32, u32, String)> = procs
        .iter()
        .map(|(pid, ppid, name)| (*pid, *ppid, name.to_lowercase()))
        .collect();
    let discord_up = lowered
        .iter()
        .any(|(_, _, n)| DISCORD_EXE_NAMES.contains(&n.as_str()));
    let warp_pids: HashSet<u32> = lowered
        .iter()
        .filter(|(_, _, n)| warp_names.contains(n))
        .map(|(pid, _, _)| *pid)
        .collect();
    // Highest pid = most recently started, so the pick does not depend on list order.
    let shell = lowered
        .iter()
        .filter(|(_, ppid, _)| warp_pids.contains(ppid))
        .filter_map(|(pid, _, n)| {
            SHELLS
                .iter()
                .find(|(exe, _)| exe == n)
                .map(|(_, label)| (*pid, *label))
        })
        .max_by_key(|(pid, _)| *pid)
        .map_or_default(|(_, label)| label.to_owned());
    Scan {
        discord_up,
        warp_up: !warp_pids.is_empty(),
        shell,
    }
}

/// Lists running processes and classifies them; `None` if the list is unavailable.
pub fn scan(warp_names: &HashSet<String>) -> Option<Scan> {
    let mut sys = System::new().ok()?;
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    let procs: Vec<(u32, u32, String)> = sys
        .processes()
        .iter()
        .map(|(pid, p)| {
            (
                pid.as_u32(),
                p.parent().map_or(0, sysinfo::Pid::as_u32),
                p.name().to_string_lossy().into_owned(),
            )
        })
        .collect();
    Some(classify(&procs, warp_names))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proc(id: u32, parent: u32, name: &str) -> (u32, u32, String) {
        (id, parent, name.to_owned())
    }

    fn warp() -> HashSet<String> {
        parse_warp_names(None)
    }

    #[test]
    fn warp_svc_is_not_warp() {
        let scan = classify(
            &[proc(1, 0, "warp-svc.exe"), proc(2, 1, "pwsh.exe")],
            &warp(),
        );
        assert!(!scan.warp_up);
        assert_eq!(scan.shell, "");
    }

    #[test]
    fn shell_must_be_child_of_warp() {
        let procs = [
            proc(1, 0, "warp.exe"),
            proc(2, 99, "pwsh.exe"),
            proc(3, 1, "bash.exe"),
        ];
        let scan = classify(&procs, &warp());
        assert!(scan.warp_up);
        assert_eq!(scan.shell, "bash");
    }

    #[test]
    fn uppercase_exe_names_match() {
        let procs = [
            proc(1, 0, "Warp.EXE"),
            proc(2, 1, "PowerShell.exe"),
            proc(3, 0, "Discord.exe"),
        ];
        let scan = classify(&procs, &warp());
        assert_eq!(
            scan,
            Scan {
                discord_up: true,
                warp_up: true,
                shell: "powershell".to_owned()
            }
        );
    }

    #[test]
    fn newest_shell_wins_regardless_of_order() {
        let a = [
            proc(1, 0, "warp.exe"),
            proc(5, 1, "cmd.exe"),
            proc(9, 1, "pwsh.exe"),
        ];
        let b = [a[2].clone(), a[1].clone(), a[0].clone()];
        assert_eq!(classify(&a, &warp()).shell, "pwsh");
        assert_eq!(classify(&b, &warp()).shell, "pwsh");
    }

    #[test]
    fn warp_names_env_parsing() {
        let names = parse_warp_names(Some(" Warp.exe, warp-preview.exe ,,"));
        assert_eq!(names.len(), 2);
        assert!(names.contains("warp-preview.exe"));
        assert_eq!(parse_warp_names(Some(" , ")), warp());
    }
}
