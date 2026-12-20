//! Intégration visuelle Windows 11 : thème clair/sombre, couleur d'accent
//! système et fond Mica (fenêtre native egui).
//!
//! - `apply_mica` active le backdrop DWM « Mica » via la crate
//!   `window-vibrancy` (attribut `DWMWA_SYSTEMBACKDROP_TYPE`). Refusé en
//!   session distante (RDP) ou quand l'utilisateur a désactivé les effets
//!   de transparence : l'interface reste alors sur des surfaces opaques.
//! - `system_accent_color` lit l'accent Windows (HKCU, DWM) et le renvoie
//!   au format `#rrggbb` pour teinter l'interface.
//! - `is_light_theme` lit le thème des applications (`AppsUseLightTheme`).

use std::os::windows::ffi::OsStrExt;

#[cfg(windows)]
mod ffi {
    #[link(name = "user32")]
    extern "system" {
        pub fn GetSystemMetrics(n_index: i32) -> i32;
    }

    #[link(name = "advapi32")]
    extern "system" {
        pub fn RegOpenKeyExW(
            h_key: usize,
            lp_sub_key: *const u16,
            ul_options: u32,
            sam_desired: u32,
            phk_result: *mut usize,
        ) -> i32;
        pub fn RegQueryValueExW(
            h_key: usize,
            lp_value_name: *const u16,
            lp_reserved: *mut u32,
            lp_type: *mut u32,
            lp_data: *mut u8,
            lpcb_data: *mut u32,
        ) -> i32;
        pub fn RegCloseKey(h_key: usize) -> i32;
    }
}

const SM_REMOTESESSION: i32 = 0x1000;
const HKEY_CURRENT_USER: usize = 0x8000_0001;
const KEY_READ: u32 = 0x0002_0019;
const REG_DWORD: u32 = 4;
const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

fn wide(text: &str) -> Vec<u16> {
    std::ffi::OsStr::new(text)
        .encode_wide()
        .chain(Some(0))
        .collect()
}

/// Lit un DWORD d'une valeur de registre sous HKCU.
#[cfg(windows)]
fn reg_dword(subkey: &str, name: &str) -> Option<u32> {
    let subkey_wide = wide(subkey);
    let name_wide = wide(name);
    let mut key: usize = 0;
    unsafe {
        if ffi::RegOpenKeyExW(HKEY_CURRENT_USER, subkey_wide.as_ptr(), 0, KEY_READ, &mut key) != 0
        {
            return None;
        }
        let mut value: u32 = 0;
        let mut size: u32 = std::mem::size_of::<u32>() as u32;
        let mut kind: u32 = 0;
        let status = ffi::RegQueryValueExW(
            key,
            name_wide.as_ptr(),
            std::ptr::null_mut(),
            &mut kind,
            &mut value as *mut u32 as *mut u8,
            &mut size,
        );
        ffi::RegCloseKey(key);
        if status != 0 || kind != REG_DWORD {
            return None;
        }
        Some(value)
    }
}

#[cfg(not(windows))]
fn reg_dword(_subkey: &str, _name: &str) -> Option<u32> {
    None
}

fn remote_session() -> bool {
    #[cfg(windows)]
    let metrics = unsafe { ffi::GetSystemMetrics(SM_REMOTESESSION) };
    #[cfg(not(windows))]
    let metrics = 0;
    metrics != 0
}

/// Windows est-il en thème clair ? (`AppsUseLightTheme` = 1 ; absent → clair.)
pub fn is_light_theme() -> bool {
    reg_dword(PERSONALIZE, "AppsUseLightTheme")
        .map(|value| value != 0)
        .unwrap_or(true)
}

/// Les effets de transparence sont-ils autorisés ? (Hors session distante,
/// `EnableTransparency` ≠ 0.) Sinon : surfaces opaques.
pub fn transparency_allowed() -> bool {
    if remote_session() {
        return false;
    }
    reg_dword(PERSONALIZE, "EnableTransparency") != Some(0)
}

/// Active le fond Mica sur la fenêtre native (via `window-vibrancy`).
/// Renvoie `false` si l'environnement ne le permet pas.
pub fn apply_mica<W: raw_window_handle::HasWindowHandle>(window: W, dark: bool) -> bool {
    if !transparency_allowed() {
        return false;
    }
    #[cfg(windows)]
    {
        window_vibrancy::apply_mica(window, Some(dark)).is_ok()
    }
    #[cfg(not(windows))]
    {
        let _ = (window, dark);
        false
    }
}

/// Couleur d'accent système sous forme `#rrggbb`, lue depuis
/// `HKCU\Software\Microsoft\Windows\DWM\AccentColor` (repli :
/// `Personalize\SystemAccentColor`). Le DWORD est stocké en mémoire sur les
/// octets R,G,B,A — `r = value & 0xFF`, `b = (value >> 16) & 0xFF`.
pub fn system_accent_color() -> Option<String> {
    let value = reg_dword(r"Software\Microsoft\Windows\DWM", "AccentColor").or_else(|| {
        reg_dword(PERSONALIZE, "SystemAccentColor")
    })?;
    let r = value & 0xFF;
    let g = (value >> 8) & 0xFF;
    let b = (value >> 16) & 0xFF;
    Some(format!("#{r:02x}{g:02x}{b:02x}"))
}
