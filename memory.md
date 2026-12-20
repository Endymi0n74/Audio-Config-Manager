# Audio Config Manager — Project Memory

Persistent knowledge about this repo. Keep this up to date when you learn something new. Companion files: `agents.md` (how to work on the repo), `docs/ARCHITECTURE.md` + `docs/SCHEMA.md` (current architecture & profile format).

## What this app is

A Windows-only desktop app for managing audio device configuration (default playback/recording devices, volumes, and **per-application audio routing** — e.g. "Xbox → another sound card"). Since **v2.0.0** it is **100 % Rust**: native interface with **eframe/egui 0.38** (wgpu renderer) and the audio engine in direct COM/FFI. **No Tauri, no WebView, no HTML/CSS/JS, no PowerShell, no AudioDeviceCmdlets, no Node.**

## Layout

- `src-tauri/` — the whole app (single Rust package `audio-config-manager`, version 2.0.0).
  - `src/main.rs` — entry point: `route` subcommand → `route_cli`, else `eframe::run_native` (window 1120×840, min 1000×720, icon from `icons/128x128.png`, `with_transparent(appearance::transparency_allowed())`). `#![windows_subsystem = "windows"]` + PE subsystem test.
  - `src/ui/` — native interface:
    - `mod.rs` — `AudioConfigApp` (state, `View` enum, `FlowKey`, `SettingsForm`, `PreviewState`, `Toast`, `UiMsg`), `eframe::App` impl (`fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame)` in egui 0.38 — not `update`), sidebar, toasts (`egui::Area`), modals (`egui::Modal::new(Id::unique(...))`), `drain_messages`, `send_later` (spawns thread + mpsc `UiMsg` + `ctx.request_repaint()`), default-device watch hook, auto-save at startup.
    - `views.rs` — the 4 views (Vue d'ensemble, Profils, Applications, Paramètres), actions `start_save/start_import/start_restore/start_delete/start_choose_folder/start_save_settings/start_open_folder/open_preview`, preview + confirm modals.
    - `theme.rs` — Fluent palette from Windows theme + accent (`Palette::build(dark, accent, backdrop)`), fonts (Segoe UI + Segoe UI Semibold from `C:\Windows\Fonts`, egui fallback).
    - `widgets.rs` — custom-painted Fluent widgets: `button` (Primary/Ghost/Danger/DangerGhost), `switch`, `chip`, `status_bar`, `nav_item`, `action_card`, `paint_icon` (vector icons), `truncate_to_width`.
  - `src/service.rs` — UI-free operations shared by the UI and the watch thread: `overview`, `save_profile_to`, `preview_profile`, `restore_profile`, `restore_message`, `delete_profile`, `import_profile_from`, `app_sessions`, `set_app_route`, `profiles_folder`, `set_profiles_folder`, `open_profiles_folder`, `update_settings`, `create_auto_backup`, `default_profile_name`, result types (`PreviewResult`, `AppSessionsResult`, `ProfilesFolder`, `DeviceRef`). Save/import/restore/delete return `Result<String, String>` (display message).
  - `src/audio_config.rs` — **profile engine in pure Rust** (replaces the old PowerShell script): `ProfileDevice`/`ProfileMetadata`/`ProfileAudio` (serde, v3.1 key names), `export_profile(path)`, `preview_profile(path)`, `restore_profile(path)`, `read_profile` (UTF-8 BOM tolerated), `PreviewInfo`, `RestoreInfo`. Capture/apply go through `app_routing::{capture_audio_state, apply_audio_state}`.
  - `src/app_routing/` — **per-application routing + audio COM engine**, pure Rust FFI: `ffi.rs` (GUID/HSTRING/COM/apartment thread/AudioPolicyConfig factory), `devices.rs` (WASAPI enumeration, packed IDs, friendly names, overview COM, **audio state capture/apply for profiles**), `sessions.rs` (active audio sessions), `profile_apps.rs` (profile `applications` section + export/preview/restore), `watch.rs` (event-driven default-device watch). `mod.rs` re-exports the public API.
  - `src/appearance.rs` — `is_light_theme()` (`AppsUseLightTheme`), `transparency_allowed()` (not RDP + `EnableTransparency` ≠ 0), `apply_mica<W: HasWindowHandle>(window, dark)` via `window-vibrancy 0.6.0` (`raw-window-handle 0.6`), `system_accent_color()` (`HKCU\…\DWM\AccentColor` then `Personalize\SystemAccentColor`, `#rrggbb`).
  - `src/settings.rs`, `src/profiles.rs` — settings JSON (`ThemePreference` system/light/dark, serde defaults on every field but `profilesFolder`) + profile listing/retention. `profiles::temp_dir` (tests only) returns a RAII `TempDir` that deletes itself on `Drop` (no more `%TEMP%\acm-*` leaks).
  - `src/route_cli.rs` — **CLI debug subcommand** of the main exe: `Audio Config Manager.exe route sessions|devices|get|set`. Reuses `app_routing` directly. Since the exe is GUI-subsystem, `attach_console()` (AttachConsole parent / AllocConsole, then CONOUT$/CONIN$ redirection) must run before any print.
  - `src/logging.rs` — `debug.log` in `%APPDATA%\Audio Config Manager\`; `eprintln` in debug builds.
  - `src/bin/fakeaudio.rs` — dev/test helper (opens a real WASAPI render session); not shipped.
  - `build.rs` — Windows resources via `winresource 0.1` (icon `icons/icon.ico`, FileDescription/ProductName "Audio Config Manager", FileVersion/ProductVersion from `CARGO_PKG_VERSION`); failure only warns (no `rc.exe`).
  - `Cargo.toml` deps: `eframe = "0.38"` (features `system_fonts`, `accesskit`…), `serde`, `serde_json`, `chrono`, `rfd = "0.18"`, `image = "0.25"` (png), `window-vibrancy = "0.6.0"`, `raw-window-handle = "0.6"`, build-dep `winresource = "0.1"`. `rust-version` must be **1.95** (egui 0.38 MSRV). Release profile: thin LTO, `opt-level = "s"`, `codegen-units = 1`, `strip = true`; exe ≈ 9.2 MB.
- `dist/` — shipped binary: **only** `Audio Config Manager.exe` (route CLI is a subcommand; `fakeaudio.exe` stays in `target/release/`).
- **Build release = one command: `.\build-release.ps1`** — stops running instances (names `Audio Config Manager` and `audio-config-manager`) and `fakeaudio`, builds `fakeaudio` then `audio-config-manager` in release, copies only the main exe into `dist/` (removes stale `route.exe`/`fakeaudio.exe`), verifies PE signature + GUI subsystem (2), runs `cargo test`. No npm/tauri anymore.
- `docs/screens/` — README screenshots (new native UI, 1120×870 PNGs: overview, profiles, apps, settings).
- Removed in 2.0.0: `src/` (HTML/CSS/JS), `e2e/`, `package*.json`, `node_modules/`, `src-tauri/{tauri.conf.json, capabilities/, audio-config-manager.ps1, src/ps.rs, src/commands.rs, gen/}`. `.gitignore` keeps `.freebuff/`, `src-tauri/target/`, `dist/`, `*.log`.

## egui 0.38 / eframe API notes (verified against crate sources)

- `eframe::App` requires `fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame)` (plus optional `clear_color`). `eframe` re-exports `egui`.
- `CreationContext` implements `HasWindowHandle` → pass `cc` to `appearance::apply_mica(cc, dark)`.
- 0.38 unified panels take `&mut Ui`: `egui::Panel::left(id)/right(id)/top(id)/bottom(id).exact_size(f).resizable(false).show_separator_line(false).frame(frame).show(ui, |ui| …)`; `CentralPanel::default().frame(..).show(ui, …)`.
- `egui::Modal::new(Id).backdrop_color(..).frame(..).show(ctx, |ui| …)` → `ModalResponse::should_close()`; `egui::Id::new` is deprecated → use `Id::unique("…")` for app-global ids.
- `Frame::new()`, `Margin::symmetric(i8, i8)`, `CornerRadius::same(u8)`, `Painter::rect_stroke(rect, radius, stroke, StrokeKind::Inside)`.
- `FontData::from_owned(Vec<u8>)` stored as `Arc<FontData>` in `ctx.set_fonts(FontDefinitions { font_data: BTreeMap<String, Arc<FontData>>, families: BTreeMap<FontFamily, Vec<String>> })`; register custom families (`semibold`) + fallback to Proportional.
- `ComboBox::from_id_salt((…)).width(f).selected_text(..).show_ui(ui, |ui| …)`; `DragValue::new(&mut u32).range(0..=999)`; `Label::wrap()` (no arg).
- Clippy `-D warnings`: build `egui::Style` with struct literal + `..Default::default()` (not field reassign), avoid `Id::new`.
- Accessibility: `ui.label(...)` produces UIA Text rows; custom-painted widgets now call `response.widget_info(...)` (`Role::Button`/`CheckBox`, labels, selected state) through `widgets::a11y` and draw a focus ring when `response.has_focus()`. egui 0.38 already turns Enter/Space on a focused `Sense::click()` widget and AccessKit `Click` into `Response::clicked()` (`FAKE_PRIMARY_CLICKED`). In the UIA tree the custom widgets now appear as named Buttons (e.g. « Applications » [selected=true], « Sauvegarder un profil »).
- `truncate_to_width` uses a binary search over char prefixes (one galley per probe, ~log n) instead of popping one char at a time.

## UI behaviour

- Sidebar 232 px; badge « ● Prêt / ● Indisponible / ● Vérification… » (from `overview` presence); 4 views; global status bar; toasts top-right (5 s, fade); modals preview + delete confirm (`should_close()` on Esc/backdrop).
- `busy` counter disables actions while a job runs; `apps_loading_at` drives auto-refresh of the Applications view every 15 s while it is shown.
- Save uses `rfd::FileDialog::save_file()` (default name `service::default_profile_name()` = `YYYY-MM-DD HH-MM-SS.json`, filter JSON); import/open folder use `rfd` pickers; chosen folder updates `SettingsForm`.
- Applications row layout (`app_row`): explicit columns — info block + two fixed columns `col_w = 196`, gap 16, pushed to the right (`rest = ui.available_width()` + `add_space`), `Sortie` then `Entrée` each in `allocate_ui_with_layout(Vec2::new(col_w, 46.0), Layout::top_down(Align::Min), …)`. Do not use nested `right_to_left` + `vertical` there: labels got crushed to one letter per line (seen in the first build).
- Route change (`UiMsg::RouteDone`): on success AND failure, `route_pending` is cleared, a toast is shown and `apps_loaded_at = None; refresh_apps(ctx)` runs immediately — the ComboBox shows the new route right away (verified live with fakeaudio: set route → toast + new value, dropdown closed by `ui.close()` in `route_select`; revert to « Périphérique système (par défaut) » → toast + cleared route).
- `start_save_settings` calls `service::update_settings`, updates `self.settings`, re-applies theme if needed. Theme preference: `settings.rs` `ThemePreference { System, Light, Dark }` (`as_str`/`label`/`is_dark`), stored under `theme` (`"system"` default; all `Settings` fields have serde defaults except `profilesFolder`). `SettingsForm.theme` + `mica_dark` in `ui/mod.rs`: `apply_theme_preference(ctx)` rebuilds the palette (`accent_color(dark)`, Mica only when `mica_dark == Some(dark)`) and calls `theme::apply`; `palette.dark` is re-checked after `SettingsSaved`. The Paramètres view has a « Thème » row (`ComboBox::from_id_salt("theme-preference")`, Système/Clair/Sombre, `ui.close()`, hint « Système reprend le thème de Windows au démarrage… »); `theme_changed` → `apply_theme_preference` + `persist_theme` → `service::set_theme(preference)` (loads settings, sets `theme`, saves; other settings fields untouched) → `UiMsg::ThemeSaved`. `ThemePreference::is_dark(system_is_light)` is pure (the UI passes `appearance::is_light_theme()`). `theme::install_fonts(ctx)` is called once in `AudioConfigApp::new`, not in `theme::apply`. Verified live: System → Clair switches immediately, persists `"theme": "light"`, survives restart; Clair → Système returns to Mica dark.
- `widgets::button`: the label galley is laid out with the FINAL text color (`text_color` computed first from `ButtonKind`/enabled: `on_accent` for Primary, `text`/`muted` for Ghost, white for Danger, `red` for DangerGhost). egui paints a galley with its own color, not the fallback: before this, light-theme Primary buttons showed dark text on the purple accent.

## Overview — 100 % COM

`service::overview()` = `app_routing::overview_devices()`. **No `moduleAvailable` field anymore** (PowerShell module removed); flat camelCase payload guarded by `overview_serializes_flat_camel_case_payload`: `{ playbackCount, recordingCount, defaultPlayback{id,name,volume}, defaultRecording{id,name,volume} }`.

COM facts (in `app_routing/devices.rs`, all `noinit` + wrapped by `with_apartment`):
- `IMMDeviceEnumerator::GetDefaultAudioEndpoint` **slot 4**, flow + **role console = 0** (ERole).
- `IMMDevice::Activate` **slot 3** with `IID_IAudioEndpointVolume` = `5CDF2C82-841E-4546-9722-0CF74078229A` → `GetMasterVolumeLevelScalar` **slot 9** (×100), setter `SetMasterVolumeLevelScalar` **slot 7** `(ptr, f32, *const Guid)`. **Slot order**: `3 RegisterChangeNotify · 4 Unregister · 5 GetChannelCount · 6 SetMasterVolumeLevel · 7 SetMasterVolumeLevelScalar · 8 GetMasterVolumeLevel · 9 GetMasterVolumeLevelScalar`. (An earlier note claimed 6 was the getter — wrong, it crashed with 0xC0000005.)
- Counts = `EnumAudioEndpoints(DEVICE_STATE_ACTIVE)` per flow (13 outputs / 11 inputs on this machine).
- Names = `friendly_name()` (`OpenPropertyStore` slot 4 → `IPropertyStore::GetValue` slot 5, `PKEY_Device_FriendlyName`, `VT_LPWSTR`).
- `DefaultDeviceInfo`/`DeviceOverview`: `mod.rs` re-exports `overview_devices` + `DeviceOverview` always; `DefaultDeviceInfo` is `#[cfg(test)]` only (avoids unused-import warnings).

## Profile engine — 100 % COM (`audio_config.rs` + `app_routing/devices.rs`)

- `capture_audio_state_noinit()` → `AudioStateSnapshot { playback: Vec<AudioDeviceState>, recording, default_playback, default_recording }`; `AudioDeviceState { id, name, volume }` — active endpoints (`collect_flow_devices`) + default per flow + master volume scalar ×100 rounded to 1 decimal. `capture_audio_state()` runs it through `with_apartment`.
- `apply_audio_state_noinit(snapshot)` → `ApplyAudioReport { applied, missing, warnings, errors }`:
  - defaults via **`IPolicyConfig::SetDefaultEndpoint`**: CLSID `870af99c-171d-4f9e-af0d-e63df40c2bc9`, IID `f8679f50-850a-41cf-9c72-430f290290c8`, **slot 13**, args `(ptr, LPCWSTR id, i32 role)`; called for **roles console (0) and multimedia (1)** (communications untouched). A failing default is pushed to `errors` and does NOT stop the other settings.
  - volumes: for every device in the snapshot lists (playback + recording), find the active endpoint by ID then exact name (case-insensitive), `Activate(IAudioEndpointVolume)` → `SetMasterVolumeLevelScalar(volume/100)` — mute is NOT touched. Each volume is written once (the default's volume only via the lists, or via the default entry if it is absent from the lists). Volume failure → `warnings`, non-blocking.
  - a default device missing → added to `missing` by its **name**; does not stop the rest.
  - `audio_config::restore_profile` logs warnings/errors via `logging::warn`; if nothing was applied and `errors` is non-empty it returns `Err("Restauration impossible : …")`. `RestoreInfo { applied, missing }` (no `ok` field).
- `export_profile(path)`: writes v3.1 JSON: `Metadata{ComputerName, Timestamp (chrono Local RFC3339), Version:"3.1"}`, `PlaybackDevices`, `RecordingDevices`, `DefaultPlayback`, `DefaultRecording` (`{ID, Name, Volume}`), then `service::run_export` calls `profile_apps::attach_applications_to_profile` (non-blocking). `ComputerName` comes from `computer_name()`: `%COMPUTERNAME%` if non-empty, else `kernel32!GetComputerNameExW(ComputerNameNetBIOS)` — a GUI process launched without the env var used to write `""` (seen live; fixed, unit test `computer_name_is_resolved_on_windows`).
- `restore_profile(path)`: backup before restore handled by `service::restore_profile` (`backupBeforeRestore` → `run_export` to `Avant restauration <ts>.json` + `prune_versions`), then `apply_audio_state`, then `restore_applications`, then `restore_message(missing)` → « Configuration restaurée » (+ « · N élément(s) absent(s) »). `service::restore_profile` logs warnings via `logging::warn`.
- `preview_profile(path)`: `PreviewInfo { playback_name, playback_volume, playback_found, recording_name, recording_volume, recording_found }`, matching by ID then name. UI shows « Introuvable sur cette machine » badge when not found. `service::preview_profile` adds `preview_applications`.
- `read_profile` tolerates UTF-8 BOM (old PowerShell 5.1 exports).
- Hardware test `audio_config::tests::live_profile_engine_round_trip` (`#[ignore]`, read-only for the user): export real config, preview must find the exported defaults, restore an empty profile (applied 0, missing empty), restore a profile with an unknown default → missing contains its name, then restore a profile whose only `DefaultPlayback` is the CURRENT default with `Volume: null` → `IPolicyConfig::SetDefaultEndpoint` really executes (applied == 1, default unchanged; `0x80070032` in RDP → SKIP message). Passed on this machine (applied == 1, no SKIP).

## Per-application routing engine (`app_routing/`) — key facts

Do not "simplify" this away.

- Uses Windows' internal **`Windows.Media.Internal.AudioPolicyConfig`** (in `AudioSes.dll`) — same path as EarTrumpet / SoundVolumeView / winappaudiorouter.
- Factory IID `ab3d4648-e242-459f-b02f-541c70306324` (Win11 ≥ 21H2), downlevel `2a59116d-6c4f-45e0-a74f-707e3fef9258`.
- Vtable slots: **25** = `SetPersistedDefaultAudioEndpoint(pid, dataFlow, role, HSTRING)`, **26** = `Get…` (out HSTRING). Get returns `0x80070490` (ERROR_NOT_FOUND) when no persisted route → follows the system default.
- Device IDs are **packed**: `\\?\SWD#MMDEVAPI#{id}#{interface-guid}` (render `#{e6327cad-dcec-4949-ae8a-991e976a79d2}`, capture `#{2eef81be-33fa-4800-9670-1cd474972c3f}`). `pack_device_id`/`unpack_device_id`.
- Set is written for **both** roles `eConsole` (0) and `eMultimedia` (1); Get reads `eMultimedia` (1). Clear = Set with a null/empty string.
- The class is **STA** — ALL policy ops must run on a dedicated COM apartment thread (`with_apartment`, thread `audio-policy-config`). **`with_apartment<R>` returns `Result<R, String>`**; when the closure returns `Result<_, String>` it nests → flatten with `?`. Never call a `with_apartment` function inside another `with_apartment` closure (deadlock).
- Sessions: `IMMDeviceEnumerator` → per-device `IAudioSessionManager2` → `IAudioSessionEnumerator` → `IAudioSessionControl2` (QI), `GetProcessId` (slot 14). `GetState` (slot 3) == 1 (`AudioSessionStateActive`) → `playing` flag in `AppSessionRow`.
- Friendly names: `PKEY_Device_FriendlyName` fmtid `{a45c254e-df1c-4efd-8020-67d146a850e0}` pid 14 via `OpenPropertyStore` (slot 4, `STGM_READ`) + `IPropertyStore::GetValue` (slot 5) → `PROPVARIANT` (`VT_LPWSTR = 31`). `list_active_devices()`; thread-safe wrapper `active_devices()`.
- COM init gotcha: `CoCreateInstance` on a thread with no initialized apartment returns empty lists — always go through `with_apartment`.
- RDP/remote: Set may be refused with `0x80070032` (ERROR_NOT_SUPPORTED) in remote sessions — session-dependent, not a bug. Most likely real refusal: off-list device ids → `0x80070057` (E_INVALIDARG).

## WASAPI / AudioPolicyConfig vtable map (slots used in `app_routing/`)

All COM interfaces start with `IUnknown` at slots 0-2 (`QueryInterface`, `AddRef`, `Release`).

```
IMMDeviceEnumerator
  [3] EnumAudioEndpoints(flow, stateMask, **collection)
  [4] GetDefaultAudioEndpoint(flow, role, **device)
  [6] RegisterEndpointNotificationCallback(IMMNotificationClient*)  / [7] Unregister…

IMMDeviceCollection
  [3] GetCount(*u32)   [4] Item(u32, **device)

IMMDevice
  [3] Activate(iid, CLSCTX, *pv, **iface)
  [4] OpenPropertyStore(STGM_READ, **IPropertyStore)
  [5] GetId(**LPWSTR)                       // CoTaskMemFree l'id

IPropertyStore
  [5] GetValue(REFPROPERTYKEY, *PROPVARIANT)
      // PROPVARIANT: 8 octets d'en-tête puis union (pszVal à l'offset 8) ; VT_LPWSTR = 31

IAudioEndpointVolume
  [3] RegisterControlChangeNotify   [4] UnregisterControlChangeNotify
  [5] GetChannelCount               [6] SetMasterVolumeLevel
  [7] SetMasterVolumeLevelScalar(ptr, f32 level, *const Guid ctx)   // level 0.0..=1.0
  [8] GetMasterVolumeLevel          [9] GetMasterVolumeLevelScalar(*f32)

IPolicyConfig  (CLSID 870af99c-171d-4f9e-af0d-e63df40c2bc9, IID f8679f50-850a-41cf-9c72-430f290290c8)
  [13] SetDefaultEndpoint(LPCWSTR deviceId, i32 role)   // roles 0 console, 1 multimédia, 2 comm.
       (CoCreateInstance + QI, no RoActivateInstance; rôles 0 et 1 utilisés par les profils)

IAudioSessionManager2            (hérite de IAudioSessionManager: 3-4)
  [5] GetSessionEnumerator(**IAudioSessionEnumerator)

IAudioSessionEnumerator
  [3] GetCount(*i32)   [4] GetSession(i32, **IAudioSessionControl)

IAudioSessionControl2           (hérite de IAudioSessionControl: 3-9)
  [3] GetState(*i32)   // 1 = AudioSessionStateActive  → drapeau « playing »
  [14] GetProcessId(*u32)

AudioPolicyConfig (fabrique WinRT, IID ab3d4648… / 2a59116d…)
  [2] Release()
  [25] SetPersistedDefaultAudioEndpoint(pid, dataFlow, role, HSTRING deviceId)
  [26] GetPersistedDefaultAudioEndpoint(pid, dataFlow, role, *HSTRING)

IMMNotificationClient (IID 7991EEC9-7E89-4D85-8390-6C703CEC60C0, objet COM statique côté Rust)
  [3] OnDeviceStateChanged   [4] OnDeviceAdded   [5] OnDeviceRemoved
  [6] OnDefaultDeviceChanged(flow, role, id)     [7] OnPropertyValueChanged
  // Enregistré depuis un thread MTA dédié (« audio-devices-watch », RoInitialize(1)) :
  // callbacks sur threads MTA, aucun message loop à pomper. WatchState déduplique
  // la rafale des 3 rôles → 1 seule sauvegarde (service::create_auto_backup) par changement.
```

Valeurs utiles : `eRender=0 / eCapture=1` ; rôles `eConsole=0 / eMultimedia=1` ; `CLSCTX_ALL=23` ; `DEVICE_STATE_ACTIVE=0x1` (all = 0xF) ; `STGM_READ=0`.

## Rust FFI conventions

- Raw FFI throughout (`combase`/`ole32`/`kernel32`/`user32`/`advapi32`); `combase` uses `#[link(name = "combase", kind = "raw-dylib")]`.
- Patterns: `Guid`, `HString` (WinRT strings), `ComRef` (auto-Release via vtable slot 2), `query_interface` (slot 0), `vtable_slot`.
- `appearance.rs`: `#[cfg(windows)]` blocks, `apply_mica<W: raw_window_handle::HasWindowHandle>` → `window_vibrancy::apply_mica(window, Some(dark)).is_ok()` (false when `!transparency_allowed()`). Registry DWORDs via `advapi32`; `SM_REMOTESESSION = 0x1000`.

## Testing & live verification

- Rust: `cargo test` — 43 tests, **40 passed, 3 ignored** (hardware: `audio_config::tests::live_profile_engine_round_trip`, `app_routing::tests::live_policy_round_trip`, `app_routing::tests::e2e_apps_view_set_clear_missing`). `cargo clippy --all-targets -- -D warnings` must stay green. Test temp folders use `profiles::temp_dir` → RAII `TempDir` (`Drop` deletes it); a full `cargo test` now leaves zero `%TEMP%\acm-*` folders (153 old leaks from previous runs were removed on 2026-12-19). `computer_name_is_resolved_on_windows` covers both the env value and the `GetComputerNameExW` fallback (`resolve_computer_name(None | blanks)`).
- `live_policy_round_trip` plays `C:\Windows\Media\Windows Notify.wav` in-process via `winmm::PlaySoundW` (SND_ASYNC|SND_LOOP) in a helper thread — no PowerShell, no child process; the route is set for the test process PID then cleared. Output on success: `before=None … set=Ok(()) after=Some("…") clear=Ok(()) cleared=None`.
- `fakeaudio.exe` (`src-tauri/src/bin/fakeaudio.rs` → `target/release/`) is the basis of `e2e_apps_view_set_clear_missing`; never shipped.
- Live verification of the GUI: computer tools (launch `dist\Audio Config Manager.exe`, screenshot the window, click sidebar at window-local px: Vue d'ensemble (84,125), Profils (84,176), Applications (96,224), Paramètres (84,274); preview modal opens via a profile's « Restaurer », Esc closes it; named UIA targets now work: Buttons « Applications », ComboBox, popup buttons by device name). Verified on 2026-12-19: all 4 views, preview modal (missing default shown with « Introuvable sur cette machine » badge), route set/clear through the UI with fakeaudio (toast + ComboBox updated immediately, popup closes). Copy the new exe over `dist/` only after `taskkill` on the running test instance.
- Verified live on 2026-12-19 (final 2.0.0 exe, after the button fix): light theme across the 4 views + preview modal + delete-confirm modal (readable; Primary buttons white on purple; Mica off), full profile cycle in the GUI with a temp folder outside the repo chosen via the native folder picker (`profilesFolder` saved immediately, toast « Dossier des profils modifié »): « Nouveau profil » → native save dialog → `cycle-acm.json` written (validated v3.1: exact top-level keys, `Metadata{ComputerName:"KEYRA-PC", Timestamp ISO 8601 with offset, Version:"3.1"}`, 13 playback / 11 recording devices with `{ID,Name,Volume}`, defaults, `applications: []`) → « Restaurer » preview (defaults found, volumes 100 %) → « Importer » (native open dialog) → `cycle-acm (2).json` byte-identical copy listed → « Supprimer » + confirm (toast + status « Profil supprimé », list back to one row).
- Driving native rfd dialogs: `computer_list_windows(pid)` shows the dialog as a separate HWND of the same pid (`Sauvegarder un profil audio`, `Importer un profil audio`, `Choisir le dossier des profils`); `get_window_state(pid, hwnd, query=…)` gives tokens. Folder picker: set the `Dossier :` Edit then click `Sélectionner un dossier`. Save dialog: `set_value` on the inner `Nom du fichier` Edit (full path accepted) then click `Enregistrer`. Open dialog: `set_value` is refused on the inner Edit (embedded combo) → use `type_text` with the element token (UIA ValuePattern), then click `Ouvrir`.
- Cleanup after GUI tests (script `$TEMP/acm-verify`, not in repo): restore `%APPDATA%\Audio Config Manager\settings.json` from the saved copy (`cmp` identical, no `theme` key, folder `D:\save and backups`), delete the temp folder and the old PowerShell leftover `%APPDATA%\Audio Config Manager\audio-config-manager.ps1`; real profiles in `D:\save and backups` untouched (3 JSON files); check `tasklist` for stray `fakeaudio`/app processes.
- CLI quick check: `"./dist/Audio Config Manager.exe" route sessions` shows a `LECT` column with `●` for apps playing sound right now (console auto-attached).
- Windows refuses per-app routes to ids outside the active render set (0x80070057); a route only becomes « introuvable » when its device disappears after being routed.

## Version / misc

- Cargo package + app version: **2.0.0** (UI displays it in Paramètres: « Audio Config Manager · Version 2.0.0 »).
- Release profile: thin LTO + `codegen-units = 1` + `opt-level = "s"` + `strip = true`; first egui/wgpu release build ≈ 2-3 min on this machine, incremental ≈ 25 s; exe ≈ 9.2 MB.
- Repo `Endymi0n74/Audio-Config-Manager`, branch `main`; **v1.3.2** was the last Tauri release; the 2.0.0 changes are uncommitted until the user asks to commit/tag/push. CI `.github/workflows/build.yml` runs `cargo test`, clippy, `build-release.ps1`, uploads `dist/`, publishes the exe on `v*` tags.
- The user's original v3.1 reference exe (`D:\0day\Audio Config Manager.exe`) is reference only — do not delete.
