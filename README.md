# Audio Config Manager

[![Build status](https://github.com/Endymi0n74/Audio-Config-Manager/actions/workflows/build.yml/badge.svg)](https://github.com/Endymi0n74/Audio-Config-Manager/actions/workflows/build.yml)
[![Version](https://img.shields.io/badge/version-2.1.0-2ea44f?style=flat-square)](https://github.com/Endymi0n74/Audio-Config-Manager/releases/latest)
[![Télécharger](https://img.shields.io/badge/T%C3%A9l%C3%A9charger-Windows-2ea44f?style=flat-square)](https://github.com/Endymi0n74/Audio-Config-Manager/releases/latest)

**🇫🇷 Français** · [🇬🇧 English](README.en.md)

Gestion de la configuration audio Windows : périphériques par défaut
(sortie/entrée), volumes et **routage audio par application**, sauvegardés
dans des **profils JSON**.

## Version 2.x — 100 % Rust

La version 2.0 est une **réécriture complète en Rust** de l'application.
Les versions 2.0.1 et suivantes ajoutent la mise à jour automatique depuis GitHub.
L'interface est native (egui/eframe) et le moteur audio parle directement
au COM/FFI de Windows.

- **Plus de Tauri, plus de WebView, plus de HTML/CSS/JS.**
- **Plus de PowerShell, plus de Node.js.**
- Un seul exécutable portable, sans runtime à installer.

La version 1.x reposait sur Tauri et un frontend web. La logique métier et
le format des profils (JSON v3.1) sont conservés : les profils créés avec
la version 1.x restent compatibles.

![Vue d'ensemble](docs/screens/overview.png)

## Fonctionnalités

- **Profils** : sauvegarde et restauration des périphériques par défaut
  (sortie/entrée) et des volumes ; aperçu avant restauration (périphérique
  introuvable signalé) ; import/export JSON ; sauvegardes automatiques
  (avant restauration, au démarrage, sur changement de périphérique) avec
  rétention configurable. La détection des changements de périphérique est
  **event-native** (`IMMNotificationClient`, abonnement COM) : zéro
  processus d'arrière-plan, détection instantanée.
- **Routage par application** : liste des applications audio actives
  (badge « En lecture »), choix du périphérique de sortie et d'entrée de
  chaque application, via l'API interne de Windows (`AudioPolicyConfig`).
  Les routes sont enregistrées dans les profils et restaurées avec eux.
- **Vue d'ensemble** : périphériques par défaut, volumes et compteurs de
  périphériques lus **directement en COM**.
- **Paramètres** : dossier des profils, sauvegarde avant restauration,
  sauvegarde au démarrage, veille des périphériques, nombre de versions
  conservées, thème de l'interface.
- **Mise à jour automatique** : vérifie au démarrage les nouvelles
  versions publiées sur GitHub et propose de les installer (Paramètres).
  L'exécutable téléchargé est contrôlé (structure PE et version Windows
  attendue). La nouvelle version doit confirmer son démarrage ; sinon
  l'ancienne est remise en place automatiquement.
- **Interface native** : Mica, thème clair/sombre (Système / Clair /
  Sombre), couleur d'accent système, notifications, fenêtre egui sans
  dépendance externe.

![Applications](docs/screens/apps.png)

## Télécharger

Exécutable portable (aucune installation, aucun runtime à installer) sur la
page [Releases](https://github.com/Endymi0n74/Audio-Config-Manager/releases)
— Windows 10/11 uniquement. Chaque release est buildée et publiée
automatiquement par GitHub Actions.

> La version 2.0.0 publiée avant l'ajout de la mise à jour automatique ne
> peut pas se mettre à jour elle-même. Téléchargez la 2.1.0 (ou plus) pour
> en bénéficier : les versions suivantes se mettront à jour depuis
> Paramètres → Mises à jour.

## Technologies

| Élément | Choix |
|---|---|
| Langage | Rust (édition 2021, `rust-version = 1.95`) |
| Interface | egui / eframe 0.38, rendu wgpu |
| Moteur audio | COM/WASAPI et `AudioPolicyConfig` en FFI direct (aucun crate Windows externe) |
| Dialogues fichiers | `rfd` |
| Fond de fenêtre | `window-vibrancy` (Mica, Windows 11) |

Configuration stockée dans `%APPDATA%\Audio Config Manager\`
(`settings.json`, journal `debug.log`). Les profils sont des fichiers JSON
v3.1 dans le dossier choisi (par défaut `Documents\Audio Profiles`).

## Compiler

Windows uniquement, avec [Rust](https://rustup.rs/) 1.95+ (cible MSVC) et
les outils de build Visual Studio :

```powershell
cd src-tauri
cargo run --release --bin audio-config-manager   # développement
cd ..
.\build-release.ps1                              # build release — une seule commande
```

Le script de release compile l'exécutable, le copie dans `dist\`, vérifie
qu'il est bien un exécutable GUI et lance les tests Rust.

Tests et lint :

```powershell
cd src-tauri
cargo test
cargo clippy --all-targets -- -D warnings
```

Des tests matériels optionnels (`--ignored`) vérifient les profils et le
routage sur la machine réelle ; voir [docs/BUILD.md](docs/BUILD.md).

## CLI de débogage du routage

La CLI `route` est une sous-commande du binaire principal :

```powershell
"Audio Config Manager.exe" route sessions
"Audio Config Manager.exe" route devices [output|input]
"Audio Config Manager.exe" route get <pid|nom>
"Audio Config Manager.exe" route set <pid|nom> <output|input> <périphérique|system>
```

## Limitations connues

- Le routage par application ne peut pas être enregistré de façon
  persistante en session distante (RDP / audio redirigé) : Windows renvoie
  une erreur que l'application signale. En session locale, la route
  s'applique comme dans les paramètres Windows.
- Windows refuse de router une application vers un périphérique qui n'est
  pas actif (désactivé ou débranché).

## Documentation

- [Architecture](docs/ARCHITECTURE.md) · [Format des profils](docs/SCHEMA.md) · [Build](docs/BUILD.md)
