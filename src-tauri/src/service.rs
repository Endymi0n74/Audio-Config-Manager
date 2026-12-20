//! Opérations de l'application, hors interface : réglages, profils, vue
//! d'ensemble, vue « Applications ». Appelées directement par l'interface
//! egui et par la veille des périphériques (anciennement commandes Tauri).

use crate::app_routing::{self, AppPreviewRow, AppSessionRow, DeviceList, DeviceOverview, Flow};
use crate::audio_config::{self, PreviewInfo};
use crate::profiles::{self, ProfileEntry};
use crate::settings::{self, Settings, ThemePreference, ERR_PROFILE_PATH};
use chrono::Local;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Aperçu d'un profil : périphériques par défaut + routage par application.
#[derive(Debug)]
pub struct PreviewResult {
    pub info: PreviewInfo,
    pub applications: Vec<AppPreviewRow>,
}

/// Référence d'un périphérique actif (identifiant + nom lisible).
#[derive(Debug, Clone)]
pub struct DeviceRef {
    pub id: String,
    pub name: String,
}

/// Résultat de la vue « Applications » : sessions audio actives + liste des
/// périphériques disponibles par flux, pour les sélecteurs.
#[derive(Debug)]
pub struct AppSessionsResult {
    /// Le moteur de routage est-il activable sur ce système ?
    pub available: bool,
    /// Erreur du moteur (affichée dans la vue quand `available` est vrai
    /// mais que l'énumération a échoué).
    pub error: Option<String>,
    pub sessions: Vec<AppSessionRow>,
    pub playback_devices: Vec<DeviceRef>,
    pub recording_devices: Vec<DeviceRef>,
}

/// Dossier de profils + liste des profils qu'il contient.
#[derive(Debug)]
pub struct ProfilesFolder {
    pub path: String,
    pub profiles: Vec<ProfileEntry>,
}

fn timestamp() -> String {
    Local::now().format("%Y-%m-%d %H-%M-%S").to_string()
}

/// Nom de fichier proposé pour un nouveau profil (horodaté, `.json`).
pub fn default_profile_name() -> String {
    format!("{}.json", timestamp())
}

/// Exporte un profil vers `destination`, puis ajoute la section
/// « applications » (routage par application, non bloquant). Renvoie le
/// nombre d'applications enregistrées dans le profil.
fn run_export(destination: &Path) -> Result<usize, String> {
    if let Some(parent) = destination.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("{ERR_PROFILE_PATH} : {e}"))?;
    }
    audio_config::export_profile(destination)?;
    Ok(app_routing::attach_applications_to_profile(destination).unwrap_or_else(|e| {
        crate::logging::warn(&format!("applications non ajoutées : {e}"));
        0
    }))
}

/// Crée une sauvegarde horodatée du profil courant dans le dossier de
/// profils, puis applique la rétention `keepVersions`. Renvoie le chemin.
pub fn create_auto_backup(settings: &Settings) -> Result<String, String> {
    let folder = PathBuf::from(&settings.profiles_folder);
    let name = format!("{}.json", timestamp());
    let destination = profiles::unique_path(&folder, &name);
    run_export(&destination)?;
    let _ = profiles::prune_versions(&folder, settings.keep_versions);
    Ok(destination.to_string_lossy().to_string())
}

/// Met à jour les paramètres (dossier de profils, sauvegardes, veille…).
pub fn update_settings(new_settings: Settings) -> Result<Settings, String> {
    let settings = settings::validate(new_settings)?;
    std::fs::create_dir_all(&settings.profiles_folder)
        .map_err(|e| format!("{ERR_PROFILE_PATH} : {e}"))?;
    settings::save(&settings)?;
    Ok(settings)
}

/// Enregistre uniquement la préférence de thème dans `settings.json` : les
/// autres réglages déjà enregistrés (et les champs non enregistrés du
/// formulaire) ne sont pas touchés.
pub fn set_theme(theme: ThemePreference) -> Result<Settings, String> {
    let mut settings = settings::load()?;
    settings.theme = theme;
    update_settings(settings)
}

/// État audio courant (périphériques par défaut, compteurs, volumes) —
/// 100 % COM, sans PowerShell.
pub fn overview() -> Result<DeviceOverview, String> {
    app_routing::overview_devices()
}

/// Enregistre la configuration audio courante dans `path` (fichier `.json`)
/// et renvoie le message de confirmation (avec le nombre d'applications
/// routées).
pub fn save_profile_to(path: &Path) -> Result<String, String> {
    if path.as_os_str().is_empty() || path.extension().and_then(|e| e.to_str()) != Some("json") {
        return Err(ERR_PROFILE_PATH.to_string());
    }
    let routed_apps = run_export(path)?;
    let mut message = "Profil sauvegardé".to_string();
    if routed_apps > 0 {
        message.push_str(&format!(" · {routed_apps} application(s) routée(s)"));
    }
    Ok(message)
}

/// Périphériques actifs courants (identifiant, nom), par flux.
fn current_devices() -> (DeviceList, DeviceList) {
    (
        app_routing::active_devices(Flow::Output),
        app_routing::active_devices(Flow::Input),
    )
}

/// Le fichier contient-il une section « applications » (évite de lire les
/// processus pour rien) ?
fn profile_has_applications(path: &Path) -> bool {
    let Ok(bytes) = std::fs::read(path) else {
        return false;
    };
    // Recherche en octets : évite d'allouer + valider tout le fichier en
    // String juste pour chercher « \"applications\" » (le BOM UTF-8 ne peut
    // pas perturber une recherche ASCII).
    const NEEDLE: &[u8] = br#""applications""#;
    bytes
        .windows(NEEDLE.len())
        .any(|window| window == NEEDLE)
}

/// Vue « Applications » : processus audio actifs avec leur route persistée
/// courante, et périphériques disponibles pour les sélecteurs. Entièrement
/// en Rust (WASAPI + AudioPolicyConfig).
pub fn app_sessions() -> Result<AppSessionsResult, String> {
    let (playback, recording) = current_devices();
    let available = app_routing::routing_available();
    let (sessions, error) = if available {
        match app_routing::list_active_app_routes(&playback, &recording) {
            Ok(sessions) => (sessions, None),
            Err(e) => (Vec::new(), Some(e)),
        }
    } else {
        (
            Vec::new(),
            Some("Routage par application indisponible sur ce système.".into()),
        )
    };
    Ok(AppSessionsResult {
        available,
        error,
        sessions,
        playback_devices: playback
            .into_iter()
            .map(|(id, name)| DeviceRef { id, name })
            .collect(),
        recording_devices: recording
            .into_iter()
            .map(|(id, name)| DeviceRef { id, name })
            .collect(),
    })
}

/// Route une application (PID) vers un périphérique, ou la remet au
/// périphérique système si `device_id` est `None`.
pub fn set_app_route(pid: u32, flow: &str, device_id: Option<String>) -> Result<(), String> {
    let flow = app_routing::parse_flow(flow)?;
    app_routing::set_app_route(pid, flow, device_id)
}

/// Aperçu d'un profil : périphériques par défaut qu'il contient + routage
/// par application (processus et périphériques présents sur la machine).
pub fn preview_profile(path: &str) -> Result<PreviewResult, String> {
    let profile_path = PathBuf::from(path);
    if !profile_path.is_file() {
        return Err("Le profil n'existe plus".to_string());
    }
    let info = audio_config::preview_profile(&profile_path)?;
    let mut result = PreviewResult {
        info,
        applications: Vec::new(),
    };
    if profile_has_applications(&profile_path) {
        let (playback, recording) = current_devices();
        if let Ok(apps) =
            app_routing::preview_applications(&profile_path, &playback, &recording)
        {
            result.applications = apps;
        }
    }
    Ok(result)
}

/// Message de fin de restauration, avec le nombre d'éléments absents.
pub(crate) fn restore_message(missing: usize) -> String {
    let mut message = "Configuration restaurée".to_string();
    if missing > 0 {
        message.push_str(&format!(" · {} élément(s) absent(s)", missing));
    }
    message
}

/// Restaure un profil et renvoie le message de fin (avec le nombre
/// d'éléments absents). Si `backupBeforeRestore` est activé, la
/// configuration courante est d'abord sauvegardée dans le dossier de profils.
pub fn restore_profile(path: &str) -> Result<String, String> {
    let profile_path = PathBuf::from(path);
    if !profile_path.is_file() {
        return Err("Le profil n'existe plus".to_string());
    }
    let settings = settings::load()?;
    if settings.backup_before_restore {
        let folder = PathBuf::from(&settings.profiles_folder);
        let name = format!("Avant restauration {}.json", timestamp());
        let destination = profiles::unique_path(&folder, &name);
        run_export(&destination)?;
        let _ = profiles::prune_versions(&folder, settings.keep_versions);
    }

    let info = audio_config::restore_profile(&profile_path)?;

    // Routage par application : appliqué par le moteur interne Windows.
    let mut missing = info.missing;
    let mut warnings = Vec::new();
    let mut applied = info.applied;
    if profile_has_applications(&profile_path) {
        let (playback, recording) = current_devices();
        match app_routing::restore_applications_in_profile(
            &profile_path,
            &playback,
            &recording,
        ) {
            Ok(report) => {
                applied += report.applied;
                missing.extend(report.missing);
                warnings.extend(report.warnings);
                warnings.extend(report.errors);
            }
            Err(e) => missing.push(e),
        }
    }
    if !warnings.is_empty() {
        crate::logging::warn(&format!(
            "restauration : {applied} réglage(s) appliqué(s), avertissements : {warnings:?}"
        ));
    }
    Ok(restore_message(missing.len()))
}

/// Supprime un profil du dossier et renvoie le message de confirmation.
pub fn delete_profile(path: &str) -> Result<String, String> {
    let profile_path = PathBuf::from(path);
    if !profile_path.is_file() {
        return Err("Le profil n'existe plus".to_string());
    }
    std::fs::remove_file(&profile_path).map_err(|e| format!("Suppression impossible : {e}"))?;
    Ok("Profil supprimé".to_string())
}

/// Vérifie qu'un fichier est bien un profil JSON exploitable.
fn is_valid_profile(path: &Path) -> bool {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return false;
    };
    // Les profils exportés par PowerShell 5.1 commencent par un BOM UTF-8 :
    // sans le retirer, serde_json refuse un profil parfaitement valide.
    let raw = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
    match serde_json::from_str::<Value>(raw) {
        Ok(Value::Object(map)) => map.contains_key("Metadata"),
        _ => false,
    }
}

/// Importe un profil JSON choisi par l'utilisateur dans le dossier de
/// profils et renvoie le message de confirmation.
pub fn import_profile_from(source: &Path) -> Result<String, String> {
    if !is_valid_profile(source) {
        return Err("Ce fichier n’est pas un profil JSON valide".to_string());
    }
    let name = source
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "profil.json".into());
    let settings = settings::load()?;
    let folder = PathBuf::from(&settings.profiles_folder);
    std::fs::create_dir_all(&folder).map_err(|e| format!("{ERR_PROFILE_PATH} : {e}"))?;
    let destination = profiles::unique_path(&folder, &name);
    std::fs::copy(source, &destination)
        .map_err(|e| format!("Copie du profil impossible : {e}"))?;
    Ok("Profil importé".to_string())
}

/// Dossier de profils configuré et liste des profils qu'il contient.
pub fn profiles_folder() -> Result<ProfilesFolder, String> {
    let settings = settings::load()?;
    let folder = PathBuf::from(&settings.profiles_folder);
    std::fs::create_dir_all(&folder).map_err(|e| format!("{ERR_PROFILE_PATH} : {e}"))?;
    let profiles = profiles::list_profiles(&folder)?;
    Ok(ProfilesFolder {
        path: folder.to_string_lossy().to_string(),
        profiles,
    })
}

/// Enregistre un nouveau dossier de profils (choisi dans la boîte de
/// dialogue de l'interface) et renvoie les paramètres mis à jour.
pub fn set_profiles_folder(folder: &Path) -> Result<Settings, String> {
    let mut current = settings::load()?;
    current.profiles_folder = folder.to_string_lossy().to_string();
    settings::save(&current)?;
    Ok(current)
}

/// Ouvre le dossier des profils dans l'Explorateur Windows.
pub fn open_profiles_folder() -> Result<(), String> {
    let settings = settings::load()?;
    let folder = PathBuf::from(&settings.profiles_folder);
    std::fs::create_dir_all(&folder).map_err(|e| format!("{ERR_PROFILE_PATH} : {e}"))?;
    std::process::Command::new("explorer.exe")
        .arg(&folder)
        .spawn()
        .map_err(|e| format!("Ouverture du dossier impossible : {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_routing::DefaultDeviceInfo;

    #[test]
    fn timestamp_matches_reference_format() {
        let value = timestamp();
        assert_eq!(value.len(), 19);
        let bytes = value.as_bytes();
        assert_eq!(bytes[4], b'-');
        assert_eq!(bytes[7], b'-');
        assert_eq!(bytes[10], b' ');
        assert_eq!(bytes[13], b'-');
        assert_eq!(bytes[16], b'-');
    }

    #[test]
    fn valid_profile_detected() {
        let dir = profiles::temp_dir("acm-cmd");
        let good = dir.join("good.json");
        std::fs::write(
            &good,
            r#"{"Metadata":{"Version":"3.1"},"DefaultPlayback":{}}"#,
        )
        .unwrap();
        assert!(is_valid_profile(&good));
    }

    #[test]
    fn invalid_profiles_rejected() {
        let dir = profiles::temp_dir("acm-cmd");
        let not_json = dir.join("not-json.json");
        std::fs::write(&not_json, "ceci n'est pas du json").unwrap();
        assert!(!is_valid_profile(&not_json));

        let no_metadata = dir.join("no-metadata.json");
        std::fs::write(&no_metadata, r#"{"PlaybackDevices":[]}"#).unwrap();
        assert!(!is_valid_profile(&no_metadata));

        let missing = dir.join("missing.json");
        assert!(!is_valid_profile(&missing));
    }

    #[test]
    fn valid_profile_with_utf8_bom_detected() {
        let dir = profiles::temp_dir("acm-cmd");
        let bom = dir.join("bom.json");
        std::fs::write(
            &bom,
            "\u{feff}{\"Metadata\":{\"Version\":\"3.1\"}}",
        )
        .unwrap();
        assert!(is_valid_profile(&bom));
    }

    #[test]
    fn overview_serializes_flat_camel_case_payload() {
        // Contrat JSON de la vue d'ensemble : objet PLAT (aucune clé
        // imbriquée), camelCase — strictement identique à l'ancienne
        // réponse de l'action PowerShell `overview`.
        let overview = DeviceOverview {
            playback_count: 1,
            recording_count: 1,
            default_playback: Some(DefaultDeviceInfo {
                id: "{3.0.0.00000001}.{6C26BA7D}".into(),
                name: "Casque USB".into(),
                volume: Some(42.0),
            }),
            default_recording: None,
        };
        let value = serde_json::to_value(&overview).unwrap();
        assert_eq!(value["playbackCount"], 1);
        assert_eq!(value["recordingCount"], 1);
        assert_eq!(value["defaultPlayback"]["id"], "{3.0.0.00000001}.{6C26BA7D}");
        assert_eq!(value["defaultPlayback"]["name"], "Casque USB");
        assert_eq!(value["defaultPlayback"]["volume"], 42.0);
        assert!(value["defaultRecording"].is_null());
        assert!(value.get("devices").is_none(), "le payload doit rester plat");
    }

    #[test]
    fn restore_message_appends_missing_count() {
        assert_eq!(restore_message(0), "Configuration restaurée");
        assert_eq!(
            restore_message(1),
            "Configuration restaurée · 1 élément(s) absent(s)"
        );
    }
}
