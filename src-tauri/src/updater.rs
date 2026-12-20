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

use serde::Deserialize;
use std::convert::Infallible;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

/// Dépôt GitHub du projet.
const REPO: &str = "Endymi0n74/Audio-Config-Manager";
/// Version actuelle, injectée par Cargo.
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
/// Délai maximal laissé à la nouvelle instance pour confirmer son démarrage.
const HEALTH_TIMEOUT: Duration = Duration::from_secs(15);
/// Délai avant que la nouvelle instance ne supprime la sauvegarde `*.old.exe`
/// (doit rester supérieur à `HEALTH_TIMEOUT` pour permettre le retour arrière
/// de l'ancien processus).
const OLD_EXE_CLEANUP_DELAY: Duration = Duration::from_secs(20);
/// Période de vérification de la confirmation de démarrage.
const CONFIRM_POLL: Duration = Duration::from_millis(100);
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

// ---------------------------------------------------------------------------
// WinHTTP (FFI direct, comme le reste du moteur audio)
// ---------------------------------------------------------------------------

type Handle = *mut c_void;

#[link(name = "winhttp")]
extern "system" {
    fn WinHttpOpen(
        agent: *const u16,
        access_type: u32,
        proxy: *const u16,
        bypass: *const u16,
        flags: u32,
    ) -> Handle;
    fn WinHttpSetTimeouts(
        session: Handle,
        resolve: i32,
        connect: i32,
        send: i32,
        receive: i32,
    ) -> i32;
    fn WinHttpConnect(session: Handle, server: *const u16, port: u16, reserved: u32) -> Handle;
    fn WinHttpOpenRequest(
        connect: Handle,
        verb: *const u16,
        object: *const u16,
        version: *const u16,
        referrer: *const u16,
        accept_types: *const *const u16,
        flags: u32,
    ) -> Handle;
    fn WinHttpSetOption(handle: Handle, option: u32, buffer: *const c_void, len: u32) -> i32;
    fn WinHttpSendRequest(
        request: Handle,
        headers: *const u16,
        headers_len: u32,
        optional: *const c_void,
        optional_len: u32,
        total_len: u32,
        context: usize,
    ) -> i32;
    fn WinHttpReceiveResponse(request: Handle, reserved: *mut c_void) -> i32;
    fn WinHttpQueryHeaders(
        request: Handle,
        info_level: u32,
        name: *const u16,
        buffer: *mut c_void,
        buffer_len: *mut u32,
        index: *mut u32,
    ) -> i32;
    fn WinHttpQueryOption(
        handle: Handle,
        option: u32,
        buffer: *mut c_void,
        buffer_len: *mut u32,
    ) -> i32;
    fn WinHttpQueryDataAvailable(request: Handle, available: *mut u32) -> i32;
    fn WinHttpReadData(request: Handle, buffer: *mut c_void, len: u32, read: *mut u32) -> i32;
    fn WinHttpCloseHandle(handle: Handle) -> i32;
}

/// Message d'erreur uniforme renvoyé à l'interface ou journalisé.
fn error(detail: impl std::fmt::Display) -> String {
    format!("mise à jour impossible : {detail}")
}

/// Chaîne UTF-16 terminée par zéro.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Poignée WinHTTP fermée automatiquement.
struct Internet(Handle);

impl Drop for Internet {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

const INTERNET_DEFAULT_PORT: u16 = 0;
const WINHTTP_ACCESS_TYPE_DEFAULT_PROXY: u32 = 0;
const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
const WINHTTP_OPTION_REDIRECT_POLICY: u32 = 88;
const WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS: u32 = 2;
const WINHTTP_OPTION_URL: u32 = 34;
const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;
const WINHTTP_HEADERS_NULL_TERMINATED: u32 = u32::MAX;
/// Taille maximale acceptée pour une réponse (garde-fou mémoire).
const MAX_RESPONSE_BYTES: usize = 256 * 1024 * 1024;
/// Délais WinHTTP (ms) : une connexion bloquée ne fige pas la vérification.
const HTTP_RESOLVE_TIMEOUT_MS: i32 = 5_000;
const HTTP_CONNECT_TIMEOUT_MS: i32 = 10_000;
const HTTP_SEND_TIMEOUT_MS: i32 = 10_000;
const HTTP_RECEIVE_TIMEOUT_MS: i32 = 30_000;

/// Requête GET HTTPS ; renvoie le code HTTP et le corps de la réponse.
fn https_get(host: &str, path: &str, headers: &str) -> Result<(u16, Vec<u8>), String> {
    unsafe {
        let agent = wide("AudioConfigManager");
        let session = Internet(WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
            std::ptr::null(),
            std::ptr::null(),
            0,
        ));
        if session.0.is_null() {
            return Err(error("ouverture WinHTTP échouée"));
        }
        WinHttpSetTimeouts(
            session.0,
            HTTP_RESOLVE_TIMEOUT_MS,
            HTTP_CONNECT_TIMEOUT_MS,
            HTTP_SEND_TIMEOUT_MS,
            HTTP_RECEIVE_TIMEOUT_MS,
        );
        let host_w = wide(host);
        let connect = Internet(WinHttpConnect(
            session.0,
            host_w.as_ptr(),
            INTERNET_DEFAULT_PORT,
            0,
        ));
        if connect.0.is_null() {
            return Err(error("connexion au serveur échouée"));
        }
        let verb = wide("GET");
        let path_w = wide(path);
        let request = Internet(WinHttpOpenRequest(
            connect.0,
            verb.as_ptr(),
            path_w.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ));
        if request.0.is_null() {
            return Err(error("requête WinHTTP échouée"));
        }
        // Suit les redirections (les assets GitHub redirigent vers un CDN).
        let policy: u32 = WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS;
        WinHttpSetOption(
            request.0,
            WINHTTP_OPTION_REDIRECT_POLICY,
            &policy as *const u32 as *const c_void,
            std::mem::size_of::<u32>() as u32,
        );
        let headers_w = wide(headers);
        if WinHttpSendRequest(
            request.0,
            headers_w.as_ptr(),
            WINHTTP_HEADERS_NULL_TERMINATED,
            std::ptr::null(),
            0,
            0,
            0,
        ) == 0
        {
            return Err(error("envoi de la requête échoué"));
        }
        if WinHttpReceiveResponse(request.0, std::ptr::null_mut()) == 0 {
            return Err(error("réponse du serveur absente"));
        }
        // Une redirection ne doit jamais faire sortir du HTTPS.
        let mut url_buf = vec![0u16; 2048];
        let mut url_len = (url_buf.len() * 2) as u32;
        if WinHttpQueryOption(
            request.0,
            WINHTTP_OPTION_URL,
            url_buf.as_mut_ptr() as *mut c_void,
            &mut url_len,
        ) == 0
        {
            return Err(error("URL finale illisible"));
        }
        let units = (url_len as usize / 2).min(url_buf.len());
        let final_url = String::from_utf16_lossy(&url_buf[..units]);
        if !final_url.to_ascii_lowercase().starts_with("https://") {
            return Err(error("redirection vers une URL non sécurisée refusée"));
        }
        let mut status: u32 = 0;
        let mut status_len = std::mem::size_of::<u32>() as u32;
        if WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            std::ptr::null(),
            &mut status as *mut u32 as *mut c_void,
            &mut status_len,
            std::ptr::null_mut(),
        ) == 0
        {
            return Err(error(format!(
                "code HTTP illisible ({})",
                std::io::Error::last_os_error()
            )));
        }
        let code = status as u16;
        let mut body = Vec::new();
        if code == 200 {
            loop {
                let mut available: u32 = 0;
                if WinHttpQueryDataAvailable(request.0, &mut available) == 0 {
                    return Err(error(format!(
                        "lecture de la réponse échouée ({})",
                        std::io::Error::last_os_error()
                    )));
                }
                if available == 0 {
                    break;
                }
                if body.len() + available as usize > MAX_RESPONSE_BYTES {
                    return Err(error("réponse trop volumineuse"));
                }
                let mut chunk = vec![0u8; available as usize];
                let mut read: u32 = 0;
                if WinHttpReadData(
                    request.0,
                    chunk.as_mut_ptr() as *mut c_void,
                    available,
                    &mut read,
                ) == 0
                {
                    return Err(error(format!(
                        "lecture de la réponse échouée ({})",
                        std::io::Error::last_os_error()
                    )));
                }
                if read == 0 {
                    break;
                }
                chunk.truncate(read as usize);
                body.extend_from_slice(&chunk);
            }
        }
        Ok((code, body))
    }
}

/// Télécharge une URL HTTPS (`https://hôte/chemin`).
fn download(url: &str) -> Result<Vec<u8>, String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| error("URL non HTTPS"))?;
    let (host, path) = match rest.find('/') {
        Some(index) => (&rest[..index], &rest[index..]),
        None => (rest, "/"),
    };
    let (code, body) = https_get(host, path, "User-Agent: AudioConfigManager\r\n")?;
    if code != 200 {
        return Err(error(format!("le serveur répond HTTP {code}")));
    }
    Ok(body)
}

// ---------------------------------------------------------------------------
// Contrôle de l'exécutable téléchargé (structure PE + version Windows)
// ---------------------------------------------------------------------------

type VersionBuffer = *mut c_void;
type VersionBufferLen = *mut u32;

#[link(name = "version")]
extern "system" {
    fn GetFileVersionInfoSizeW(filename: *const u16, handle: *mut u32) -> u32;
    fn GetFileVersionInfoW(
        filename: *const u16,
        handle: u32,
        len: u32,
        data: VersionBuffer,
    ) -> i32;
    fn VerQueryValueW(
        block: *const c_void,
        sub_block: *const u16,
        buffer: *mut VersionBuffer,
        len: VersionBufferLen,
    ) -> i32;
}

/// `VS_FIXEDFILEINFO` (winver.h) : en-tête de la ressource de version Windows.
#[repr(C)]
struct VsFixedFileInfo {
    signature: u32,
    struct_version: u32,
    file_version_ms: u32,
    file_version_ls: u32,
    product_version_ms: u32,
    product_version_ls: u32,
    file_flags_mask: u32,
    file_flags: u32,
    file_os: u32,
    file_type: u32,
    file_subtype: u32,
    file_date_ms: u32,
    file_date_ls: u32,
}

const VS_FFI_SIGNATURE: u32 = 0xFEEF_04BD;

/// Contrôle la structure PE d'un exécutable : en-tête DOS `MZ`, signature
/// `PE\0\0`, optional header PE32/PE32+ et subsystem GUI (2).
fn verify_pe_structure(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() < 0x40 || &bytes[0..2] != b"MZ" {
        return Err(
            "mise à jour refusée : le fichier téléchargé n'est pas un exécutable Windows".into(),
        );
    }
    let pe_off = u32::from_le_bytes([bytes[0x3c], bytes[0x3d], bytes[0x3e], bytes[0x3f]]) as usize;
    if pe_off < 0x40 || pe_off + 0x60 > bytes.len() || &bytes[pe_off..pe_off + 4] != b"PE\0\0" {
        return Err("mise à jour refusée : en-tête PE invalide".into());
    }
    let magic = u16::from_le_bytes([bytes[pe_off + 0x18], bytes[pe_off + 0x19]]);
    if magic != 0x10B && magic != 0x20B {
        return Err("mise à jour refusée : format PE inconnu".into());
    }
    let subsystem = u16::from_le_bytes([bytes[pe_off + 0x5C], bytes[pe_off + 0x5D]]);
    if subsystem != 2 {
        return Err("mise à jour refusée : l'exécutable n'est pas une application fenêtrée".into());
    }
    Ok(())
}

/// Version fichier (majeure, mineure, correctif, build) lue dans la ressource
/// de version Windows de `path`.
fn exe_file_version(path: &Path) -> Result<(u32, u32, u32, u32), String> {
    let path_w = wide(&path.to_string_lossy());
    unsafe {
        let mut handle: u32 = 0;
        let size = GetFileVersionInfoSizeW(path_w.as_ptr(), &mut handle);
        if size == 0 {
            return Err(format!(
                "version de l'exécutable illisible ({})",
                std::io::Error::last_os_error()
            ));
        }
        let mut buffer = vec![0u8; size as usize];
        if GetFileVersionInfoW(
            path_w.as_ptr(),
            0,
            size,
            buffer.as_mut_ptr() as VersionBuffer,
        ) == 0
        {
            return Err(format!(
                "version de l'exécutable illisible ({})",
                std::io::Error::last_os_error()
            ));
        }
        let root = wide("\\");
        let mut info_ptr: VersionBuffer = std::ptr::null_mut();
        let mut info_len: u32 = 0;
        if VerQueryValueW(
            buffer.as_ptr() as *const c_void,
            root.as_ptr(),
            &mut info_ptr,
            &mut info_len,
        ) == 0
            || info_ptr.is_null()
            || (info_len as usize) < std::mem::size_of::<VsFixedFileInfo>()
        {
            return Err("version de l'exécutable illisible (ressource absente)".into());
        }
        let info = &*(info_ptr as *const VsFixedFileInfo);
        if info.signature != VS_FFI_SIGNATURE {
            return Err("version de l'exécutable illisible (signature invalide)".into());
        }
        Ok((
            info.file_version_ms >> 16,
            info.file_version_ms & 0xFFFF,
            info.file_version_ls >> 16,
            info.file_version_ls & 0xFFFF,
        ))
    }
}

/// Vérifie que l'exécutable `path` porte bien la version `expected`
/// (« x.y.z ») dans sa ressource de version Windows.
fn verify_exe_version(path: &Path, expected: &str) -> Result<(), String> {
    let expected_version = parse_version(expected)
        .ok_or_else(|| error(format!("version attendue invalide ({expected})")))?;
    let found = exe_file_version(path)?;
    if (found.0 as u64, found.1 as u64, found.2 as u64) != expected_version {
        return Err(format!(
            "mise à jour refusée : l'exécutable téléchargé est en version {}.{}.{}.{} au lieu de {expected}",
            found.0, found.1, found.2, found.3
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Logique de version et de release
// ---------------------------------------------------------------------------

/// Version numérique « x.y.z » (préfixe `v` accepté, suffixe ignoré).
fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let text = text.trim().trim_start_matches(['v', 'V']);
    let core = text.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

/// La version `latest` est-elle plus récente que `current` ?
fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(latest), Some(current)) => latest > current,
        _ => false,
    }
}

#[derive(Debug, Deserialize)]
struct ReleaseAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Debug, Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    assets: Vec<ReleaseAsset>,
}

/// Extrait l'information de mise à jour d'une réponse JSON de l'API GitHub.
fn parse_release(json: &str, current: &str) -> Result<Option<UpdateInfo>, String> {
    let release: Release =
        serde_json::from_str(json).map_err(|e| error(format!("réponse GitHub illisible ({e})")))?;
    if !is_newer(&release.tag_name, current) {
        return Ok(None);
    }
    let asset = release
        .assets
        .iter()
        .find(|asset| {
            let lower = asset.name.to_ascii_lowercase();
            lower.ends_with(".exe") && lower.contains("audio")
        })
        .ok_or_else(|| {
            format!(
                "la version {} ne contient aucun exécutable à télécharger",
                release.tag_name.trim_start_matches('v')
            )
        })?;
    Ok(Some(UpdateInfo {
        version: release.tag_name.trim_start_matches(['v', 'V']).to_string(),
        url: asset.browser_download_url.clone(),
    }))
}

/// Interroge la dernière release GitHub. `Ok(None)` = déjà à jour.
pub fn check_latest() -> Result<Option<UpdateInfo>, String> {
    let path = format!("/repos/{REPO}/releases/latest");
    let headers = "User-Agent: AudioConfigManager\r\nAccept: application/vnd.github+json\r\n";
    let (code, body) = https_get("api.github.com", &path, headers)?;
    if code != 200 {
        return Err(error(format!("GitHub répond HTTP {code}")));
    }
    let text =
        String::from_utf8(body).map_err(|_| error("réponse GitHub invalide"))?;
    parse_release(&text, CURRENT_VERSION)
}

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
fn old_exe_path(exe: &Path) -> PathBuf {
    sibling_path(exe, ".old.exe")
}

/// Fichier temporaire voisin recevant l'exécutable téléchargé avant contrôle.
fn staged_exe_path(exe: &Path) -> PathBuf {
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
fn install_staged(exe: &Path, staged: &Path) -> Result<PathBuf, String> {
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
fn rollback(exe: &Path, old: &Path) -> Result<(), String> {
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
fn replace_and_launch<F>(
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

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
        // l'application, version 2.0.0).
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
        verify_exe_version(&exe, CURRENT_VERSION).expect("le nouvel exe doit être en 2.0.0");
        // L'exécutable en place est bien le nouvel exe, pas l'ancien.
        assert_eq!(std::fs::metadata(&exe).unwrap().len(), expected_len);
        for _ in 0..20 {
            if std::fs::remove_dir_all(&dir).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}
