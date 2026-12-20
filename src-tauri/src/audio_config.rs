//! Configuration audio des profils (sauvegarde, aperçu, restauration) en
//! **Rust pur** — remplace le script PowerShell `audio-config-manager.ps1`
//! et le module AudioDeviceCmdlets.
//!
//! Le format JSON produit est strictement celui de l'application de
//! référence v3.1 (voir docs/SCHEMA.md) : `Metadata` (ComputerName,
//! Timestamp ISO 8601, Version « 3.1 »), `PlaybackDevices`,
//! `RecordingDevices`, `DefaultPlayback`, `DefaultRecording`. La section
//! `applications` est ajoutée ensuite par `app_routing`.
//!
//! Les appels Windows (énumération WASAPI, `IPolicyConfig` pour le
//! périphérique par défaut, `IAudioEndpointVolume` pour les volumes) sont
//! dans `app_routing::devices` ; ce module ne fait que la logique de profil.

use crate::app_routing::{
    apply_audio_state, capture_audio_state, AudioDeviceState, AudioStateSnapshot,
};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Version du format de profil (identique à l'application de référence).
pub const PROFILE_VERSION: &str = "3.1";

/// Périphérique d'un profil — clés JSON historiques `ID`, `Name`, `Volume`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProfileDevice {
    #[serde(rename = "ID")]
    pub id: String,
    #[serde(rename = "Name")]
    pub name: String,
    #[serde(rename = "Volume", default)]
    pub volume: Option<f64>,
}

/// Métadonnées d'un profil (`Metadata`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProfileMetadata {
    #[serde(rename = "ComputerName", default)]
    pub computer_name: String,
    #[serde(rename = "Timestamp", default)]
    pub timestamp: String,
    #[serde(rename = "Version", default)]
    pub version: String,
}

impl Default for ProfileMetadata {
    fn default() -> Self {
        ProfileMetadata {
            computer_name: String::new(),
            timestamp: String::new(),
            version: PROFILE_VERSION.to_string(),
        }
    }
}

/// Partie « périphériques » d'un profil (la section `applications` est
/// ignorée à la lecture : serde ne conserve que les champs connus).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProfileAudio {
    #[serde(rename = "Metadata", default)]
    pub metadata: ProfileMetadata,
    #[serde(rename = "PlaybackDevices", default)]
    pub playback_devices: Vec<ProfileDevice>,
    #[serde(rename = "RecordingDevices", default)]
    pub recording_devices: Vec<ProfileDevice>,
    #[serde(rename = "DefaultPlayback", default)]
    pub default_playback: Option<ProfileDevice>,
    #[serde(rename = "DefaultRecording", default)]
    pub default_recording: Option<ProfileDevice>,
}

/// Aperçu d'un profil : périphériques par défaut enregistrés et présence
/// sur la machine courante (même forme que l'ancien script `preview`).
#[derive(Debug, Clone, PartialEq)]
pub struct PreviewInfo {
    pub playback_name: Option<String>,
    pub playback_volume: Option<f64>,
    pub playback_found: bool,
    pub recording_name: Option<String>,
    pub recording_volume: Option<f64>,
    pub recording_found: bool,
}

/// Résultat d'une restauration : nombre de réglages appliqués et
/// périphériques par défaut introuvables.
#[derive(Debug, Clone, PartialEq)]
pub struct RestoreInfo {
    pub applied: u32,
    pub missing: Vec<String>,
}

/// Arrondit un volume en % au dixième (les profils PowerShell écrivaient
/// des valeurs comme `42.0` ; le scalaire flottant vaut `41.999…`).
fn round_volume(volume: f64) -> f64 {
    (volume.clamp(0.0, 100.0) * 10.0).round() / 10.0
}

fn to_profile_device(state: &AudioDeviceState) -> ProfileDevice {
    ProfileDevice {
        id: state.id.clone(),
        name: state.name.clone(),
        volume: state.volume.map(round_volume),
    }
}

fn to_state(device: &ProfileDevice) -> AudioDeviceState {
    AudioDeviceState {
        id: device.id.clone(),
        name: device.name.clone(),
        volume: device.volume,
    }
}

/// Construit le document de profil à partir d'une photo audio (fonction
/// pure, testable sans matériel).
fn build_profile(
    snapshot: &AudioStateSnapshot,
    computer_name: &str,
    timestamp: &str,
) -> ProfileAudio {
    ProfileAudio {
        metadata: ProfileMetadata {
            computer_name: computer_name.to_string(),
            timestamp: timestamp.to_string(),
            version: PROFILE_VERSION.to_string(),
        },
        playback_devices: snapshot.playback.iter().map(to_profile_device).collect(),
        recording_devices: snapshot.recording.iter().map(to_profile_device).collect(),
        default_playback: snapshot.default_playback.as_ref().map(to_profile_device),
        default_recording: snapshot.default_recording.as_ref().map(to_profile_device),
    }
}

/// Contenu d'un profil à appliquer (côté `apply_audio_state`).
fn snapshot_from_profile(document: &ProfileAudio) -> AudioStateSnapshot {
    AudioStateSnapshot {
        playback: document.playback_devices.iter().map(to_state).collect(),
        recording: document.recording_devices.iter().map(to_state).collect(),
        default_playback: document.default_playback.as_ref().map(to_state),
        default_recording: document.default_recording.as_ref().map(to_state),
    }
}

/// Lit un profil JSON en ignorant le BOM UTF-8 (les profils exportés par
/// PowerShell 5.1 en portent un).
fn read_profile(profile_path: &Path) -> Result<ProfileAudio, String> {
    let bytes = std::fs::read(profile_path).map_err(|e| format!("Profil illisible : {e}"))?;
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
    serde_json::from_slice(bytes).map_err(|e| format!("Profil JSON invalide : {e}"))
}

/// Nom de la machine inscrit dans `Metadata.ComputerName` : variable
/// d'environnement `COMPUTERNAME`, sinon API Windows `GetComputerNameExW`
/// (processus lancés sans cet héritage d'environnement).
fn computer_name() -> String {
    resolve_computer_name(std::env::var("COMPUTERNAME").ok().as_deref())
}

/// Partie testable : valeur de `COMPUTERNAME` (absente ou vide → repli API).
fn resolve_computer_name(env_value: Option<&str>) -> String {
    if let Some(name) = env_value {
        let trimmed = name.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    system_computer_name().unwrap_or_default()
}

#[cfg(windows)]
fn system_computer_name() -> Option<String> {
    use std::os::windows::ffi::OsStringExt;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetComputerNameExW(name_type: i32, buffer: *mut u16, size: *mut u32) -> i32;
    }

    // ComputerNameNetBIOS = 0 (même valeur que %COMPUTERNAME%).
    let mut size: u32 = 256;
    let mut buffer = vec![0u16; size as usize];
    let ok = unsafe { GetComputerNameExW(0, buffer.as_mut_ptr(), &mut size) };
    if ok == 0 || size == 0 {
        return None;
    }
    let len = (size as usize).min(buffer.len());
    let name = std::ffi::OsString::from_wide(&buffer[..len])
        .to_string_lossy()
        .trim()
        .to_string();
    if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

#[cfg(not(windows))]
fn system_computer_name() -> Option<String> {
    None
}

/// Écrit un profil (format v3.1) à `destination` à partir de l'état audio
/// courant : périphériques actifs + volumes, défauts, métadonnées.
pub fn export_profile(destination: &Path) -> Result<(), String> {
    let snapshot = capture_audio_state()?;
    let computer_name = computer_name();
    let timestamp = chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::AutoSi, false);
    let document = build_profile(&snapshot, &computer_name, &timestamp);
    if let Some(parent) = destination.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Création du dossier impossible : {e}"))?;
        }
    }
    let json = serde_json::to_string_pretty(&document)
        .map_err(|e| format!("Sérialisation du profil impossible : {e}"))?;
    std::fs::write(destination, json).map_err(|e| format!("Écriture du profil impossible : {e}"))
}

/// Un périphérique enregistré existe-t-il parmi les périphériques actifs ?
/// Identifiant d'abord, puis nom exact, sans tenir compte de la casse.
fn device_found(devices: &[AudioDeviceState], saved: &ProfileDevice) -> bool {
    devices.iter().any(|device| {
        device.id.eq_ignore_ascii_case(&saved.id)
            || device.name.eq_ignore_ascii_case(&saved.name)
    })
}

/// Aperçu d'un profil à partir de la photo audio courante (fonction pure).
fn preview_from_snapshot(document: &ProfileAudio, snapshot: &AudioStateSnapshot) -> PreviewInfo {
    let (playback_name, playback_volume, playback_found) = match &document.default_playback {
        Some(saved) => (
            Some(saved.name.clone()),
            saved.volume,
            device_found(&snapshot.playback, saved),
        ),
        None => (None, None, false),
    };
    let (recording_name, recording_volume, recording_found) = match &document.default_recording {
        Some(saved) => (
            Some(saved.name.clone()),
            saved.volume,
            device_found(&snapshot.recording, saved),
        ),
        None => (None, None, false),
    };
    PreviewInfo {
        playback_name,
        playback_volume,
        playback_found,
        recording_name,
        recording_volume,
        recording_found,
    }
}

/// Aperçu d'un profil : indique si ses périphériques par défaut existent
/// sur la machine courante.
pub fn preview_profile(profile_path: &Path) -> Result<PreviewInfo, String> {
    let document = read_profile(profile_path)?;
    let snapshot = capture_audio_state()?;
    Ok(preview_from_snapshot(&document, &snapshot))
}

/// Restaure un profil : périphériques par défaut (rôles console et
/// multimédia), volumes de tous les périphériques enregistrés. Les
/// périphériques par défaut absents sont listés dans `missing`.
pub fn restore_profile(profile_path: &Path) -> Result<RestoreInfo, String> {
    let document = read_profile(profile_path)?;
    let report = apply_audio_state(snapshot_from_profile(&document))?;
    if !report.warnings.is_empty() || !report.errors.is_empty() {
        crate::logging::warn(&format!(
            "restauration : {} réglage(s) appliqué(s), avertissements : {:?}, erreurs : {:?}",
            report.applied, report.warnings, report.errors
        ));
    }
    if report.applied == 0 {
        if let Some(first_error) = report.errors.first() {
            return Err(format!("Restauration impossible : {first_error}"));
        }
    }
    Ok(RestoreInfo {
        applied: report.applied,
        missing: report.missing,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn computer_name_is_resolved_on_windows() {
        assert_eq!(resolve_computer_name(Some("PC-TEST")), "PC-TEST");
        assert_eq!(resolve_computer_name(Some("  PC-ESPACES  ")), "PC-ESPACES");
        // Variable absente ou vide → repli sur l'API Windows.
        assert!(!resolve_computer_name(None).is_empty());
        assert!(!resolve_computer_name(Some("   ")).is_empty());
        assert!(!computer_name().is_empty());
    }

    fn sample_snapshot() -> AudioStateSnapshot {
        AudioStateSnapshot {
            playback: vec![AudioDeviceState {
                id: "{0.0.0.00000000}.{aaaa}".into(),
                name: "Casque USB".into(),
                volume: Some(41.96),
            }],
            recording: vec![AudioDeviceState {
                id: "{0.0.1.00000000}.{bbbb}".into(),
                name: "Micro USB".into(),
                volume: None,
            }],
            default_playback: Some(AudioDeviceState {
                id: "{0.0.0.00000000}.{aaaa}".into(),
                name: "Casque USB".into(),
                volume: Some(41.96),
            }),
            default_recording: None,
        }
    }

    #[test]
    fn profile_serializes_reference_schema() {
        let document = build_profile(
            &sample_snapshot(),
            "PC-TEST",
            "2026-12-19T10:00:00+01:00",
        );
        let value = serde_json::to_value(&document).unwrap();
        assert_eq!(value["Metadata"]["ComputerName"], "PC-TEST");
        assert_eq!(value["Metadata"]["Timestamp"], "2026-12-19T10:00:00+01:00");
        assert_eq!(value["Metadata"]["Version"], "3.1");
        assert_eq!(value["PlaybackDevices"][0]["ID"], "{0.0.0.00000000}.{aaaa}");
        assert_eq!(value["PlaybackDevices"][0]["Name"], "Casque USB");
        assert_eq!(value["PlaybackDevices"][0]["Volume"], 42.0);
        assert_eq!(value["RecordingDevices"][0]["Name"], "Micro USB");
        assert!(value["RecordingDevices"][0]["Volume"].is_null());
        assert_eq!(value["DefaultPlayback"]["Name"], "Casque USB");
        assert!(value["DefaultRecording"].is_null());
        assert!(value.get("playbackDevices").is_none(), "clés historiques attendues");
    }

    #[test]
    fn profile_round_trips_through_json() {
        let document = build_profile(&sample_snapshot(), "PC-TEST", "2026-12-19T10:00:00Z");
        let json = serde_json::to_string_pretty(&document).unwrap();
        let back: ProfileAudio = serde_json::from_str(&json).unwrap();
        assert_eq!(back, document);
    }

    #[test]
    fn read_profile_accepts_utf8_bom_and_ignores_applications() {
        let dir = crate::profiles::temp_dir("acm-profile");
        let path = dir.join("bom.json");
        let raw = "\u{feff}{\"Metadata\":{\"Version\":\"3.1\"},\"PlaybackDevices\":[],\"applications\":[{\"processName\":\"x\"}],\"DefaultPlayback\":{\"ID\":\"{0.0.0.00000000}.{aaaa}\",\"Name\":\"Casque USB\",\"Volume\":50}}";
        std::fs::write(&path, raw).unwrap();
        let document = read_profile(&path).unwrap();
        assert_eq!(document.metadata.version, "3.1");
        assert_eq!(document.default_playback.unwrap().name, "Casque USB");
    }

    #[test]
    fn read_profile_rejects_invalid_json() {
        let dir = crate::profiles::temp_dir("acm-profile");
        let path = dir.join("bad.json");
        std::fs::write(&path, "ceci n'est pas du json").unwrap();
        assert!(read_profile(&path).is_err());
        assert!(read_profile(&dir.join("missing.json")).is_err());
    }

    #[test]
    fn preview_matches_by_id_then_by_name() {
        let snapshot = sample_snapshot();
        let mut document = build_profile(&snapshot, "PC", "t");
        // Même identifiant → trouvé.
        let preview = preview_from_snapshot(&document, &snapshot);
        assert!(preview.playback_found);
        assert_eq!(preview.playback_name.as_deref(), Some("Casque USB"));
        assert_eq!(preview.playback_volume, Some(42.0));
        assert!(!preview.recording_found);
        assert!(preview.recording_name.is_none());

        // Identifiant inconnu mais nom identique → trouvé (règle Find-Device).
        document.default_playback = Some(ProfileDevice {
            id: "{0.0.0.00000000}.{unknown}".into(),
            name: "casque usb".into(),
            volume: Some(80.0),
        });
        assert!(preview_from_snapshot(&document, &snapshot).playback_found);

        // Ni l'un ni l'autre → introuvable.
        document.default_playback = Some(ProfileDevice {
            id: "{0.0.0.00000000}.{unknown}".into(),
            name: "Ancien casque".into(),
            volume: None,
        });
        assert!(!preview_from_snapshot(&document, &snapshot).playback_found);
    }

    #[test]
    #[ignore = "test matériel : lit la configuration audio réelle (aucune modification)"]
    fn live_profile_engine_round_trip() {
        let dir = crate::profiles::temp_dir("acm-live");

        // 1. Export réel → format v3.1, périphériques actifs présents.
        let exported = dir.join("live.json");
        export_profile(&exported).unwrap();
        let document = read_profile(&exported).unwrap();
        assert_eq!(document.metadata.version, "3.1");
        assert!(!document.metadata.computer_name.is_empty());
        assert!(!document.metadata.timestamp.is_empty());
        assert!(
            !document.playback_devices.is_empty() || !document.recording_devices.is_empty(),
            "au moins un périphérique actif attendu"
        );
        assert!(
            document.playback_devices.iter().all(|d| d.volume.is_some()),
            "chaque sortie active doit avoir un volume lisible"
        );

        // 2. Aperçu réel : les défauts exportés existent sur la machine.
        let preview = preview_profile(&exported).unwrap();
        if let Some(default_playback) = &document.default_playback {
            assert_eq!(
                preview.playback_name.as_deref(),
                Some(default_playback.name.as_str())
            );
            assert!(preview.playback_found, "le défaut de sortie exporté doit être trouvé");
        }
        if let Some(default_recording) = &document.default_recording {
            assert_eq!(
                preview.recording_name.as_deref(),
                Some(default_recording.name.as_str())
            );
            assert!(preview.recording_found, "le défaut d'entrée exporté doit être trouvé");
        }

        // 3. Restauration sans effet : profil vide → aucun réglage appliqué.
        let empty = dir.join("empty.json");
        std::fs::write(
            &empty,
            r#"{"Metadata":{"Version":"3.1"},"PlaybackDevices":[],"RecordingDevices":[],"DefaultPlayback":null,"DefaultRecording":null}"#,
        )
        .unwrap();
        let info = restore_profile(&empty).unwrap();
        assert_eq!(info.applied, 0);
        assert!(info.missing.is_empty());

        // 4. Défaut introuvable → signalé dans `missing`, rien de modifié.
        let missing = dir.join("missing.json");
        std::fs::write(
            &missing,
            r#"{"Metadata":{"Version":"3.1"},"DefaultPlayback":{"ID":"{0.0.0.00000000}.{deadbeef}","Name":"Périphérique inexistant XYZ","Volume":50}}"#,
        )
        .unwrap();
        let info = restore_profile(&missing).unwrap();
        assert_eq!(info.applied, 0);
        assert_eq!(info.missing, vec!["Périphérique inexistant XYZ".to_string()]);

        // 5. Défaut identique au défaut courant (aucun changement audible) :
        //    `IPolicyConfig::SetDefaultEndpoint` (rôles console + multimédia)
        //    est réellement exécuté et le défaut reste le même.
        if let Some(default_playback) = &document.default_playback {
            let noop = dir.join("noop-default.json");
            let profile = serde_json::json!({
                "Metadata": { "ComputerName": "test", "Timestamp": "t", "Version": "3.1" },
                "PlaybackDevices": [],
                "RecordingDevices": [],
                "DefaultPlayback": {
                    "ID": default_playback.id,
                    "Name": default_playback.name,
                    "Volume": null
                }
            });
            std::fs::write(&noop, profile.to_string()).unwrap();
            match restore_profile(&noop) {
                Ok(info) if info.applied == 1 => {
                    let after = capture_audio_state().unwrap();
                    assert_eq!(
                        after.default_playback.as_ref().map(|d| d.id.as_str()),
                        Some(default_playback.id.as_str()),
                        "le défaut de sortie doit rester le même après restauration"
                    );
                }
                Ok(info) => {
                    panic!("SetDefaultEndpoint non appliqué : applied={}", info.applied);
                }
                Err(e) if e.contains("80070032") => {
                    println!("SKIP session distante : SetDefaultEndpoint refusé ({e})");
                }
                Err(e) => panic!("restauration du défaut courant impossible : {e}"),
            }
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn snapshot_from_profile_maps_everything() {
        let document = ProfileAudio {
            metadata: ProfileMetadata::default(),
            playback_devices: vec![ProfileDevice {
                id: "p1".into(),
                name: "Sortie".into(),
                volume: Some(10.0),
            }],
            recording_devices: vec![],
            default_playback: Some(ProfileDevice {
                id: "p1".into(),
                name: "Sortie".into(),
                volume: Some(10.0),
            }),
            default_recording: None,
        };
        let snapshot = snapshot_from_profile(&document);
        assert_eq!(snapshot.playback.len(), 1);
        assert_eq!(snapshot.playback[0].volume, Some(10.0));
        assert!(snapshot.recording.is_empty());
        assert!(snapshot.default_playback.is_some());
        assert!(snapshot.default_recording.is_none());
    }
}
