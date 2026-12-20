# Audio Config Manager — Agent Operations Guide

How to actually work on this repo without breaking things. Project knowledge lives in `memory.md`; this is the "how to build / test / run / avoid foot-guns" file.

## Scope & working directory

- **Work only inside this repository** — the user forbids going outside it. Treat everything else on the machine as read-only.
- The app is Windows-only. All terminal commands below use **bash (Git Bash)** — POSIX syntax (`mv`/`rm`), not `move`/`del`.
- The app is **100 % Rust**: native egui/eframe UI (`src-tauri/src/ui/`) and a COM/FFI audio engine. There is **no** `src/`, no `package.json`, no Node, no Tauri, no PowerShell script, no WebView.

## Build / test / deploy loop

```bash
# Rust tests (unit tests of the app binary + fakeaudio):
cd src-tauri && cargo test

# Clippy, zero-warning policy (matches CI):
cargo clippy --all-targets -- -D warnings

# Release build of the app (main exe only — fakeaudio is built separately, below):
cargo build --release --bin audio-config-manager

# Test helper build (needed before the routing hardware tests):
cargo build --release --bin fakeaudio

# Deploy (no installer): dist/ ships ONLY the main exe — the route CLI is a
# subcommand of it, and fakeaudio.exe is a dev/test helper that STAYS in
# target/release/. Never copy it into dist/.
cp -f "src-tauri/target/release/audio-config-manager.exe" "dist/Audio Config Manager.exe"

# Full release = ONE command (PowerShell): .\build-release.ps1 — stops running
# instances, builds fakeaudio + main exe, copies only the main exe into dist/,
# removes stale route.exe/fakeaudio.exe copies, verifies PE/GUI, runs cargo test.
```

## CRITICAL: zombie-process trap (already caused real confusion)

Windows keeps a process alive after its `.exe` is deleted/replaced, and then reports it as running from `D:\$RECYCLE.BIN\...` — these ghosts show the **old app** and made the user think "nothing works / still the old look". The real `dist` exe was fine all along.

**Always:**
1. Close any running instance **before** copying over/replacing the exe.
2. Check for running instances first: `tasklist //FO CSV 2>/dev/null | grep -iE "Audio Config|audio-config"` (both process names — see below).
3. Kill zombies by name if present. They lose nothing (the binary no longer exists as a file).

## Process names (grep / Get-Process / Stop-Process)

The process name depends on WHICH exe was launched:

| exe | `Get-Process -Name` | `tasklist` shows |
|---|---|---|
| `dist\Audio Config Manager.exe` (livré) | `Audio Config Manager` (**with spaces**) | `Audio Config Manager.exe` |
| `target\release\` / `target\debug\` `audio-config-manager.exe` | `audio-config-manager` | `audio-config-manager.exe` |
| `fakeaudio.exe` (test helper) | `fakeaudio` | `fakeaudio.exe` |

Gotcha: `Get-Process -Name 'audio-config-manager'` finds **nothing** when the user
launched the shipped `dist` exe — this already caused a false « app not running »
reading during verification. Always check **both** names:

```powershell
Get-Process -Name 'Audio Config Manager', 'audio-config-manager' -ErrorAction SilentlyContinue
Stop-Process  -Name 'Audio Config Manager', 'audio-config-manager' -Force -ErrorAction SilentlyContinue
```

- `tasklist` appends `.exe`, so grep both: `tasklist //FO CSV 2>/dev/null | grep -iE "Audio Config|audio-config"`.
- `build-release.ps1` step 0 already stops both app names **and** `fakeaudio` (with a dedicated warning).
- `grep -i "audio"` alone also matches `audiodg.exe` (Windows' own audio service) — don't confuse it with the app.

## Environment quirks (this machine)

- **The shell intermittently wedges/times out** on network and process-listing commands. Mitigate:
  - Use short `timeout_seconds` and retry.
  - Prefer writing small **script files** (`.ps1`) over huge heredocs — heredocs get mangled by bash escaping, especially `$`/backticks/backslashes.
  - When a `powershell -Command "..."` string is eating `$vars`, put the logic in a `.ps1` file instead.
- PowerShell on this box is often Windows PowerShell 5.1: `Set-Content -Encoding UTF8` writes a **BOM**. The Rust readers strip it.
- `route set` to an id outside the active device list is refused with `0x80070057` (E_INVALIDARG) — that's the OS guard, not a bug. A 0x80070032 refusal can appear in remote sessions; don't chase it as a bug.
- The first release build of the egui/wgpu stack takes a few minutes; later builds are incremental (~25 s).

## Live verification of the real exe

Use the computer tools (launch the exe with `computer_launch_app`, read the window with `computer_get_window_state`, click with `computer_run_steps` using window-local screenshot pixels, close with the process id via `taskkill`). The window is 1120×840; the title bar is native and not part of the egui screenshot (870 px tall).

- Sidebar navigation items (window-local pixels): Vue d'ensemble (84, 125), Profils (84, 176), Applications (96, 224), Paramètres (84, 274). A 300 ms pause between two clicks is needed.
- Esc closes the preview modal; the backdrop click does too.
- Screenshots for the README live in `docs/screens/` (`screenshot_out_file` on `computer_get_window_state`).
- Never confirm a real restore/save that touches the user's audio configuration while verifying. The preview modal can be opened and closed safely (file "Restaurer" buttons → modal → Esc).
- To change a route during a test, **always restore it afterward** (set back to system default) so you don't leave the user's audio configured differently. Verify the restore with a follow-up read.

## Route CLI (subcommand of the main exe) — quick sanity checks

The CLI lives inside the main binary: `Audio Config Manager.exe route …`.
Being a GUI-subsystem exe, it attaches the parent console (or allocates one)
before printing, so output shows up in cmd/PowerShell/Git Bash. From a shell:

```bash
"./dist/Audio Config Manager.exe" route sessions          # ● = currently playing
"./dist/Audio Config Manager.exe" route devices output
"./dist/Audio Config Manager.exe" route set <pid|name> output "<device-name-substring|system>"
"./dist/Audio Config Manager.exe" route get <pid|name>
```

## Hardware tests (`--ignored`)

```bash
# Read-only profile engine test (export + preview + empty/missing restore), no side effects:
cargo test --bin audio-config-manager -- --ignored live_profile_engine_round_trip

# Routing round trip (plays a WAV in-process via winmm — no PowerShell):
cargo test --bin audio-config-manager -- --ignored live_policy_round_trip

# Backend E2E with fakeaudio (set / clear / introuvable-guard):
cargo build --release --bin fakeaudio
cargo test --bin audio-config-manager -- --ignored --nocapture e2e_apps_view_set_clear_missing
```

Notes:
- `fakeaudio` opens a real WASAPI render session so it shows up as an active audio app.
- The introuvable sub-test SKIPs when the machine has no disabled device (Windows refuses routing to off-list ids with 0x80070057).
- `live_profile_engine_round_trip` never changes the audio configuration (it uses an empty profile and a missing default).

## Golden rules for editing

- Match existing conventions; verify a library is already used before adding one. Prefer raw FFI here — the project deliberately avoids pulling WASAPI crates.
- When touching `src-tauri/src/app_routing/`: every policy/COM op must run through `with_apartment`, and remember the double-`Result` flattening (`with_apartment(move || { ... Ok(..) })?`). Never call a `with_apartment` function inside another `with_apartment` closure.
- UI: `ui/mod.rs` holds `AudioConfigApp` + `UiMsg`; long actions run in `std::thread` via `send_later` and return a `UiMsg` drained in `drain_messages`; `service.rs` has no egui dependency. Widgets in `ui/widgets.rs` are custom-painted (`painter` + `Sense::click`), so text drawn with `painter.text` does not appear in the accessibility tree — keep real `ui.label`s for accessibility where easy.
- After editing: `cargo clippy --all-targets -- -D warnings` + `cargo test`, then rebuild (`.\build-release.ps1` or cargo + copy), relaunch and live-verify, then clean up scratch files and kill the test instance.
- **Never** run `git commit`/`push` unless explicitly asked. Leave changes uncommitted otherwise.

## Useful reference files

- `docs/ARCHITECTURE.md` — current architecture incl. UI, service layer, audio COM engine + CLI.
- `docs/SCHEMA.md` — profile JSON schema (incl. `applications` section).
- `memory.md` — the reverse-engineering facts (vtable slots, IIDs, device-id packing, COM init gotchas).
