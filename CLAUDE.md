# CLAUDE.md

Guidance for working in this repo. The project is a single Rust tray app, `warp-rpc.exe`.

## Project rules

- Never commit the Discord Application ID. It lives only in the Startup shortcut's arguments, `--client-id`, `DISCORD_CLIENT_ID`, and, for the built-in default, the build-time env var `WARP_RPC_CLIENT_ID` (the repo secret of the same name in CI).
- Keep NSTTivana's credit in README.md and keep the MIT LICENSE.
- Windows 11 with a GBK system code page. Read and write every text file as UTF-8 explicitly, and accept a BOM on read.
- File locations and formats are a contract with the shell hooks. Don't change them:
  - `%LOCALAPPDATA%\warp_rpc\status.json` contains `{"cwd","shell","ts"}`.
  - `%APPDATA%\warp_rpc\focus.json` and `settings.json` hold the user's rules and settings.
  - `%LOCALAPPDATA%\warp_rpc\warp_rpc.log` is the log.
- The single-instance mutex is `Local\warp_discord_presence`, the same name the Python version uses, so the two never run at once.
- `warp-svc.exe` (Cloudflare WARP) must never count as Warp.
- Commits carry no Claude attribution.

## Releasing

1. Bump `version` in `Cargo.toml`, run `cargo build` (it updates `Cargo.lock`, which the workflow's `--locked` steps need) and commit both files.
2. `git tag vX.Y.Z && git push origin vX.Y.Z`. The tag must equal the Cargo version, or the workflow fails.
3. `.github/workflows/release.yml` tests, builds the installer and drafts the release. Review the draft on GitHub and publish it.
4. The repo secret `WARP_RPC_CLIENT_ID` must be set (`gh secret set WARP_RPC_CLIENT_ID`). Without it a tag build fails; a manual `workflow_dispatch` run only warns and builds without a built-in Application ID. Never commit it.

## Toolchain and manifest

- Rust stable (1.100, `x86_64-pc-windows-msvc`), `edition = "2024"`. Set `rust-version` so the minimum supported Rust version is explicit.
- Commit `Cargo.lock`, because this is an application. Build installs with `cargo build --release --locked`.
- Put lints in `Cargo.toml`, not in `#![deny]` attributes spread around the code. `clippy.toml` can only tune lints; it can't set their levels.

```toml
[lints.rust]
unsafe_code = "deny"          # allowed only in the module that wraps Win32 calls (see Unsafe below)
missing_debug_implementations = "warn"

[lints.clippy]
pedantic = { level = "warn", priority = -1 }   # the group comes first so single lints can override it
module_name_repetitions = "allow"
must_use_candidate = "allow"
unwrap_used = "warn"
expect_used = "allow"          # expect("why") is fine for real invariants

[profile.release]
lto = true
codegen-units = 1
strip = true
panic = "abort"                # a tray app has no use for unwinding
```

- Before every commit, run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test`. All three must pass.
- To silence a lint, use `#[expect(clippy::x, reason = "...")]` rather than `#[allow]`. `expect` warns once the reason no longer applies.

## Code structure

- Put one responsibility in each module, in small files: `paths`, `logging`, `status`, `git`, `settings`, `focus`, `presence`, `procs`, `daemon`, `tray` and `single_instance`.
- Keep the core pure and the edges thin:
  - The code that decides what the card says (`presence`, `focus`, `settings` parsing, `procs::classify`, `daemon::next_action`) does no I/O and is fully unit-tested.
  - Only `daemon` talks to Discord, and only `tray` and `single_instance` touch Win32.
  - Pass the clock (`now: i64`) and the home directory in as arguments, so tests never depend on the real time or the real user.
- Tests go in a `#[cfg(test)] mod tests` at the bottom of each file. Use the `tempfile` dev-dependency for filesystem tests. Don't write tests that only restate a constant.
- Name things the Rust way: `snake_case` functions, `CamelCase` types, conversion methods prefixed `as_`/`to_`/`into_`, and no `get_` prefix on getters.
- Derive `Debug` on every type, plus `Clone`, `PartialEq` and `Default` where they make sense. `Card` needs `PartialEq` so unchanged cards aren't resent.
- Don't use bare `bool` arguments where the meaning is unclear. Use an enum such as `FolderMode::{Full, Name, Hidden}`.
- Each module starts with a one-line `//!` doc comment. Each public function has a short first doc sentence of about 15 words. Comments explain why, not what.

## Errors, panics and logging

- This is an application, so use `anyhow::Result` with `.context("...")` at the I/O edges. Don't define a hierarchy of error types. If one module truly needs callers to match on variants, give it a small `thiserror` enum.
- A panic means a bug. Never panic on bad user input, missing files or Discord going away: log the problem and carry on with the last good state.
  - Prefer `expect("reason")` to `unwrap()`.
  - The only places that may panic are startup invariants and a poisoned `Mutex`, where `lock().expect("settings lock poisoned")` is fine.
- Log through the `log` facade to the rotating file. Lines look like `HH:MM:SS message` and keep the Python `[*] / [+] / [!]` prefixes. Never use `println!` or `dbg!`, except for `--dry-run` output.
- Log state changes once, not on every 5-second tick.
- Never log the Application ID, the webhook or any other secret.

## Unsafe and Windows

- `#![windows_subsystem = "windows"]` goes in `main.rs` so no console window appears. For `--dry-run`, call `AttachConsole(ATTACH_PARENT_PROCESS)` so the output reaches the terminal.
- Only use unsafe for Win32 FFI (the mutex, `AttachConsole` and `ShellExecuteW`). Keep each call in a small safe wrapper function with a `// SAFETY:` comment. Never use unsafe to get around `Send` or `Sync`.
- Turn on only the `windows` crate features that are needed, such as `Win32_Foundation`, `Win32_System_Threading`, `Win32_System_Console` and `Win32_UI_Shell`. Every extra feature adds to build time.

## Crate reference (versions checked 2026-12-19)

Check signatures against the crate source in `~/.cargo/registry/src/*/` or `cargo doc --open`. Don't rely on memory: these crates change their APIs between minor versions.

**discord-rich-presence 1.1.0.** Talks to Discord over `\\?\pipe\discord-ipc-N`. It's synchronous and all methods take `&mut self`. `new` returns `Self`, not a `Result`. The error type is `discord_rich_presence::error::Error`, a `thiserror` enum.

```rust
use discord_rich_presence::{activity::{Activity, Assets, Button, Timestamps}, DiscordIpc, DiscordIpcClient};

let mut client = DiscordIpcClient::new(client_id);   // the DiscordIpc trait must be in scope
client.connect()?;
client.set_activity(
    Activity::new()
        .details("command line")
        .state("Using POWERSHELL • On Warp • C:\\projects • git:main")   // Discord caps this at 128 chars
        .assets(Assets::new().large_image("warp").large_text("Warp Terminal")
            .small_image("powershell").small_text("POWERSHELL"))
        .timestamps(Timestamps::new().start(started_unix_secs))
        .buttons(vec![Button::new("Warp", "https://warp.dev")]),           // max 2; label 1-32 chars
)?;
client.clear_activity()?;    // on pause, or when Warp closes
client.close()?;             // on any error: drop the client and connect again on the next tick
```

**tray-icon 0.28.0** (menus come from `muda` 0.22) **with winit 0.30.x.** Use winit 0.30, not 0.31, which is still a beta.

- The tray icon and the menu items are `!Send`. Create them on the main thread, inside the winit event loop, at `StartCause::Init`.
- Menu callbacks run on another thread, so forward them into the loop through an `EventLoopProxy`.
- `MenuEvent` has `pub id: MenuId`. Compare it with `item.id()`.

```rust
use tray_icon::{Icon, TrayIconBuilder, menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu}};

enum UserEvent { Menu(MenuEvent), SettingsChanged }

let event_loop = winit::event_loop::EventLoop::<UserEvent>::with_user_event().build()?;
let proxy = event_loop.create_proxy();
MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e| { let _ = proxy.send_event(UserEvent::Menu(e)); })));

// inside ApplicationHandler::new_events when cause == StartCause::Init:
let pause = CheckMenuItem::new("Pause presence", true, !settings.enabled, None); // (text, enabled, checked, accel)
let folder = Submenu::new("Folder", true);
folder.append(&full_path_item)?;                  // append(&dyn IsMenuItem) -> muda::Result<()>
let menu = Menu::new();
menu.append(&pause)?;
menu.append(&folder)?;
menu.append(&PredefinedMenuItem::separator())?;
let rgba = image::load_from_memory(include_bytes!("../icon/warp.jpeg"))?.into_rgba8();
let (w, h) = rgba.dimensions();
let tray = TrayIconBuilder::new()
    .with_menu(Box::new(menu))
    .with_tooltip("Warp Discord Presence")
    .with_icon(Icon::from_rgba(rgba.into_raw(), w, h)?)
    .build()?;                                    // keep `tray` alive: dropping it removes the icon

// in user_event:
if ev.id == *pause.id() { /* pause.is_checked() now holds the new state */ }
pause.set_checked(false);                         // resync after settings.json is edited by hand
```

**Others:**
- `sysinfo` 0.40: process name, pid and parent pid. Refresh only processes, not CPU or disks.
- `globset` 0.4: build with `GlobBuilder::new(p).case_insensitive(true)`. Convert `\` to `/` on both sides first.
- `serde`/`serde_json` 1: put `#[serde(default)]` on `Settings`, so missing keys take their defaults.
- `chrono` 0.4: local `HH:MM:SS` timestamps in the log.
- `image` 0.25 with `default-features = false, features = ["jpeg"]`.
- `clap` 4 (derive): the `--client-id`, `--dry-run` and `--once` flags.
- `windows` 0.101: Win32 calls.
- `anyhow` 1 and `thiserror` 2 for errors, plus `tempfile` 3 as a dev-dependency.

## Patterns to follow

- **Shared settings:** `Arc<Mutex<Settings>>` is shared between the tray thread and the presence thread. Hold the lock only long enough to clone the settings out, and never across Discord I/O.
- **Settings file:** write it atomically (write `settings.json.tmp`, then rename over the original). If the file has bad JSON, keep the last good settings and leave the file alone.
- **Don't resend unchanged cards:** keep the last sent `Card`. When the connection drops, reset it to `None` so the card is resent after reconnecting.
- **Privacy is applied last:** a focus rule never overrides a hidden folder or branch.

## References

- Rust API Guidelines checklist: https://rust-lang.github.io/api-guidelines/checklist.html
- Microsoft Pragmatic Rust Guidelines: https://microsoft.github.io/rust-guidelines/ (M-APP-ERROR, M-PANIC-IS-STOP, M-PANIC-MESSAGE, M-UNSAFE, M-LINT-OVERRIDE-EXPECT, M-FIRST-DOC-SENTENCE)
- Cargo `[lints]` table: https://doc.rust-lang.org/cargo/reference/lints.html
- Clippy lint groups: https://doc.rust-lang.org/clippy/
- tray-icon: https://docs.rs/tray-icon (winit example: https://github.com/tauri-apps/tray-icon/blob/dev/examples/winit.rs)
- discord-rich-presence: https://docs.rs/discord-rich-presence
