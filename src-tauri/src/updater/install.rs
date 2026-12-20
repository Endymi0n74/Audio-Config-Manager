//! Installation de la mise à jour : téléchargement contrôlé, remplacement
//! atomique de l'exécutable, confirmation de démarrage par la nouvelle
//! instance, retour arrière et nettoyage de la sauvegarde `*.old.exe`.

use super::http::download;
use super::verify::{verify_exe_version, verify_pe_structure};
use super::{error, UpdateInfo, CONFIRM_ARG, CURRENT_VERSION, HEALTH_TIMEOUT};
use std::convert::Infallible;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

/// Délai avant que la nouvelle instance ne supprime la sauvegarde `*.old.exe`
/// (doit rester supérieur à `HEALTH_TIMEOUT` pour permettre le retour arrière
/// de l'ancien processus).
const OLD_EXE_CLEANUP_DELAY: Duration = Duration::from_secs(20);
/// Période de vérification de la confirmation de démarrage.
const CONFIRM_POLL: Duration = Duration::from_millis(100);

// ---------------------------------------------------------------------------
// Téléchargement, remplacement de l'exécutable et retour arrière
// ---------------------------------------------------------------------------

/// Chemin voisin de `exe` avec le suffixe `suffix` (ex. « .old.exe »).
fn sibling_path(exe: &Path, suffix: &str) -> PathBuf {
    let stem = exe
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_string())
        .unwrap_or_else(|| "Audio Config Manager".to_string());
    exe.with_file_name(format!("{stem}{suffix}"))
}

/// Fichier « ancien exécutable » voisin (sauvegarde créée lors d'une mise à jour).
pub(super) fn old_exe_path(exe: &Path) -> PathBuf {
    sibling_path(exe, ".old.exe")
}

/// Fichier temporaire voisin recevant l'exécutable téléchargé avant contrôle.
pub(super) fn staged_exe_path(exe: &Path) -> PathBuf {
    sibling_path(exe, ".new.exe")
}

/// Jeton unique dans %TEMP% confirmant le démarrage de la nouvelle instance.
fn update_token_path() -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!(
        "acm-update-{}-{nanos}.ok",
        std::process::id()
    ))
}

/// Appelé par la nouvelle instance après la création de son interface :
/// écrit la version courante dans le jeton de confirmation (écriture
/// atomique via un fichier `.part`).
pub fn write_confirmation(token: &Path) {
    let part = token.with_extension("part");
    if std::fs::write(&part, CURRENT_VERSION).is_ok() {
        let _ = std::fs::rename(&part, token);
    }
}

/// Télécharge l'exécutable de la release, le contrôle (structure PE puis
/// version Windows attendue) et l'écrit à côté de `exe` (fichier `*.new.exe`).
fn download_and_stage(info: &UpdateInfo, exe: &Path) -> Result<PathBuf, String> {
    let bytes = download(&info.url)?;
    verify_pe_structure(&bytes)?;
    let staged = staged_exe_path(exe);
    std::fs::write(&staged, &bytes).map_err(|e| error(format!("écriture du fichier ({e})")))?;
    if let Err(error) = verify_exe_version(&staged, &info.version) {
        let _ = std::fs::remove_file(&staged);
        return Err(error);
    }
    Ok(staged)
}

/// Met le nouvel exécutable en place : l'ancien est renommé `*.old.exe`
/// (Windows autorise le renommage d'un exe en cours d'exécution), puis le
/// nouveau fichier est déplacé sur le chemin final par un renommage atomique.
/// En cas d'échec, l'ancien exécutable est remis en place.
pub(super) fn install_staged(exe: &Path, staged: &Path) -> Result<PathBuf, String> {
    let old = old_exe_path(exe);
    let _ = std::fs::remove_file(&old);
    if let Err(e) = std::fs::rename(exe, &old) {
        let _ = std::fs::remove_file(staged);
        return Err(error(format!("déplacement de l'ancien exécutable ({e})")));
    }
    if let Err(e) = std::fs::rename(staged, exe) {
        let _ = std::fs::rename(&old, exe);
        let _ = std::fs::remove_file(staged);
        return Err(error(format!(
            "mise en place du nouvel exécutable ({e}) — ancienne version conservée"
        )));
    }
    Ok(old)
}

/// Retour arrière : retire le nouvel exécutable et remet la sauvegarde
/// `*.old.exe` à sa place. Renvoie une erreur si la restauration elle-même
/// échoue (la sauvegarde est alors signalée à l'utilisateur).
pub(super) fn rollback(exe: &Path, old: &Path) -> Result<(), String> {
    if exe.exists() {
        std::fs::remove_file(exe)
            .map_err(|e| format!("suppression du nouvel exécutable impossible : {e}"))?;
    }
    std::fs::rename(old, exe)
        .map_err(|e| format!("restauration de l'ancien exécutable impossible : {e}"))
}

/// Construit le message d'échec après tentative de retour arrière.
fn rollback_error(exe: &Path, old: &Path, reason: &str) -> String {
    match rollback(exe, old) {
        Ok(()) => format!("mise à jour annulée : {reason} — ancienne version restaurée"),
        Err(e) => format!(
            "mise à jour échouée : {reason} ; retour arrière incomplet ({e}) — l'ancienne version est dans {}",
            old.display()
        ),
    }
}

/// Arrête la nouvelle instance (échec ou délai dépassé).
fn stop_child(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// Installe `staged`, lance la nouvelle instance avec `spawn` (qui reçoit le
/// chemin de l'exe et celui du jeton de confirmation), puis attend la
/// confirmation `expected_version` pendant `timeout`. Sans confirmation,
/// la nouvelle instance est arrêtée et l'ancien exécutable est restauré.
pub(super) fn replace_and_launch<F>(
    exe: &Path,
    staged: &Path,
    expected_version: &str,
    timeout: Duration,
    spawn: F,
) -> Result<(), String>
where
    F: FnOnce(&Path, &Path) -> std::io::Result<Child>,
{
    let old = install_staged(exe, staged)?;
    let token = update_token_path();
    let _ = std::fs::remove_file(&token);
    let mut child = match spawn(exe, &token) {
        Ok(child) => child,
        Err(e) => {
            let _ = std::fs::remove_file(&token);
            return Err(rollback_error(
                exe,
                &old,
                &format!("relance de l'application impossible ({e})"),
            ));
        }
    };
    let deadline = Instant::now() + timeout;
    let outcome: Result<(), String> = loop {
        if let Ok(content) = std::fs::read_to_string(&token) {
            let content = content.trim();
            if content == expected_version {
                break Ok(());
            }
            stop_child(&mut child);
            break Err(format!(
                "la nouvelle version a confirmé une version inattendue ({content})"
            ));
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                break Err(format!(
                    "la nouvelle version s'est arrêtée avant de confirmer son démarrage ({status})"
                ));
            }
            Ok(None) => {}
            Err(e) => {
                stop_child(&mut child);
                break Err(format!("surveillance de la nouvelle instance impossible ({e})"));
            }
        }
        if Instant::now() >= deadline {
            stop_child(&mut child);
            break Err("la nouvelle version n'a pas confirmé son démarrage à temps".to_string());
        }
        std::thread::sleep(CONFIRM_POLL);
    };
    let _ = std::fs::remove_file(&token);
    match outcome {
        Ok(()) => Ok(()),
        Err(reason) => Err(rollback_error(exe, &old, &reason)),
    }
}

/// Supprime l'ancien exécutable laissé par une mise à jour. Lancé en
/// arrière-plan au démarrage : attend `OLD_EXE_CLEANUP_DELAY` pour laisser
/// à l'ancien processus le temps de faire un retour arrière éventuel.
pub fn cleanup_old_exe() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let old = old_exe_path(&exe);
    if !old.is_file() {
        return;
    }
    std::thread::spawn(move || {
        std::thread::sleep(OLD_EXE_CLEANUP_DELAY);
        for _ in 0..20 {
            if std::fs::remove_file(&old).is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    });
}

/// Télécharge la nouvelle version, la contrôle, remplace l'exécutable courant
/// et relance l'application. En cas de succès, le processus courant se
/// termine ; en cas d'échec, l'ancienne version est remise en place et
/// l'erreur est renvoyée à l'interface.
pub fn apply_update(info: &UpdateInfo) -> Result<Infallible, String> {
    let exe = std::env::current_exe()
        .map_err(|e| error(format!("chemin de l'exécutable ({e})")))?;
    let staged = download_and_stage(info, &exe)?;
    replace_and_launch(&exe, &staged, &info.version, HEALTH_TIMEOUT, |exe, token| {
        Command::new(exe).arg(CONFIRM_ARG).arg(token).spawn()
    })?;
    std::process::exit(0);
}
