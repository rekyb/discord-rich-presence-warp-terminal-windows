#!/usr/bin/env python3
"""Discord Rich Presence for Warp Terminal on Windows."""
import argparse, ctypes, fnmatch, json, logging, os, sys, time
from logging.handlers import RotatingFileHandler
from pathlib import Path

import psutil
from pypresence import Presence, exceptions

# ------------------ CONFIG ------------------
LOCAL_DIR   = Path(os.environ.get("LOCALAPPDATA", Path.home() / "AppData" / "Local")) / "warp_rpc"
ROAMING_DIR = Path(os.environ.get("APPDATA", Path.home() / "AppData" / "Roaming")) / "warp_rpc"

CLIENT_ID   = os.environ.get("DISCORD_CLIENT_ID", "YOUR_DISCORD_APP_ID")
ASSET_LARGE = "warp"
STATUS_FILE = Path(os.environ.get("RPC_STATUS_FILE", LOCAL_DIR / "status.json"))
FOCUS_CFG   = Path(os.environ.get("FOCUS_CFG", ROAMING_DIR / "focus.json"))
LOG_FILE    = LOCAL_DIR / "warp_rpc.log"
CHECK_EVERY = 5

# Exact process names only: Cloudflare WARP runs as warp-svc.exe / "Cloudflare WARP.exe".
WARP_EXE_NAMES = {n.strip().lower() for n in
                  os.environ.get("WARP_EXE_NAMES", "warp.exe").split(",") if n.strip()}
DISCORD_EXE_NAMES = {"discord.exe", "discordptb.exe", "discordcanary.exe", "discorddevelopment.exe"}

# Shell process name -> label shown in Discord
SHELLS = {"powershell.exe": "powershell", "pwsh.exe": "pwsh", "cmd.exe": "cmd",
          "bash.exe": "bash", "zsh.exe": "zsh", "fish.exe": "fish",
          "nu.exe": "nu", "wsl.exe": "wsl"}
# Shell label -> small image asset key in your Discord app (only shown if mapped here)
SMALL_IMAGES = {"powershell": "powershell", "pwsh": "powershell",
                "bash": "bash", "zsh": "zsh", "fish": "fish"}
# --------------------------------------------

log = logging.getLogger("warp_rpc")


def setup_logging():
    LOCAL_DIR.mkdir(parents=True, exist_ok=True)
    fmt = logging.Formatter("%(asctime)s %(message)s", "%H:%M:%S")
    fh = RotatingFileHandler(LOG_FILE, maxBytes=512_000, backupCount=1, encoding="utf-8")
    fh.setFormatter(fmt); log.addHandler(fh)
    if sys.stdout is not None:  # None under pythonw.exe
        try: sys.stdout.reconfigure(errors="replace")  # non-UTF-8 code pages (e.g. GBK) when piped
        except Exception: pass
        sh = logging.StreamHandler(sys.stdout); sh.setFormatter(fmt); log.addHandler(sh)
    log.setLevel(logging.INFO)


def single_instance() -> bool:
    """Named mutex so autostart + a manual run don't fight over the presence."""
    k32 = ctypes.windll.kernel32
    single_instance.handle = k32.CreateMutexW(None, False, "Local\\warp_discord_presence")
    return k32.GetLastError() != 183  # ERROR_ALREADY_EXISTS


def shorten_path(path: str) -> str:
    home = str(Path.home())
    if os.path.normcase(path).startswith(os.path.normcase(home)):
        path = "~" + path[len(home):]
    return path if len(path) <= 40 else "…" + path[-39:]


_last_status = {}
def read_status() -> dict:
    """Keep the last good status if the shell is mid-write."""
    global _last_status
    try:
        with open(STATUS_FILE, "r", encoding="utf-8-sig") as f:
            _last_status = json.load(f)
    except FileNotFoundError:
        _last_status = {}
    except Exception:
        pass
    return _last_status


def load_focus_rules():
    try:
        with open(FOCUS_CFG, "r", encoding="utf-8-sig") as f:
            return json.load(f).get("rules", [])
    except FileNotFoundError:
        return []
    except Exception as e:
        log.info(f"[!] Bad focus config {FOCUS_CFG}: {e}")
        return []


def match_focus_rule(cwd: str, rules):
    # fnmatch normcases both sides on Windows: case-insensitive, / and \ equivalent.
    if not cwd: return None
    for r in rules:
        for pat in r.get("match", []):
            if fnmatch.fnmatch(cwd, os.path.expanduser(pat)):
                return r
    return None


def git_branch(cwd: str) -> str:
    """Read the branch from .git/HEAD (handles worktrees/submodules and detached HEAD)."""
    if not cwd: return ""
    try:
        p = Path(cwd)
        for d in (p, *p.parents):
            g = d / ".git"
            if g.is_dir():
                head = g / "HEAD"
            elif g.is_file():
                gitdir = g.read_text(encoding="utf-8").strip().removeprefix("gitdir:").strip()
                head = (d / gitdir) / "HEAD"
            else:
                continue
            ref = head.read_text(encoding="utf-8").strip()
            return ref.removeprefix("ref: refs/heads/") if ref.startswith("ref:") else ref[:7]
    except OSError:
        pass
    return ""


def scan_processes():
    """One pass over the process list: (discord_up, warp_up, shell_under_warp)."""
    discord_up, warp_pids, procs = False, set(), []
    for p in psutil.process_iter(["pid", "ppid", "name"]):
        name = (p.info.get("name") or "").lower()
        if name in DISCORD_EXE_NAMES: discord_up = True
        if name in WARP_EXE_NAMES: warp_pids.add(p.info["pid"])
        procs.append((p.info["pid"], p.info.get("ppid"), name))
    shell = ""
    if warp_pids:
        for pid, ppid, name in procs:
            if ppid in warp_pids and name in SHELLS:
                shell = SHELLS[name]; break
    return discord_up, bool(warp_pids), shell


class State:
    started = int(time.time())
    last_key = None


def build_presence(state: State, detected_shell: str) -> dict:
    st = read_status()
    cwd = st.get("cwd") or ""
    branch = git_branch(cwd) or st.get("branch") or ""
    shell = (st.get("shell") or detected_shell or "").lower()

    parts = [f"Using {shell.upper()}" if shell else None, "On Warp"]
    if cwd:    parts.append(shorten_path(cwd))
    if branch: parts.append(f"git:{branch}")
    args = dict(
        details="command line", state=" • ".join(p for p in parts if p),
        large_image=ASSET_LARGE, large_text="Warp Terminal",
        buttons=[{"label": "Warp", "url": "https://warp.dev"}],
    )
    if shell in SMALL_IMAGES:
        args.update(small_image=SMALL_IMAGES[shell], small_text=shell.upper())

    rule = match_focus_rule(cwd, load_focus_rules())
    if rule:
        fmt = {"cwd": cwd, "cwd_short": shorten_path(cwd), "branch": branch, "shell": shell.upper()}
        if rule.get("details"):     args["details"] = rule["details"].format(**fmt)
        if rule.get("state"):       args["state"]   = rule["state"].format(**fmt)
        if rule.get("large_image"): args["large_image"] = rule["large_image"]
        if rule.get("large_text"):  args["large_text"]  = rule["large_text"]
        if rule.get("small_image"):
            args["small_image"] = rule["small_image"]
            args["small_text"]  = rule.get("small_text", fmt["shell"])
        if rule.get("buttons"):     args["buttons"] = rule["buttons"][:2]
        key = f"FOCUS:{rule.get('name', '')}|{cwd}|{branch}"
        if key != state.last_key and rule.get("reset_timer_on_enter", False):
            state.started = int(time.time())
    else:
        key = f"NORMAL|{cwd}|{branch}"
        if key != state.last_key:
            state.started = int(time.time())
    state.last_key = key
    args["start"] = state.started
    return args


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--client-id", default=CLIENT_ID, help="Discord Application ID (or set DISCORD_CLIENT_ID)")
    ap.add_argument("--dry-run", action="store_true", help="print the presence instead of sending it to Discord")
    ap.add_argument("--once", action="store_true", help="run a single iteration and exit (with --dry-run)")
    opts = ap.parse_args()

    setup_logging()
    if not opts.dry_run:
        if not opts.client_id.isdigit():
            log.info("[!] Set your Discord Application ID: --client-id 123... or DISCORD_CLIENT_ID")
            return 2
        if not single_instance():
            log.info("[!] Already running, exiting")
            return 0

    rpc, state, last_sent = None, State(), None
    log.info(f"[*] Status file: {STATUS_FILE}")
    log.info(f"[*] Focus config: {FOCUS_CFG}")

    def drop():
        nonlocal rpc, last_sent
        try:
            if rpc: rpc.close()
        except Exception:
            pass
        rpc, last_sent = None, None

    while True:
        discord_up, warp_up, shell = scan_processes()

        if opts.dry_run:
            args = build_presence(state, shell) if warp_up else None
            log.info(f"[dry-run] discord={discord_up} warp={warp_up} -> {args}")
            if opts.once: return 0
            time.sleep(CHECK_EVERY); continue

        if not discord_up:
            if rpc: log.info("[!] Discord closed, disconnecting RPC")
            drop(); time.sleep(CHECK_EVERY); continue

        if rpc is None:
            try:
                rpc = Presence(opts.client_id); rpc.connect()
                log.info("[+] Connected to Discord RPC")
            except exceptions.InvalidID:
                log.info(f"[!] Discord rejected Application ID {opts.client_id}; check it in the Developer Portal")
                drop(); return 1
            except Exception as e:
                log.info(f"[!] Connect failed: {e!r}"); rpc = None
                time.sleep(CHECK_EVERY); continue

        try:
            if warp_up:
                args = build_presence(state, shell)
                if args != last_sent:  # Discord rate-limits updates; only send changes
                    rpc.update(**args); last_sent = args
                    log.info(f"[*] Updated: {args['details']} | {args['state']}")
            elif last_sent != "cleared":
                rpc.clear(); last_sent = "cleared"
                log.info("[*] Cleared presence (Warp not running)")
        except exceptions.PipeClosed:
            log.info("[!] Pipe closed, reconnecting..."); drop()
        except Exception as e:
            log.info(f"[!] Error: {e!r}"); drop()

        time.sleep(CHECK_EVERY)


if __name__ == "__main__":
    sys.exit(main())
