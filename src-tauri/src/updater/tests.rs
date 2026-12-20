//! Tests de la mise à jour : unitaires (version, release, PE, installation,
//! retour arrière) et tests réseau réels ignorés par défaut.

use super::http::download;
use super::install::{
    install_staged, old_exe_path, replace_and_launch, rollback, staged_exe_path,
};
use super::verify::{
    is_newer, parse_release, parse_version, verify_exe_version, verify_pe_structure,
};
use super::*;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const RELEASE_URL: &str = "https://github.com/Endymi0n74/Audio-Config-Manager/releases/download/v2.0.0/Audio.Config.Manager.exe";

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "acm-updater-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Dossier de test avec un exécutable « ancien » et un « nouveau ».
fn sandbox(name: &str) -> (PathBuf, PathBuf, PathBuf) {
    let dir = temp_dir(name);
    let exe = dir.join("App.exe");
    let staged = dir.join("App.new.exe");
    std::fs::write(&exe, b"OLD").unwrap();
    std::fs::write(&staged, b"NEW").unwrap();
    (dir, exe, staged)
}

fn write_token(token: &Path, version: &str) {
    std::fs::write(token, version).unwrap();
}

/// Vérifie qu'un échec de mise à jour a bien restauré l'ancien exe.
fn assert_rolled_back(
    result: Result<(), String>,
    dir: &Path,
    exe: &Path,
    expected_message: &str,
) {
    let message = result.expect_err("la mise à jour aurait dû échouer");
    assert!(message.contains(expected_message), "message inattendu : {message}");
    assert_eq!(std::fs::read(exe).unwrap(), b"OLD");
    assert!(!old_exe_path(exe).exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn version_comparison() {
    assert!(is_newer("v2.1.0", "2.0.0"));
    assert!(is_newer("2.0.1", "2.0.0"));
    assert!(is_newer("3.0.0", "2.9.9"));
    assert!(!is_newer("v2.0.0", "2.0.0"));
    assert!(!is_newer("v1.9.9", "2.0.0"));
    assert!(!is_newer("invalid", "2.0.0"));
    assert!(!is_newer("v2.1.0", "invalide"));
}

#[test]
fn parse_version_handles_prefix_and_suffix() {
    assert_eq!(parse_version("v2.0.0"), Some((2, 0, 0)));
    assert_eq!(parse_version("2.1.3-beta"), Some((2, 1, 3)));
    assert_eq!(parse_version("3"), Some((3, 0, 0)));
    assert_eq!(parse_version("abc"), None);
}

#[test]
fn release_with_newer_version_selects_exe_asset() {
    let json = r#"{
        "tag_name": "v2.1.0",
        "assets": [
            {"name": "notes.txt", "browser_download_url": "https://example.com/notes.txt"},
            {"name": "Audio.Config.Manager.exe", "browser_download_url": "https://example.com/app.exe"}
        ]
    }"#;
    let info = parse_release(json, "2.0.0").unwrap().unwrap();
    assert_eq!(info.version, "2.1.0");
    assert_eq!(info.url, "https://example.com/app.exe");
}

#[test]
fn release_with_same_version_is_not_an_update() {
    let json = r#"{"tag_name": "v2.0.0", "assets": []}"#;
    assert_eq!(parse_release(json, "2.0.0").unwrap(), None);
}

#[test]
fn release_without_exe_asset_is_an_error() {
    let json = r#"{"tag_name": "v2.1.0", "assets": [{"name": "notes.txt", "browser_download_url": "https://example.com/notes.txt"}]}"#;
    assert!(parse_release(json, "2.0.0").is_err());
}

#[test]
fn invalid_json_is_an_error() {
    assert!(parse_release("not json", "2.0.0").is_err());
}

#[test]
fn pe_structure_rejects_bad_files() {
    assert!(verify_pe_structure(b"").is_err());
    assert!(verify_pe_structure(b"not an exe at all, definitely not a PE file....").is_err());
    // En-tête MZ + offset PE invalide (fichier trop court pour l'en-tête PE).
    let mut fake = vec![0u8; 0x80];
    fake[0] = b'M';
    fake[1] = b'Z';
    fake[0x3c] = 0x40;
    assert!(verify_pe_structure(&fake).is_err());
    // PE valide en apparence mais subsystem = console (3).
    let mut fake = vec![0u8; 0xC0];
    fake[0] = b'M';
    fake[1] = b'Z';
    fake[0x3c] = 0x40;
    let pe = 0x40usize;
    fake[pe..pe + 4].copy_from_slice(b"PE\0\0");
    fake[pe + 0x18..pe + 0x1a].copy_from_slice(&0x20Bu16.to_le_bytes());
    fake[pe + 0x5C..pe + 0x5e].copy_from_slice(&3u16.to_le_bytes());
    assert!(verify_pe_structure(&fake).is_err());
    // Subsystem GUI (2) : accepté.
    fake[pe + 0x5C..pe + 0x5e].copy_from_slice(&2u16.to_le_bytes());
    assert!(verify_pe_structure(&fake).is_ok());
}

#[test]
fn install_staged_replaces_exe_and_keeps_backup() {
    let (dir, exe, staged) = sandbox("install");
    let old = install_staged(&exe, &staged).unwrap();
    assert_eq!(std::fs::read(&exe).unwrap(), b"NEW");
    assert_eq!(std::fs::read(&old).unwrap(), b"OLD");
    assert!(!staged.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn install_staged_restores_old_exe_when_move_fails() {
    let dir = temp_dir("install-fail");
    let exe = dir.join("App.exe");
    let missing_staged = dir.join("absent.new.exe");
    std::fs::write(&exe, b"OLD").unwrap();
    assert!(install_staged(&exe, &missing_staged).is_err());
    assert_eq!(std::fs::read(&exe).unwrap(), b"OLD");
    assert!(!old_exe_path(&exe).exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rollback_restores_previous_exe() {
    let (dir, exe, staged) = sandbox("rollback");
    let old = install_staged(&exe, &staged).unwrap();
    rollback(&exe, &old).unwrap();
    assert_eq!(std::fs::read(&exe).unwrap(), b"OLD");
    assert!(!old.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Si le lancement de la nouvelle instance échoue, l'ancien exe revient.
#[test]
fn launch_failure_rolls_back() {
    let (dir, exe, staged) = sandbox("launch-fail");
    let result = replace_and_launch(&exe, &staged, "9.9.9", Duration::from_secs(5), |_, _| {
        Command::new("chemin-inexistant-acm-test.exe").spawn()
    });
    assert_rolled_back(result, &dir, &exe, "restaurée");
}

/// Si la nouvelle instance s'arrête avec un code d'erreur avant de
/// confirmer, l'ancien exe est restauré.
#[test]
fn early_crash_rolls_back() {
    let (dir, exe, staged) = sandbox("crash");
    let result = replace_and_launch(&exe, &staged, "9.9.9", Duration::from_secs(5), |_, _| {
        Command::new("cmd").args(["/C", "exit 3"]).spawn()
    });
    assert_rolled_back(result, &dir, &exe, "restaurée");
}

/// Si la nouvelle instance ne confirme jamais son démarrage (blocage),
/// elle est arrêtée et l'ancien exe est restauré.
#[test]
fn missing_confirmation_times_out_and_rolls_back() {
    let (dir, exe, staged) = sandbox("timeout");
    let result = replace_and_launch(&exe, &staged, "9.9.9", Duration::from_millis(300), |_, _| {
        Command::new("ping")
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
    });
    assert_rolled_back(result, &dir, &exe, "restaurée");
}

/// Une confirmation portant une autre version que celle attendue est
/// refusée et déclenche le retour arrière.
#[test]
fn wrong_confirmation_version_rolls_back() {
    let (dir, exe, staged) = sandbox("wrong-token");
    let result = replace_and_launch(
        &exe,
        &staged,
        "9.9.9",
        Duration::from_secs(5),
        |_, token| {
            write_token(token, "0.0.1");
            Command::new("ping")
                .args(["-n", "30", "127.0.0.1"])
                .stdout(std::process::Stdio::null())
                .spawn()
        },
    );
    assert_rolled_back(result, &dir, &exe, "version inattendue");
}

/// Confirmation valide : la mise à jour est validée, nouvel exe en place,
/// ancien en sauvegarde, jeton supprimé.
#[test]
fn confirmed_start_keeps_new_exe() {
    let (dir, exe, staged) = sandbox("confirmed");
    let seen_token: Arc<Mutex<Option<PathBuf>>> = Arc::new(Mutex::new(None));
    let seen_clone = seen_token.clone();
    let result = replace_and_launch(&exe, &staged, "9.9.9", Duration::from_secs(5), move |_, token| {
        *seen_clone.lock().unwrap() = Some(token.to_path_buf());
        write_token(token, "9.9.9");
        Command::new("cmd").args(["/C", "exit 0"]).spawn()
    });
    assert!(result.is_ok());
    assert_eq!(std::fs::read(&exe).unwrap(), b"NEW");
    assert_eq!(std::fs::read(old_exe_path(&exe)).unwrap(), b"OLD");
    let token = seen_token.lock().unwrap().clone().unwrap();
    assert!(!token.exists(), "le jeton de confirmation doit être supprimé");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Test réseau réel (ignoré par défaut) : interroge l'API GitHub via
/// WinHTTP. Ne télécharge ni n'installe rien.
#[test]
#[ignore]
fn live_check_latest_reaches_github() {
    let result = check_latest();
    assert!(result.is_ok(), "check_latest a échoué : {result:?}");
}

/// Test réseau réel (ignoré par défaut) : télécharge l'exécutable de la
/// release v2.0.0 (suit la redirection GitHub → CDN) et contrôle sa
/// version Windows. N'installe rien.
#[test]
#[ignore]
fn live_download_and_version_check() {
    let bytes = download(RELEASE_URL).expect("téléchargement de la release impossible");
    verify_pe_structure(&bytes).expect("structure PE invalide");
    let dir = temp_dir("download");
    let file = dir.join("Audio Config Manager.exe");
    std::fs::write(&file, &bytes).unwrap();
    verify_exe_version(&file, "2.0.0").expect("version 2.0.0 attendue");
    assert!(
        verify_exe_version(&file, "9.9.9").is_err(),
        "une mauvaise version attendue doit être refusée"
    );
    // Version attendue invalide → refus.
    assert!(verify_exe_version(&file, "abc").is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Test réel de bout en bout (ignoré par défaut) : nécessite l'exécutable
/// local compilé (`cargo build --bin audio-config-manager`). Dans un
/// dossier temporaire, un exécutable en cours d'exécution (copie de
/// ping.exe renommée) est remplacé par l'exécutable local (code actuel,
/// qui gère `--update-confirm`). La nouvelle instance est lancée avec
/// `--update-confirm` : son interface s'ouvre, écrit le jeton de
/// confirmation, et la mise à jour est validée. La fenêtre s'ouvre
/// brièvement puis le test ferme l'instance.
#[test]
#[ignore]
fn live_update_replaces_running_exe_and_relaunches() {
    // L'exécutable de test vit sous target/debug/build/... : on remonte
    // les dossiers parents pour trouver target/debug/audio-config-manager.exe.
    let current = std::env::current_exe().unwrap();
    let local_exe = current
        .ancestors()
        .map(|dir| dir.join("audio-config-manager.exe"))
        .find(|candidate| candidate.is_file())
        .expect("compiler d'abord : cargo build --bin audio-config-manager");
    let dir = temp_dir("live");
    let exe = dir.join("Audio Config Manager.exe");
    std::fs::copy(r"C:\Windows\System32\PING.EXE", &exe).expect("copie de ping.exe");
    let mut running = Command::new(&exe)
        .args(["-n", "30", "127.0.0.1"])
        .stdout(std::process::Stdio::null())
        .spawn()
        .expect("lancement du processus à remplacer");
    std::thread::sleep(Duration::from_millis(400));

    // Le « nouvel exécutable » est l'exécutable local (même code que
    // l'application, version courante).
    let staged = staged_exe_path(&exe);
    std::fs::copy(&local_exe, &staged).expect("copie de l'exécutable local");
    verify_exe_version(&staged, CURRENT_VERSION)
        .expect("l'exe local doit porter la version courante");
    let expected_len = std::fs::metadata(&staged).unwrap().len();

    let new_pid: Arc<Mutex<Option<u32>>> = Arc::new(Mutex::new(None));
    let pid_clone = new_pid.clone();
    let result = replace_and_launch(
        &exe,
        &staged,
        CURRENT_VERSION,
        Duration::from_secs(30),
        move |path, token| {
            let child = Command::new(path).arg(CONFIRM_ARG).arg(token).spawn()?;
            *pid_clone.lock().unwrap() = Some(child.id());
            Ok(child)
        },
    );
    let old = old_exe_path(&exe);
    let old_was_running = running.try_wait().unwrap().is_none();
    let _ = running.kill();
    let _ = running.wait();
    // Ferme la nouvelle instance lancée par le test.
    if let Some(pid) = *new_pid.lock().unwrap() {
        let _ = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/F"])
            .output();
    }
    let result_ok = result.is_ok();
    let result_debug = format!("{result:?}");
    assert!(result_ok, "mise à jour réelle échouée : {result_debug}");
    assert!(old_was_running, "le processus à remplacer aurait dû être actif");
    assert!(old.is_file(), "sauvegarde *.old.exe absente");
    verify_exe_version(&exe, CURRENT_VERSION).expect("le nouvel exe doit être en 2.1.0");
    // L'exécutable en place est bien le nouvel exe, pas l'ancien.
    assert_eq!(std::fs::metadata(&exe).unwrap().len(), expected_len);
    for _ in 0..20 {
        if std::fs::remove_dir_all(&dir).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}
