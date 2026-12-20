# Audio Config Manager

[![Build status](https://github.com/Endymi0n74/Audio-Config-Manager/actions/workflows/build.yml/badge.svg)](https://github.com/Endymi0n74/Audio-Config-Manager/actions/workflows/build.yml)
[![Télécharger](https://img.shields.io/badge/T%C3%A9l%C3%A9charger-Windows-2ea44f?style=flat-square)](https://github.com/Endymi0n74/Audio-Config-Manager/releases/latest)

[🇫🇷 Français](README.md) · **🇬🇧 English**

Windows audio configuration management: default devices
(output/input), volumes and **per-application audio routing**, saved
in **JSON profiles**.

A **100 % Rust** application: native interface (egui/eframe), audio engine
in direct COM/FFI — no PowerShell, no WebView, no embedded browser.

![Overview](docs/screens/overview.png)

## Features

- **Profiles**: back up and restore the default devices
  (output/input) and volumes; preview before restoring; JSON
  import/export; automatic backups (before restoring, at startup, on
  device change) with retention. Change detection is
  **event-native** (`IMMNotificationClient`, COM subscription): zero
  background process, instant detection.
- **Per-application routing**: choose the output and input device of
  each application (e.g. *Xbox → another sound card*), via the
  internal Windows API (`AudioPolicyConfig`).
- **Overview**: defaults, volumes and device counts read
  **directly in COM** in ~10 ms.
- **Native interface**: Mica, automatic or forced light/dark theme
  (System / Light / Dark in Settings), system accent color, egui window
  with no external dependency.

![Applications](docs/screens/apps.png)

## Download

Portable executable (no installation, no runtime to install) on the
[Releases](https://github.com/Endymi0n74/Audio-Config-Manager/releases) page —
Windows 10/11 only. Each release is built and published automatically by
GitHub Actions.

## Build

Windows only, with [Rust](https://rustup.rs/) 1.95+:

```powershell
cd src-tauri
cargo run --release       # development
cd ..
.\build-release.ps1       # release build — one command
```

The routing debug CLI is a subcommand of the main binary:
`"Audio Config Manager.exe" route sessions|devices|get|set`.

## Documentation

- [Architecture](docs/ARCHITECTURE.md) · [Profile format](docs/SCHEMA.md) · [Build](docs/BUILD.md)
