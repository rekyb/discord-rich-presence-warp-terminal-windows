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

## Install

Requires 64-bit Windows 10 or 11 and the Discord desktop app.

1. Download `WarpDiscordPresence-Setup-x.y.z.exe` from the [Releases page](https://github.com/rekyb/discord-rich-presence-warp-terminal-windows/releases/latest) and run it. No admin rights are needed.
2. The wizard asks for, in this order:
   * **Options** (both checked by default):
     * **Start at login**: puts a shortcut in your Startup folder.
     * **Add the PowerShell hook**: adds the status hook to your Windows PowerShell and PowerShell 7 profiles. Profiles saved as UTF-16 are left alone, and the wizard tells you the line to add yourself.
       If Windows PowerShell's execution policy blocks profile scripts (`Restricted`, the default, or `AllSigned`), setup leaves that profile alone and doesn't change the policy; it shows you `Set-ExecutionPolicy -Scope CurrentUser RemoteSigned` and the line to add afterwards.
   * **Discord Application ID** (optional): leave it empty to use the built-in one.
   * Then it installs, and at the end offers to **Launch** the app.
3. Open a new Warp tab.

The app is installed to `%LOCALAPPDATA%\Programs\Warp Discord Presence` and also gets a Start Menu entry.

**SmartScreen:** the installer isn't code-signed, so Windows may show "Windows protected your PC". Click **More info**, then **Run anyway**.

**Verify the download** (optional): each release has a `.sha256` file next to the installer. The two hashes must match:

```powershell
Get-FileHash .\WarpDiscordPresence-Setup-x.y.z.exe -Algorithm SHA256
Get-Content .\WarpDiscordPresence-Setup-x.y.z.exe.sha256
```

**Your own Application ID:** enter it on the wizard's ID page (re-run setup to change it later), or pass `--client-id` or set `DISCORD_CLIENT_ID`. Your own application needs the art assets uploaded, see [Create a Discord application](#create-a-discord-application--upload-assets).

**Uninstall:** Settings → Apps → Installed apps → Warp Discord Presence. Your settings in `%APPDATA%\warp_rpc` and the log and status file in `%LOCALAPPDATA%\warp_rpc` are kept; delete those folders to remove them too.

**Git Bash and WSL hooks** are still set up by hand, see [Shell hooks](#shell-hooks); their scripts are in `%LOCALAPPDATA%\Programs\Warp Discord Presence\shell\`.

If you run setup with Inno Setup's optional `/LOG` switch, the log can contain the Application ID you entered. Don't share it.

To try the app without the PowerShell hook, or to see what it would send:

```powershell
& "$env:LOCALAPPDATA\Programs\Warp Discord Presence\warp-rpc.exe" --dry-run --once
```

`--dry-run` prints what would be sent without touching Discord (`[dry-run] paused` while paused); `--once` prints a single update and exits and only works together with `--dry-run`. `warp-rpc` runs as a tray icon; see [Tray menu](#tray-menu).

**Discord settings:** User Settings → Activity Privacy → enable *Share your detected activities with others*. If Warp appears under Registered Games, remove it, otherwise Game Detection shows "Playing Warp" instead of the Rich Presence.

## Build from source

Requires [Rust](https://rustup.rs) (rustup) and the Discord desktop app.

```powershell
# Build, PowerShell profile hook, start at login
.\install.ps1 -ClientId 123456789012345678 -ProfileHook -Autostart

# Or try it in the foreground first
.\install.ps1 -ProfileHook
cargo run --release -- --client-id 123456789012345678
```

Then open a new Warp tab. `install.ps1` doesn't use the installer, so a source install keeps everything in the checkout (`target\release\warp-rpc.exe`).

### Build the installer yourself

Install [Inno Setup 6](https://jrsoftware.org/isinfo.php) (`winget install --id JRSoftware.InnoSetup -e`), then:

```powershell
.\build-installer.ps1 [-ClientId <id>]
```

The installer and its `.sha256` land in `dist\`. Without `-ClientId` the script uses the `WARP_RPC_CLIENT_ID` environment variable; with neither, the build has no built-in Application ID. The ID is never printed.

## Create a Discord application & upload assets

1. [Discord Developer Portal](https://discord.com/developers/applications) → **New Application**. The name you give it is what Discord shows after "Playing", so "Warp" works well.
2. Copy the **Application ID**
3. **Rich Presence → Art Assets**, upload with these keys (lowercase, extension stripped):
   * `warp`: large icon (PNG or JPEG, at least 512×512 recommended; `icon/warp.jpeg` is included)
   * `powershell`: small icon for PowerShell / pwsh
   * `bash`, `zsh`, `fish`: small shell icons (`icon/bash.png`, `icon/zsh.png` included)

New assets can take a few minutes to show up. Shells without an uploaded icon just get no small icon; the shell-to-icon mapping lives in `src/presence.rs`.

## Shell hooks

`warp-rpc` learns your current folder from `%LOCALAPPDATA%\warp_rpc\status.json`, which a small hook writes whenever you change folders. Without a hook it still works, but shows only the shell name and no folder or branch.

**PowerShell** (the installer's "Add the PowerShell hook" task and `install.ps1 -ProfileHook` do this): add to `$PROFILE`

```powershell
. "$env:LOCALAPPDATA\Programs\Warp Discord Presence\shell\warp_rpc.ps1"
```

(For a source install, use the path to `shell\warp_rpc.ps1` in your checkout.)

It wraps your existing prompt, so Warp's own prompt, oh-my-posh and starship keep working. If profiles are blocked, run `Set-ExecutionPolicy -Scope CurrentUser RemoteSigned`.

**Git Bash**: add to `~/.bashrc`

```bash
source "/c/Users/<you>/AppData/Local/Programs/Warp Discord Presence/shell/warp_rpc.bash"
```

**WSL**: same line in WSL's `~/.bashrc`, with the status file pointed at Windows first:

```bash
export RPC_STATUS_FILE="/mnt/c/Users/<you>/AppData/Local/warp_rpc/status.json"
source "/mnt/c/Users/<you>/AppData/Local/Programs/Warp Discord Presence/shell/warp_rpc.bash"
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

## Tray menu

`warp-rpc.exe` lives in the notification area. Right-click the icon:

* **Pause presence**: clears the card and stops updating until unchecked.
* **Folder**: *Full path*, *Folder name only* or *Hidden* for the folder shown on the card.
* **Show git branch**: show or hide the branch. Greyed out while Folder is *Hidden*, because the branch is hidden along with the folder.
* **Show shell**: show or hide the shell name (and its small icon).
* **Show timer**: show or hide the elapsed timer.
* **Show Warp button**: show or hide the Warp button.
* **Edit hidden folders…**: opens `settings.json` with the program associated with `.json` files, or Notepad if there is none. If the file doesn't exist yet, it is created with the defaults first (an empty `hidden_folders` list to fill in).
* **Restore default settings**: resets `settings.json` to the defaults and keeps the old file as `settings.json.bak`.
* **Open log**: opens `warp_rpc.log`.
* **Quit**: stops `warp-rpc`.

## Privacy settings (settings.json)

The tray saves your choices to `%APPDATA%\warp_rpc\settings.json`. You can also edit it by hand; it is re-read automatically.

The file is JSON, so a backslash must be doubled. Write Windows paths with `/` or `\\`: `"C:/clients/acme"` or `"C:\\clients\\acme"`, not `"C:\clients\acme"`.

If the file has errors (bad JSON, or it can't be read), it is never overwritten:

* If it is broken when `warp-rpc` starts, the presence stays **paused** until you fix it, so nothing you meant to hide is shown.
* If an edit breaks it later (for example an unescaped backslash in a folder path), the presence **pauses** until it is fixed, so a folder you were just adding is never shown by accident. A file that is only temporarily unreadable (locked by another program) keeps the last good settings.
* Either way the tray tooltip says *Warp Discord Presence (settings.json has errors)*, the log says why, and the tray menu won't save changes until the file is fixed.
* To start over, use **Restore default settings** in the tray menu: it resets the file to the defaults and keeps a copy of the old one as `settings.json.bak` next to it (an older `.bak` is overwritten). It works even while the file is broken.

| Key | Default | Meaning |
|---|---|---|
| `enabled` | `true` | `false` pauses presence |
| `folder` | `"full"` | `"full"`, `"name"` or `"hidden"` |
| `show_branch` | `true` | show the git branch |
| `show_shell` | `true` | show the shell name and icon |
| `show_timer` | `true` | show the elapsed timer |
| `show_button` | `true` | show the Warp button |
| `hidden_folders` | `[]` | folder patterns to hide (see below) |
| `hidden_text` | `"Working on something private"` | text shown instead of a hidden folder |

```json
{
  "folder": "name",
  "hidden_folders": ["~/work/*", "D:/company/secret"],
  "hidden_text": "Working on something private"
}
```

A pattern hides that folder **and everything inside it**. In a hidden folder the folder and branch are hidden while `hidden_text` is shown. Patterns use the same `~` and glob `*` syntax as focus rules; `[`, `{`, `?` and `*` are glob characters, so a folder name containing them needs them escaped (`[[]`, `[{]`, `[?]`, `[*]`).

Hidden folders always win over focus rules: in a hidden folder the card is the plain default card, and none of a matching rule's texts, images or buttons are used. Setting Folder to *Hidden* hides the git branch too.

## Run at login

The installer's "Start at login" task does this. From source, `install.ps1 -Autostart` builds the app (`cargo build --release --locked`), puts a shortcut in your Startup folder (`shell:startup`) that runs `target\release\warp-rpc.exe --client-id <id>`, and starts it right away. Leave out `-ClientId` to reuse the ID from the existing shortcut. No admin rights needed. It also stops a running copy first, including the old Python version.

* Log: `%LOCALAPPDATA%\warp_rpc\warp_rpc.log`
* Stop: **Quit** in the tray menu
* Remove a source install: `.\install.ps1 -Uninstall` removes only this checkout's profile line and Startup shortcut (your `%APPDATA%\warp_rpc` settings are kept)

## Configuration

| Setting | Where | Default |
|---|---|---|
| Application ID | `--client-id`, then `DISCORD_CLIENT_ID`, then the ID built into release builds | the built-in ID in release builds; otherwise required |
| Privacy and display switches | tray menu or `settings.json` | see above |
| Status file | `RPC_STATUS_FILE` | `%LOCALAPPDATA%\warp_rpc\status.json` |
| Focus rules | `FOCUS_CFG` | `%APPDATA%\warp_rpc\focus.json` |
| Warp process name(s) | `WARP_EXE_NAMES` (comma‑separated) | `warp.exe` |
| Poll interval | fixed | 5 s |

Buttons: max 2, http/https only. Discord rate‑limits updates, so `warp-rpc` sends a new card only when something changed (an unchanged card is also resent every 60 s).

## Troubleshooting

* **Shows "Playing Warp" with no details**: that's Game Detection. Remove Warp from Registered Games and restart Discord.
* **Log alternates `[+] Connected` and `[!] Error` every few seconds**: check the Application ID. Copy the *Application ID* (not the public key) from the Developer Portal.
* **No folder shown**: check the hook is loaded (`Get-Command Update-WarpRpcStatus`) and that `status.json` changes when you `cd`. Also check the tray's Folder setting isn't *Hidden*.
* **Icon missing**: the asset key must match exactly and be lowercase; allow a few minutes, then restart Discord.
* **Nothing happens at login**: check the log file above. Discord must be the desktop app, not the browser.
* **Tooltip says "settings.json has errors"**: fix the JSON (see [Privacy settings](#privacy-settings-settingsjson)); the log names the problem.
* **Debug**: quit the tray app, then run `& "$env:LOCALAPPDATA\Programs\Warp Discord Presence\warp-rpc.exe" --dry-run` (or `target\release\warp-rpc.exe --dry-run` for a source build) in a terminal to see exactly what would be sent (add `--once` for a single update).

## Project structure

```
├─ Cargo.toml, Cargo.lock
├─ src/
│  ├─ main.rs                 startup and command line
│  ├─ daemon.rs               presence loop and Discord connection
│  ├─ presence.rs             builds the card text
│  ├─ focus.rs                focus rules
│  ├─ settings.rs             settings.json
│  ├─ tray.rs                 tray icon and menu
│  ├─ procs.rs                Warp process detection
│  ├─ status.rs, git.rs       shell status file, git branch
│  ├─ paths.rs, logging.rs    file locations, log file
│  └─ single_instance.rs, win.rs   single-instance mutex, Win32 calls
├─ install.ps1                build, profile hook, autostart, uninstall
├─ build-installer.ps1        build the Inno Setup installer into dist\
├─ installer/                 Inno Setup script and its tests
├─ .github/workflows/         release workflow (draft release on version tags)
├─ shell/
│  ├─ warp_rpc.ps1            PowerShell status writer
│  └─ warp_rpc.bash           Git Bash / WSL status writer
├─ examples/focus.json
└─ icon/                      warp, bash, zsh asset images
```

## Security & TOS

* No client modification and no self‑botting; uses public desktop IPC.
* Avoid committing your Application ID; pass it on the command line or via env var. Release builds take their built-in ID from the `WARP_RPC_CLIENT_ID` repository secret, never from a file in the repo.

## License

MIT. See [LICENSE](./LICENSE).

## Acknowledgments

* Original macOS version by [NSTTivana](https://github.com/NSTTivana/Discord-Rich-Presence-Warp-Terminal-macOS)
* [`discord-rich-presence`](https://github.com/vionya/discord-rich-presence) and [`tray-icon`](https://github.com/tauri-apps/tray-icon) (the earlier Python version used `pypresence`, which is no longer needed)
