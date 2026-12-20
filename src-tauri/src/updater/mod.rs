//! Mise à jour automatique depuis les GitHub Releases du projet.
//!
//! Interroge l'API GitHub (`releases/latest`), compare la version du tag à
//! `CARGO_PKG_VERSION`, puis télécharge et installe l'exécutable de la
//! release. Tout passe par WinHTTP et version.dll en FFI direct (aucun crate
//! ni PowerShell).
//!
//! Sûreté de l'installation :
//! 1. l'exécutable téléchargé est contrôlé (structure PE, subsystem GUI) puis
//!    sa ressource de version Windows doit correspondre à la version attendue ;
//! 2. l'ancien exécutable est renommé (`*.old.exe`) et le nouveau prend sa
//!    place par un renommage atomique — jamais de copie partielle ;
//! 3. la nouvelle instance est lancée avec un jeton (`--update-confirm`) et
//!    doit écrire ce jeton après avoir créé son interface : l'ancien processus
//!    surveille la confirmation (15 s maximum). Sans confirmation (échec de
//!    lancement, arrêt, blocage), il arrête la nouvelle instance, remet
//!    l'ancien exécutable en place et signale l'échec.
//!
//! Découpage :
//! - `http.rs` : transport WinHTTP (GET HTTPS, redirections contrôlées, délais) ;
//! - `verify.rs` : logique de version et de release, contrôle PE et version
//!   Windows de l'exécutable téléchargé ;
//! - `install.rs` : téléchargement contrôlé, remplacement atomique,
//!   confirmation de démarrage, retour arrière et nettoyage de la sauvegarde ;
//! - `tests.rs` : tests unitaires et tests réseau réels (ignorés par défaut).

mod http;
mod install;
mod verify;

#[cfg(test)]
mod tests;

use std::time::Duration;

pub use install::{apply_update, cleanup_old_exe, write_confirmation};
pub use verify::check_latest;

/// Dépôt GitHub du projet.
const REPO: &str = "Endymi0n74/Audio-Config-Manager";
/// Version actuelle, injectée par Cargo.
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
/// Délai maximal laissé à la nouvelle instance pour confirmer son démarrage.
const HEALTH_TIMEOUT: Duration = Duration::from_secs(15);
/// Argument passé à la nouvelle instance pour qu'elle confirme son démarrage.
pub const CONFIRM_ARG: &str = "--update-confirm";

/// Informations sur une mise à jour disponible.
#[derive(Debug, Clone, PartialEq)]
pub struct UpdateInfo {
    /// Version du tag, sans le préfixe `v` (ex. « 2.1.0 »).
    pub version: String,
    /// URL de téléchargement de l'exécutable.
    pub url: String,
}

/// Message d'erreur uniforme renvoyé à l'interface ou journalisé.
fn error(detail: impl std::fmt::Display) -> String {
    format!("mise à jour impossible : {detail}")
}

/// Chaîne UTF-16 terminée par zéro.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}
