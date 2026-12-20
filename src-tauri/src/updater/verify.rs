//! Vérification : logique de version et de release GitHub, contrôle de la
//! structure PE et de la version Windows de l'exécutable téléchargé.

use super::http::https_get;
use super::{error, wide, UpdateInfo, CURRENT_VERSION, REPO};
use serde::Deserialize;
use std::ffi::c_void;
use std::path::Path;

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
pub(super) fn verify_pe_structure(bytes: &[u8]) -> Result<(), String> {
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
pub(super) fn verify_exe_version(path: &Path, expected: &str) -> Result<(), String> {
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
pub(super) fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let text = text.trim().trim_start_matches(['v', 'V']);
    let core = text.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

/// La version `latest` est-elle plus récente que `current` ?
pub(super) fn is_newer(latest: &str, current: &str) -> bool {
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
pub(super) fn parse_release(json: &str, current: &str) -> Result<Option<UpdateInfo>, String> {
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
    let text = String::from_utf8(body).map_err(|_| error("réponse GitHub invalide"))?;
    parse_release(&text, CURRENT_VERSION)
}
