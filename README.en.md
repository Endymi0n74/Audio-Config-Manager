# Audio Config Manager

[![Build status](https://github.com/Endymi0n74/Audio-Config-Manager/actions/workflows/build.yml/badge.svg)](https://github.com/Endymi0n74/Audio-Config-Manager/actions/workflows/build.yml)
[![Version](https://img.shields.io/badge/version-2.1.0-2ea44f?style=flat-square)](https://github.com/Endymi0n74/Audio-Config-Manager/releases/latest)
[![Download](https://img.shields.io/badge/Download-Windows-2ea44f?style=flat-square)](https://github.com/Endymi0n74/Audio-Config-Manager/releases/latest)

[🇫🇷 Français](README.md) · **🇬🇧 English**

Windows audio configuration management: default devices
(output/input), volumes and **per-application audio routing**, saved
in **JSON profiles**.

## Version 2.x — 100 % Rust

Version 2.0 is a **full rewrite of the application in Rust**.
Versions 2.0.1 and later add automatic updates from GitHub.
The interface is native (egui/eframe) and the audio engine talks directly
to Windows COM/FFI.

- **No more Tauri, no more WebView, no HTML/CSS/JS.**
- **No more PowerShell, no Node.js.**
- One portable executable, no runtime to install.

Version 1.x relied on Tauri and a web frontend. The business logic and the
profile format (JSON v3.1) are kept: profiles created with version 1.x
still work.

![Overview](docs/screens/overview.png)

## Features

- **Profiles**: back up and restore the default devices
  (output/input) and volumes; preview before restoring (missing device is
  flagged); JSON import/export; automatic backups (before restoring, at
  startup, on device change) with configurable retention. Device change
  detection is **event-native** (`IMMNotificationClient`, COM
  subscription): zero background process, instant detection.
- **Per-application routing**: list of active audio applications
  ("En lecture" badge), choose the output and input device of each
  application, via the internal Windows API (`AudioPolicyConfig`).
  Routes are saved in profiles and restored with them.
- **Overview**: default devices, volumes and device counts read
  **directly in COM**.
- **Settings**: profiles folder, backup before restore, save at startup,
  device watch, number of versions kept, interface theme.
- **Automatic updates**: checks at startup for new versions published on
  GitHub and offers to install them (Settings). The downloaded executable
  is checked (PE structure and expected Windows version). The new version
  must confirm its startup; otherwise the old one is restored automatically.
- **Native interface**: Mica, light/dark theme (System / Light / Dark),
  system accent color, toasts, egui window with no external dependency.

![Applications](docs/screens/apps.png)

## Download

Portable executable (no installation, no runtime to install) on the
[Releases](https://github.com/Endymi0n74/Audio-Config-Manager/releases) page —
Windows 10/11 only. Each release is built and published automatically by
GitHub Actions.

> The 2.0.0 release, published before automatic updates were added, cannot
> update itself. Download 2.1.0 (or later) to get updates: later versions
> update themselves from Settings → Mises à jour.

## Technologies

| Part | Choice |
|---|---|
| Language | Rust (edition 2021, `rust-version = "1.95"`) |
| Interface | egui / eframe 0.38, wgpu rendering |
| Audio engine | COM/WASAPI and `AudioPolicyConfig` in direct FFI (no external Windows crate) |
| File dialogs | `rfd` |
| Window backdrop | `window-vibrancy` (Mica, Windows 11) |

Configuration is stored in `%APPDATA%\Audio Config Manager\`
(`settings.json`, `debug.log` log). Profiles are JSON v3.1 files in the
chosen folder (default: `Documents\Audio Profiles`).

## Build

Windows only, with [Rust](https://rustup.rs/) 1.95+ (MSVC target) and the
Visual Studio build tools:

```powershell
cd src-tauri
cargo run --release --bin audio-config-manager   # development
cd ..
.\build-release.ps1                              # release build — one command
```

The release script builds the executable, copies it to `dist\`, checks that
it is a GUI executable, and runs the Rust tests.

Tests and lint:

```powershell
cd src-tauri
cargo test
cargo clippy --all-targets -- -D warnings
```

Optional hardware tests (`--ignored`) check profiles and routing on the real
machine; see [docs/BUILD.md](docs/BUILD.md).

## Routing debug CLI

The `route` CLI is a subcommand of the main binary:

```powershell
"Audio Config Manager.exe" route sessions
"Audio Config Manager.exe" route devices [output|input]
"Audio Config Manager.exe" route get <pid|name>
"Audio Config Manager.exe" route set <pid|name> <output|input> <device|system>
```

## Known limitations

- Per-application routing cannot be persisted in a remote session (RDP /
  redirected audio): Windows returns an error that the application reports.
  In a local session, the route applies as in the Windows settings.
- Windows refuses to route an application to a device that is not active
  (disabled or unplugged).

## Documentation

- [Architecture](docs/ARCHITECTURE.md) · [Profile format](docs/SCHEMA.md) · [Build](docs/BUILD.md)
