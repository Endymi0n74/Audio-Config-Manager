# Compiler et développer

**Windows uniquement** : application native **100 % Rust** (interface
egui/eframe, moteur audio COM/FFI direct). Aucun PowerShell, aucun
WebView, aucun Node.js.

## Prérequis

- [Rust](https://rustup.rs/) stable récent (`rust-version = "1.95"` dans
  `src-tauri/Cargo.toml`), avec la cible MSVC par défaut
  (`x86_64-pc-windows-msvc`).
- Les [outils de build Visual Studio](https://rustup.rs/) (charge de
  travail « Développement Desktop en C++ ») pour l'éditeur de liens.
- Optionnel : le Windows SDK (`rc.exe`) pour compiler la ressource
  d'icône/version de l'exe (`build.rs`) ; sans lui, le build continue
  avec un avertissement.

## Développement

```powershell
cd src-tauri
cargo run --release --bin audio-config-manager
```

Le rendu utilise wgpu ; la première compilation est longue (dépendances
egui/wgpu), les suivantes sont incrémentales. L'interface native n'a pas
de rechargement à chaud : relancer après un changement.

## Build release (exécutable portable)

**Une seule commande** :

```powershell
.\build-release.ps1
```

Ce script enchaîne toutes les étapes :

1. Arrête l'application et `fakeaudio.exe` s'ils tournent (évite les
   copies bloquées sur exe verrouillé).
2. `cargo build --release --bin fakeaudio` — compile le binaire de test
   (outil de développement, jamais copié dans `dist/`).
3. `cargo build --release --bin audio-config-manager` — compile
   l'application native.
4. Copie l'unique exécutable livré dans `dist/` :
   `Audio Config Manager.exe`. Les copies obsolètes de `route.exe` /
   `fakeaudio.exe` laissées par d'anciens builds y sont supprimées.
5. Vérifie l'exe final : **signature PE valide** (en-tête DOS `MZ`,
   signature `PE\0\0`, magic PE32/PE32+) et subsystem = **GUI (2)**
   (aucune fenêtre de terminal), puis lance `cargo test`.

Produits :
- `dist/Audio Config Manager.exe` — l'exécutable à distribuer, portable,
  à la racine du projet (aucun runtime à installer : pas de WebView2, pas
  de PowerShell) ;
- `src-tauri/target/release/fakeaudio.exe` — processus audio de test
  pour les tests matériels du routage (développement uniquement, non livré).

## CLI de débogage `route`

La CLI de routage par application est une **sous-commande du binaire
principal** :

```powershell
"dist\Audio Config Manager.exe" route sessions
"dist\Audio Config Manager.exe" route devices [output|input]
"dist\Audio Config Manager.exe" route get <process>
"dist\Audio Config Manager.exe" route set <process> <output|input> <device|system>
```

L'exécutable étant lié en subsystem GUI, il **rattache la console** du
terminal appelant (ou en alloue une) avant d'écrire — les sorties
`sessions`/`devices`/`get`/`set` s'affichent normalement dans
cmd/PowerShell.

## Tests

```powershell
cd src-tauri
cargo test                                # tests unitaires
cargo clippy --all-targets -- -D warnings # requis par la CI
```

Tests matériels (ignorés par défaut, `--ignored`) :

```powershell
cargo test --bin audio-config-manager -- --ignored live_profile_engine_round_trip
cargo test --bin audio-config-manager -- --ignored live_policy_round_trip
cargo test --bin audio-config-manager -- --ignored e2e_apps_view_set_clear_missing
```

- `live_profile_engine_round_trip` (lecture seule pour la configuration
  audio) : export réel, aperçu réel, restauration d'un profil vide et
  d'un profil au défaut introuvable.
- `live_policy_round_trip` : set/get/clear d'une route par application
  (nécessite un périphérique audio ; utilise PowerShell uniquement pour
  jouer un WAV de test).
- `e2e_apps_view_set_clear_missing` : nécessite `fakeaudio.exe` compilé
  (`cargo build --release --bin fakeaudio`).

Tests réels de la mise à jour (réseau, ignorés par défaut) :

```powershell
cargo test --bin audio-config-manager -- --ignored live_check_latest_reaches_github
cargo test --bin audio-config-manager -- --ignored live_download_and_version_check
cargo build --bin audio-config-manager   # prérequis du test suivant
cargo test --bin audio-config-manager -- --ignored live_update_replaces_running_exe_and_relaunches
```

- `live_check_latest_reaches_github` : interroge l'API GitHub (aucun
  téléchargement).
- `live_download_and_version_check` : télécharge l'exe de la release
  v2.0.0 et vérifie sa version Windows (2.0.0 acceptée, autre refusée).
- `live_update_replaces_running_exe_and_relaunches` : dans un dossier
  temporaire, remplace un exe en cours d'exécution par l'exe local
  (`target\debug\audio-config-manager.exe`), lance la nouvelle instance
  avec `--update-confirm` et attend le jeton ; la fenêtre s'ouvre
  brièvement puis le test la ferme.

## CI

`.github/workflows/build.yml` tourne sur `windows-latest` : installe
Rust + Clippy (cache `Swatinem/rust-cache`), lance `cargo test`,
`clippy -D warnings`, puis `build-release.ps1`, publie `dist/` en
artefact et attache l'exécutable à une GitHub Release sur les tags `v*`.

## Dépannage

- **« lancement de l'interface impossible : … »** — l'erreur est
  journalisée dans `%APPDATA%\Audio Config Manager\debug.log`. Vérifier
  que le pilote graphique supporte wgpu (DX12/Vulkan) ; Windows 10/11 à
  jour en général.
- **« Dossier de configuration introuvable »** — variable `APPDATA`
  absente ; l'application ne peut pas créer
  `%APPDATA%\Audio Config Manager\settings.json`.
- **Icône/version absentes de l'exe** — `rc.exe` (Windows SDK) manquant
  lors du build ; l'exe fonctionne quand même (avertissement `cargo`).
