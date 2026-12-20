# Architecture

## Vue d'ensemble

Audio Config Manager 2.0 est une application **100 % Rust** : interface
native egui/eframe et moteur audio Windows en COM/FFI direct. Aucun
PowerShell, aucun WebView, aucun frontend HTML/CSS/JS.

```
┌──────────────────────────────────────────────────────────────┐
│  Interface native — eframe/egui (src/ui/)                     │
│  ui/mod.rs      → AudioConfigApp : état, messages (mpsc),     │
│                   toasts, modales (aperçu, confirmation)       │
│  ui/views.rs    → 4 vues : Vue d'ensemble, Profils,           │
│                   Applications, Paramètres + actions          │
│  ui/theme.rs    → palette Fluent (clair/sombre, accent)       │
│  ui/widgets.rs  → boutons, interrupteurs, badges, icônes      │
└───────────────────────────┬──────────────────────────────────┘
                            │ UiMsg (canal mpsc) + ctx.request_repaint()
┌───────────────────────────▼──────────────────────────────────┐
│  Services (src/service.rs) — opérations sans interface        │
│  overview · save_profile_to · preview_profile ·               │
│  restore_profile · delete_profile · import_profile_from ·     │
│  app_sessions · set_app_route · profiles_folder ·             │
│  update_settings · create_auto_backup · restore_message       │
├──────────────────────────────────────────────────────────────┤
│  audio_config.rs → profils (export / aperçu / restauration)   │
│  profiles.rs     → liste, noms uniques, rétention            │
│  settings.rs     → paramètres JSON                            │
│  app_routing/    → routage par application + audio COM        │
│                    (ffi · devices · sessions · profile_apps · │
│                     watch · mod)                              │
│  route_cli.rs    → CLI `route` (sous-commande de l'exe)       │
│  updater/        → mise à jour GitHub (WinHTTP, contrôle PE/ │
│                    version, remplacement, retour arrière)       │
│  logging.rs      → journal %APPDATA%\…\debug.log              │
│  appearance.rs   → thème/accent système, Mica                 │
│  main.rs         → eframe::run_native + options fenêtre       │
└──────────────────────────────────────────────────────────────┘
```

L'application est **Windows uniquement**. Toutes les opérations audio
passent par la même source COM/WASAPI en FFI direct (aucun crate Windows
externe) : `combase`, `ole32`, `kernel32`, `user32`, `advapi32`.

## Interface native (`ui/`)

- **Bibliothèque** : `eframe`/`egui` 0.38 (rendu wgpu), `rfd` pour les
  dialogues natifs (ouvrir/enregistrer un profil, choisir un dossier),
  `image` pour l'icône, `window-vibrancy` pour le fond Mica.
- **Fenêtre** : 1120×840 (minimum 1000×720), titre « Audio Config
  Manager », icône embarquée (`icons/128x128.png`), fond transparent
  seulement si Mica est autorisé (voir `appearance.rs`).
- **Thème** (`theme.rs`) : palette Fluent construite à partir du thème
  Windows (`AppsUseLightTheme`), de la couleur d'accent système
  (`HKCU\…\DWM\AccentColor`) et de la disponibilité de Mica
  (`transparency_allowed`). La préférence `theme` des paramètres
  (`system` | `light` | `dark`) force le mode clair ou sombre ; elle est
  appliquée immédiatement (`apply_theme_preference`) et enregistrée dès
  le changement (`UiMsg::ThemeSaved`). Mica n'est réutilisé que si le
  mode effectif correspond à celui activé au démarrage (`mica_dark`),
  sinon les surfaces restent opaques. Polices Segoe UI (`segoeui.ttf`,
  `seguisb.ttf`) chargées depuis `C:\Windows\Fonts`, repli egui.
- **Navigation** : barre latérale de 232 px (Vue d'ensemble, Profils,
  Applications, Paramètres) avec badge d'état « ● Prêt / ● Indisponible /
  ● Vérification… », barre de statut globale en bas, toasts en haut à
  droite (5 s, fondu), modales `egui::Modal` (aperçu avant restauration,
  confirmation de suppression).
- **Jobs** : chaque opération longue (`service::*`) tourne dans un thread
  `std::thread` et renvoie un `UiMsg` par canal `mpsc` ; le thread appelant
  demande un repaint (`ctx.request_repaint()`). Un compteur `busy` désactive
  les actions pendant une opération. La vue Applications se rafraîchit
  toutes les 15 s tant qu'elle est affichée.
- **Veille** : `spawn_default_device_watch` (COM, `watch.rs`) est lancé au
  démarrage ; à chaque changement de périphérique par défaut, le callback
  relit `settings.watch_devices`, crée une sauvegarde horodatée
  (`service::create_auto_backup`) et envoie `UiMsg::WatchBackup`.

## Moteur audio COM (`app_routing/devices.rs`, `audio_config.rs`)

### Vue d'ensemble (`overview`)

`app_routing::overview_devices()` lit, sur un thread d'appartement COM :

- compteurs : `EnumAudioEndpoints(DEVICE_STATE_ACTIVE)` par flux ;
- défauts : `GetDefaultAudioEndpoint(flow, rôle console)` ;
- noms : `PKEY_Device_FriendlyName` (`OpenPropertyStore` + `GetValue`) ;
- volumes : `Activate(IAudioEndpointVolume)` →
  `GetMasterVolumeLevelScalar` × 100.

### Profils (`audio_config.rs`)

- `export_profile(path)` — capture l'état courant (défauts, périphériques
  actifs, volumes) via `capture_audio_state()` puis écrit le JSON v3.1 :
  `Metadata` (`ComputerName`, `Timestamp` RFC 3339, `Version` « 3.1 »),
  `PlaybackDevices`, `RecordingDevices`, `DefaultPlayback`,
  `DefaultRecording`. Volumes arrondis au dixième.
- `preview_profile(path)` — lit un profil (BOM UTF-8 toléré) et indique si
  ses périphériques par défaut existent sur la machine (matching par `ID`
  puis par nom exact insensible à la casse).
- `restore_profile(path)` — applique les périphériques par défaut puis les
  volumes de tous les périphériques du profil via `apply_audio_state()` ;
  renvoie `applied` (nombre d'écritures réussies) et `missing`
  (périphériques introuvables, signalés par leur nom). Un échec de volume
  n'annule pas le reste ; un défaut absent n'interrompt pas la restauration.

Écritures COM utilisées :

- défaut : interface `IPolicyConfig` (CLSID `870af99c-171d-4f9e-af0d-e63df40c2bc9`,
  IID `f8679f50-850a-41cf-9c72-430f290290c8`), slot **13**
  `SetDefaultEndpoint(deviceId, role)` — rôles **console (0) et multimédia (1)**
  (les communications ne sont pas modifiées) ;
- volume : `IAudioEndpointVolume::SetMasterVolumeLevelScalar` **slot 7**
  (sans toucher au mode muet) ; lecture : `GetMasterVolumeLevelScalar`
  **slot 9**.

Le module `app_routing` est découpé en 6 sous-modules : `ffi.rs` (GUID,
HSTRING, COM brut, thread d'appartement STA, fabrique AudioPolicyConfig),
`devices.rs` (énumération WASAPI, IDs emballés, noms conviviaux, vue
d'ensemble COM, capture/application de l'état audio pour les profils),
`sessions.rs` (sessions audio actives), `profile_apps.rs` (section
« applications » du profil, export/aperçu/restauration) et `watch.rs`
(veille event-driven des défauts). L'API publique est re-exportée depuis
`app_routing/mod.rs`.

## Routage par application (`app_routing/`)

Le routage « Xbox → une autre carte son » est implanté en **Rust pur** —
aucun crate Windows externe : FFI direct sur `combase`/`ole32`/`kernel32`.

L'API utilisée est l'interface interne **`Windows.Media.Internal.AudioPolicyConfig`**
(implémentée dans `AudioSes.dll`) — le même chemin que EarTrumpet /
SoundVolumeView / winappaudiorouter :

- activation de la fabrique (`RoGetActivationFactory`) avec l'IID
  `ab3d4648-…` (Win11 ≥ 21H2 ; `2a59116d-…` avant) sur un **thread STA**
  dédié (« audio-policy-config »), la classe étant déclarée STA ;
- emplacements de vtable **25 / 26** = `Set`/`Get`
  `PersistedDefaultAudioEndpoint(pid, dataFlow, role, deviceId)` —
  l'identifiant est « emballé » (`\\?\SWD#MMDEVAPI#…`) et la route est
  écrite pour les rôles console **et** multimédia, comme le réglage de
  Windows ; `Get` sans route persistée renvoie `ERROR_NOT_FOUND`
  (0x80070490) — l'application suit alors le périphérique par défaut ;
- les **sessions audio actives** sont énumérées via l'API publique
  WASAPI en FFI direct (`IMMDeviceEnumerator → IAudioSessionManager2`,
  comme pycaw), pour retrouver les processus qui jouent de l'audio et
  lire/écrire leur route persistée.

Rôles dans le flux de profil :

- **export** — après l'écriture du JSON par `audio_config::export_profile`,
  `attach_applications_to_profile` ajoute la section `applications`
  (processus actifs ayant une route personnalisée). Le nombre
  d'applications enregistrées est ajouté au message (« N application(s)
  routée(s) »). Non bloquant : sans cette section, le profil reste
  valide.
- **aperçu** — `preview_applications` indique pour chaque application si
  elle tourne sur la machine et si ses périphériques cibles y existent.
- **restauration** — `restore_applications` retrouve chaque application
  parmi les processus en cours (chemin d'exécutable puis nom) et réécrit
  ses routes persistées. Applications inactives ou périphériques absents →
  liste `missing`, sans annuler le reste.

Limitations connues : la persistance est refusée par le système en
**session distante** (RDP / audio redirigé) avec `ERROR_NOT_SUPPORTED`
(0x80070032) — le code le détecte et le signale proprement ; en session
locale, la route s'applique comme dans le panneau « Périphériques » de
Windows.

## Paramètres (`settings.rs`)

Persistés dans `%APPDATA%\Audio Config Manager\settings.json` — clés de
l'original, plus `theme` (ajout 2.0.0) :

| Clé                    | Type    | Défaut | Rôle                                        |
|------------------------|---------|--------|---------------------------------------------|
| `theme`                | string  | `system` | apparence : `system` (suit Windows), `light` (clair), `dark` (sombre) |
| `profilesFolder`       | string  | Documents\Audio Profiles | dossier des profils        |
| `backupBeforeRestore`  | bool    | true   | sauvegarde « Avant restauration … » avant restore |
| `autoSaveOnStart`      | bool    | false  | export automatique au démarrage             |
| `keepVersions`         | number  | 10     | versions horodatées conservées (0 = toutes) |
| `watchDevices`         | bool    | false  | sauvegarde à chaque changement de périphérique par défaut |

Les champs absents (anciens fichiers sans `theme`, par exemple) prennent
leur valeur par défaut ; `profilesFolder` reste requis.

## Dossier de profils (`profiles.rs`)

- `list_profiles` — profils `.json` triés par date de modification
  (champs `name`, `path`, `modified`, `size`).
- `unique_path` — noms sans collision (« nom (2).json », …).
- `prune_versions` — rétention : ne garde que les `keepVersions`
  sauvegardes horodatées les plus récentes (`2026-09-07 08-00-00.json`,
  `Avant restauration …`).

## Flux des opérations (`service.rs`)

### Vue d'ensemble (`overview`)

```
app_routing::overview_devices() → objet PLAT { playbackCount,
  recordingCount, defaultPlayback{id,name,volume}, defaultRecording }
```

Le contrat JSON camelCase plat est conservé tel quel (test
`overview_serializes_flat_camel_case_payload`).

### Sauvegarde (`save_profile_to`)

```
choix du fichier (dialogue natif, filtre « Profil audio JSON »)
  → audio_config::export_profile (capture COM + écriture JSON v3.1)
  → attach_applications_to_profile (sessions actives + routes persistées
    → section « applications » du JSON)
  → message « Profil sauvegardé » (+ « · N application(s) routée(s) »)
  → rafraîchissement de la liste des profils et de la vue d'ensemble
```

### Aperçu (`preview_profile`)

```
vérifie que le fichier existe (« Le profil n'existe plus »)
  → { playbackName, playbackVolume, playbackFound,
      recordingName, recordingVolume, recordingFound }
  → si le profil a une section « applications » : preview_applications
    (application en cours d'exécution ? périphérique cible présent ?)
  → l'interface affiche « Introuvable sur cette machine » si besoin
```

### Restauration (`restore_profile`)

```
si backupBeforeRestore :
  export courant → « Avant restauration <date>.json » (dossier de profils)
  rétention keepVersions
apply_audio_state (défauts + volumes, COM direct)
  → si le profil a une section « applications » : restore_applications
    (routes persistées par processus)
  → message « Configuration restaurée » (+ « · N élément(s) absent(s) »)
```

### Import (`import_profile_from`)

```
choix du fichier (dialogue natif)
  → validation : JSON avec une clé « Metadata »
  → copie dans le dossier de profils (nom unique)
```

### Veille sur les périphériques (`watchDevices`, `app_routing/watch.rs`)

**Abonnement COM event-driven** (`IMMNotificationClient` de la MMDevice
API) : **zéro processus en arrière-plan**, détection instantanée.

- un thread dédié `audio-devices-watch` (appartement MTA,
  `RoInitialize(1)`) crée l'énumérateur, sème la baseline des défauts
  (sortie + entrée) puis appelle `RegisterEndpointNotificationCallback`
  (slot 6) sur un objet COM statique Rust (vtable `repr(C)`, IID
  `7991EEC9-…`) ; il reste vivant en boucle `recv()` — pas de
  désabonnement, la fin du processus suffit ;
- les callbacks (threads de travail COM, **aucun message loop à pomper**)
  ne font qu'un envoi sur un canal non borné — corps enfermé dans
  `catch_unwind` (aucun unwind à travers la FFI) ; la sauvegarde tourne
  sur le thread de la veille, jamais dans le callback ;
- `WatchState` déduplique la rafale des trois rôles (console/multimédia/
  communications) d'une même bascule → une seule sauvegarde par
  changement réel ;
- à chaque changement : relecture de `settings.watch_devices` (l'option
  s'active/désactive **immédiatement**, sans redémarrage), puis sauvegarde
  horodatée `create_auto_backup` et message `UiMsg::WatchBackup` vers
  l'interface.

## Correspondance avec l'application de référence (v3.1)

| Référence (exe)                        | Ce projet                          |
|----------------------------------------|------------------------------------|
| script `audio-config-manager-v3.ps1`    | `src-tauri/src/audio_config.rs` (Rust pur) |
| `powershell.exe -Action export/preview/restore` | `audio_config.rs` + COM `devices.rs` |
| `Get-AudioDevice -List` / défauts / volumes | `app_routing/devices.rs` (COM direct) |
| profils JSON v3.1 | `audio_config.rs` (même format) |
| `settings.json` (%APPDATA%\Audio Config Manager) | `settings.rs` |
| dossier « Audio Profiles » + profils JSON | `profiles.rs` |
| `%Y-%m-%d %H-%M-%S` pour les sauvegardes | `timestamp()` dans `service.rs` |
| routage par application | `app_routing/` (Rust pur, `AudioPolicyConfig`) |
| interface graphique | `src/ui/` (egui/eframe natif) |
| CLI `route` | `route_cli.rs` (sous-commande de l'exe) |

## État du routage par application

Implanté et testé (suite `cargo test`, dont un test matériel `--ignored`
qui fait l'aller-retour complet activation → session → set → get →
clear). La **persistance de la route** peut être refusée par le système
en session distante (0x80070032) — le comportement vient de l'OS, pas
d'un défaut d'ABI. Le test matériel le considère comme un SKIP dans ce
cas et s'exécute pleinement en session locale.

La section « applications » est exportée, prévisualisée et restaurée
avec les profils, et une **vue de gestion dédiée** (navigation
« Applications ») liste les processus audio actifs avec un sélecteur
de périphérique (sortie/entrée) par application : le changement écrit
directement la route persistée via `set_app_route` (PID + flux +
périphérique, ou `null` pour revenir au périphérique système), sans
passer par un profil.

## Mise à jour automatique (`updater/`)

En Rust pur, avec WinHTTP et `version.dll` en FFI direct (aucun crate ni
PowerShell). Le module est découpé en `mod.rs` (API publique, constantes,
`UpdateInfo`), `http.rs` (transport WinHTTP), `verify.rs` (version, release,
contrôle PE et version Windows), `install.rs` (remplacement, confirmation,
retour arrière, nettoyage) et `tests.rs` (tests unitaires et réseau) :

- **Vérification** : `check_latest` interroge `releases/latest` de l'API
  GitHub (délais réseau bornés, redirection refusée si l'URL finale n'est
  pas en `https://`) et compare le tag à `CARGO_PKG_VERSION`. Lancée au
  démarrage (silencieuse en cas d'erreur) et par le bouton « Vérifier »
  de Paramètres. Un toast prévient quand une version est disponible.
- **Téléchargement et contrôle** : l'exécutable de la release est écrit
  dans `*.new.exe` à côté de l'appli, puis contrôlé : structure PE
  (`MZ`, `PE\0\0`, subsystem GUI) et version fichier Windows
  (`VS_FIXEDFILEINFO`) égale à la version attendue.
- **Installation** : l'ancien exe est renommé `*.old.exe` (autorisé même
  en cours d'exécution), le nouveau prend sa place par renommage atomique.
- **Confirmation et retour arrière** : la nouvelle instance est lancée
  avec `--update-confirm <jeton>` et écrit sa version dans ce jeton dans
  `%TEMP%` après avoir créé son interface. L'ancien processus attend la
  confirmation (15 s max) : sans elle (lancement impossible, arrêt,
  blocage, mauvaise version), il arrête la nouvelle instance, remet
  l'ancien exe en place et affiche l'erreur. La nouvelle instance
  supprime `*.old.exe` 20 s après son démarrage.
- **Interface** : état groupé dans `UpdateState` (`ui/mod.rs` : version
  disponible, vérification en cours, statut) ; la vue Paramètres affiche
  la section « Mises à jour » (Vérifier / Installer la version X).

## CLI de débogage (sous-commande `route` du binaire principal)

La CLI de routage par application est une **sous-commande de l'exécutable
principal** (`src/route_cli.rs`) : `"Audio Config Manager.exe" route
sessions`, `route devices [output|input]`, `route get <process>` et
`route set <process> <output|input> <device|system>` (« system » efface
la route). Le processus se donne par PID ou nom d'exécutable ; le
périphérique par identifiant, nom exact ou sous-chaîne unique. Les noms
de périphériques sont lus via `PKEY_Device_FriendlyName`
(`list_active_devices`, FFI IPropertyStore).

Comme l'exe est lié en subsystem GUI, `route_cli::attach_console`
rattache la console du parent (`AttachConsole(ATTACH_PARENT_PROCESS)`)
ou en alloue une (`AllocConsole`) avant toute sortie — aucune fenêtre de
terminal n'apparaît au lancement normal de l'application. Le binaire
n'est pas copié dans `dist/` en tant que tel : c'est l'exe principal qui
emporte la CLI, donc rien à distribuer en plus.

## Tests

- **Tests unitaires** (`cargo test`) : logique des profils, format JSON,
  aperçu, paramètres, noms uniques, rétention, CLI, parsing.
- **Test matériel profils** `audio_config::tests::live_profile_engine_round_trip`
  (`#[ignore]`) : export réel, aperçu réel, restauration d'un profil vide
  et d'un profil au défaut introuvable — **aucune modification** de la
  configuration audio. Lancement :
  `cargo test --bin audio-config-manager -- --ignored live_profile_engine_round_trip`.
- **Tests matériels routage** (`#[ignore]`) : `live_policy_round_trip`
  (set/get/clear d'une route) et `e2e_apps_view_set_clear_missing`
  (lance `fakeaudio.exe`, vérifie la session, set/clear/route introuvable).
  Le helper `src/bin/fakeaudio.rs` → `target/release/fakeaudio.exe` n'est
  pas livré dans `dist/`.
- **Tests réels de la mise à jour** (`#[ignore]`, réseau) :
  `live_check_latest_reaches_github` (API GitHub),
  `live_download_and_version_check` (télécharge la release v2.0.0 et
  contrôle sa version) et `live_update_replaces_running_exe_and_relaunches`
  (remplace un exe en cours d'exécution par l'exe local, lance la nouvelle
  instance avec `--update-confirm` et attend le jeton ; la fenêtre s'ouvre
  brièvement). Ce dernier exige `cargo build --bin audio-config-manager`
  au préalable.

Contrainte matérielle constatée : Windows **refuse** de router par
application vers un identifiant hors liste active (0x80070057, vérifié pour
un id d'entrée, un GUID inexistant et un périphérique désactivé) — une route
ne devient donc « introuvable » que lorsque son périphérique disparaît après
coup, ce que la vue gère en affichant l'option « (introuvable) ».
