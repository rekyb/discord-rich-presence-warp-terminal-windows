# Warp Discord Rich Presence (Windows)

Show your **Warp Terminal** activity on Discord with custom text, icons, buttons, and a **Focus Mode** for specific folders. No client mods; it uses Discord's public desktop IPC.

> Windows port of [NSTTivana/Discord-Rich-Presence-Warp-Terminal-macOS](https://github.com/NSTTivana/Discord-Rich-Presence-Warp-Terminal-macOS). Not affiliated with Warp or Discord.

<p align="center">
  <img src="docs/screenshot.png" alt="Discord Rich Presence — Warp Terminal on Windows" width="338">
</p>

## Features

* Detects when **Warp** (`warp.exe`) is running and clears presence when it closes. Cloudflare WARP (`warp-svc.exe`) is not mistaken for it.
* Rich Presence: `details`, `state`, large/small icons, elapsed timer, buttons
* Shows your current folder and **git branch**. The branch is read straight from `.git/HEAD`, so it updates after `git checkout` too.
* **Focus Mode**: override texts/icons/buttons for matched folders
* Works with **Windows PowerShell 5.1**, **PowerShell 7**, and **Git Bash** (WSL optional)
* Auto‑reconnects when Discord restarts, runs hidden at login, single instance only

## Quick start

Requires Python 3.9+ and the Discord desktop app.

```powershell
# 1) Create a Discord application (below) and copy its Application ID

# 2) Install: venv + deps, PowerShell profile hook, start at login
.\install.ps1 -ClientId 123456789012345678 -ProfileHook -Autostart

# 3) Open a new Warp tab
```

To try it in the foreground first:

```powershell
.\install.ps1 -ProfileHook
.\.venv\Scripts\python.exe warp_discord_presence.py --client-id 123456789012345678
```

`--dry-run` prints what would be sent without touching Discord.

**Discord settings:** User Settings → Activity Privacy → enable *Share your detected activities with others*. If Warp appears under Registered Games, remove it, otherwise Game Detection shows "Playing Warp" instead of the Rich Presence.

## Create a Discord application & upload assets

1. [Discord Developer Portal](https://discord.com/developers/applications) → **New Application**. The name you give it is what Discord shows after "Playing", so "Warp" works well.
2. Copy the **Application ID**
3. **Rich Presence → Art Assets**, upload with these keys (lowercase, extension stripped):
   * `warp`: large icon (PNG or JPEG, at least 512×512 recommended; `icon/warp.jpeg` is included)
   * `powershell`: small icon for PowerShell / pwsh
   * `bash`, `zsh`, `fish`: small shell icons (`icon/bash.png`, `icon/zsh.png` included)

New assets can take a few minutes to show up. Shells without an uploaded icon just get no small icon; edit `SMALL_IMAGES` in the script to change the mapping.

## Shell hooks

The script learns your current folder from `%LOCALAPPDATA%\warp_rpc\status.json`, which a small hook writes whenever you change folders. Without a hook it still works, but shows only the shell name and no folder or branch.

**PowerShell** (`install.ps1 -ProfileHook` does this): add to `$PROFILE`

```powershell
. "C:\path\to\repo\shell\warp_rpc.ps1"
```

It wraps your existing prompt, so Warp's own prompt, oh-my-posh and starship keep working. If profiles are blocked, run `Set-ExecutionPolicy -Scope CurrentUser RemoteSigned`.

**Git Bash**: add to `~/.bashrc`

```bash
source "/c/path/to/repo/shell/warp_rpc.bash"
```

**WSL**: same line in WSL's `~/.bashrc`, with the status file pointed at Windows first:

```bash
export RPC_STATUS_FILE="/mnt/c/Users/<you>/AppData/Local/warp_rpc/status.json"
source "/mnt/c/path/to/repo/shell/warp_rpc.bash"
```

**cmd.exe** has no prompt hook; presence shows "Using CMD • On Warp".

## Focus mode

Create `%APPDATA%\warp_rpc\focus.json` (see `examples/focus.json`):

```json
{
  "rules": [
    {
      "name": "Company Work",
      "match": ["~/work/*", "D:/company/*"],
      "details": "Focus • Company",
      "state": "In {cwd_short} • git:{branch}",
      "large_image": "warp",
      "small_image": "powershell",
      "buttons": [{ "label": "Docs", "url": "https://intranet.example.com" }],
      "reset_timer_on_enter": true
    }
  ]
}
```

* Variables: `{cwd}`, `{cwd_short}`, `{branch}`, `{shell}`
* `match` supports `~` and glob `*`; matching is case‑insensitive and `/` or `\` both work. The first matching rule wins.
* Re‑read every cycle, so no restart is needed. Override the location with the `FOCUS_CFG` env var.

## Run at login

`install.ps1 -ClientId <id> -Autostart` puts a shortcut in your Startup folder (`shell:startup`) that runs the script with `pythonw.exe` (no console window) and starts it right away. No admin rights needed.

* Log: `%LOCALAPPDATA%\warp_rpc\warp_rpc.log`
* Stop: end `pythonw.exe` in Task Manager
* Remove everything: `.\install.ps1 -Uninstall`

## Configuration

| Setting | Where | Default |
|---|---|---|
| Application ID | `--client-id` or `DISCORD_CLIENT_ID` | (required) |
| Status file | `RPC_STATUS_FILE` | `%LOCALAPPDATA%\warp_rpc\status.json` |
| Focus rules | `FOCUS_CFG` | `%APPDATA%\warp_rpc\focus.json` |
| Warp process name(s) | `WARP_EXE_NAMES` (comma‑separated) | `warp.exe` |
| Poll interval, texts, buttons, icon map | constants at the top of `warp_discord_presence.py` | 5 s |

Buttons: max 2, http/https only. Discord rate‑limits updates, so the script only sends when something changed.

## Troubleshooting

* **Shows "Playing Warp" with no details**: that's Game Detection. Remove Warp from Registered Games and restart Discord.
* **"Discord rejected Application ID"**: copy the *Application ID* (not the public key) from the Developer Portal.
* **No folder shown**: check the hook is loaded (`Get-Command Update-WarpRpcStatus`) and that `status.json` changes when you `cd`.
* **Icon missing**: the asset key must match exactly and be lowercase; allow a few minutes, then restart Discord.
* **Nothing happens at login**: check the log file above. Discord must be the desktop app, not the browser.
* **Debug**: run in a terminal with `--dry-run` to see exactly what would be sent.

## Project structure

```
├─ warp_discord_presence.py   main script
├─ install.ps1                venv, profile hook, autostart, uninstall
├─ shell/
│  ├─ warp_rpc.ps1            PowerShell status writer
│  └─ warp_rpc.bash           Git Bash / WSL status writer
├─ examples/focus.json
├─ icon/                      warp, bash, zsh asset images
└─ requirements.txt
```

## Security & TOS

* No client modification and no self‑botting; uses public desktop IPC.
* Avoid committing your Application ID; pass it on the command line or via env var.

## License

MIT. See [LICENSE](./LICENSE).

## Acknowledgments

* Original macOS version by [NSTTivana](https://github.com/NSTTivana/Discord-Rich-Presence-Warp-Terminal-macOS)
* [`pypresence`](https://github.com/qwertyquerty/pypresence)
