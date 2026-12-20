//! Socle d'énumération WASAPI (IMMDeviceEnumerator → collection → Item/GetId)
//! et lecture des identifiants « emballés » / noms conviviaux des périphériques.

use super::ffi::{
    CLSCTX_ALL, DEVICE_STATE_ACTIVE, PKEY_DEVICE_FRIENDLY_NAME, STGM_READ, VT_LPWSTR,
    CLSID_MMDEVICE_ENUMERATOR, IID_IMMDEVICE_ENUMERATOR, Guid, PropertyKey, PropVariant,
    CoCreateInstance, CoTaskMemFree, ComRef, PropVariantClear, guid, vtable_slot, with_apartment,
};
use super::Flow;

// ---------------------------------------------------------------------------
// Identifiants « emballés » par le registre audio Windows.
// ---------------------------------------------------------------------------

const MMDEVAPI_TOKEN: &str = r"\\?\SWD#MMDEVAPI#";
pub(super) const RENDER_INTERFACE: &str = "#{e6327cad-dcec-4949-ae8a-991e976a79d2}";
const CAPTURE_INTERFACE: &str = "#{2eef81be-33fa-4800-9670-1cd474972c3f}";

pub(super) fn pack_device_id(flow: Flow, device_id: &str) -> String {
    let suffix = match flow {
        Flow::Output => RENDER_INTERFACE,
        Flow::Input => CAPTURE_INTERFACE,
    };
    format!("{MMDEVAPI_TOKEN}{device_id}{suffix}")
}

pub(super) fn unpack_device_id(packed: &str) -> Option<String> {
    let rest = packed.strip_prefix(MMDEVAPI_TOKEN)?;
    let id = rest
        .strip_suffix(RENDER_INTERFACE)
        .or_else(|| rest.strip_suffix(CAPTURE_INTERFACE))?;
    Some(id.to_string())
}

// ---------------------------------------------------------------------------
// Énumération WASAPI brute (COM, sans appartement : à appeler depuis le
// thread d'appartement ou un contexte déjà initialisé).
// ---------------------------------------------------------------------------

// IMMDeviceEnumerator (vtable) : 0-2 IUnknown, 3 EnumAudioEndpoints.
type EnumAudioEndpointsFn = unsafe extern "system" fn(
    *mut std::ffi::c_void,
    i32,
    u32,
    *mut *mut std::ffi::c_void,
) -> i32;
// IMMDeviceCollection : 3 GetCount, 4 Item.
type GetCountU32Fn = unsafe extern "system" fn(*mut std::ffi::c_void, *mut u32) -> i32;
type ItemFn = unsafe extern "system" fn(
    *mut std::ffi::c_void,
    u32,
    *mut *mut std::ffi::c_void,
) -> i32;
// IMMDevice : 4 OpenPropertyStore, 5 GetId.
type GetIdFn = unsafe extern "system" fn(
    *mut std::ffi::c_void,
    *mut *mut u16,
) -> i32;

/// Énumérateur COM (MMDeviceEnumerator) — libération automatique.
/// `pub(super)` : réutilisé par `watch.rs` (abonnement notifications).
pub(super) fn device_enumerator() -> Result<ComRef, String> {
    let mut enumerator_ptr = std::ptr::null_mut();
    // SAFETY : création du CLSID standard (MMDeviceEnumerator).
    let hr = unsafe {
        CoCreateInstance(
            &CLSID_MMDEVICE_ENUMERATOR,
            std::ptr::null_mut(),
            CLSCTX_ALL,
            &IID_IMMDEVICE_ENUMERATOR,
            &mut enumerator_ptr,
        )
    };
    if hr < 0 || enumerator_ptr.is_null() {
        return Err(format!("Énumérateur audio indisponible (0x{:08X})", hr as u32));
    }
    Ok(ComRef::new(enumerator_ptr))
}

/// Collection des périphériques d'un flux selon le masque d'état
/// (`EnumAudioEndpoints`, emplacement 3). `Ok(None)` = énumération vide
/// (périphérique débranché entre-temps, par ex.).
pub(super) fn enum_devices(flow: Flow, state_mask: u32) -> Result<Option<ComRef>, String> {
    let enumerator = device_enumerator()?;
    enum_devices_with(&enumerator, flow, state_mask)
}

/// Variante qui réutilise un énumérateur déjà créé (évite un
/// `CoCreateInstance` par énumération dans la vue d'ensemble).
pub(super) fn enum_devices_with(
    enumerator: &ComRef,
    flow: Flow,
    state_mask: u32,
) -> Result<Option<ComRef>, String> {
    let mut devices_ptr = std::ptr::null_mut();
    // SAFETY : énumération des périphériques du flux selon le masque d'état.
    let enum_fn: EnumAudioEndpointsFn =
        unsafe { std::mem::transmute(vtable_slot(enumerator.ptr(), 3)) };
    let hr = unsafe { enum_fn(enumerator.ptr(), flow.value(), state_mask, &mut devices_ptr) };
    if hr < 0 || devices_ptr.is_null() {
        return Ok(None);
    }
    Ok(Some(ComRef::new(devices_ptr)))
}

/// Nombre de périphériques d'une collection (`GetCount`, emplacement 3 ;
/// 0 en cas d'échec).
pub(super) fn collection_count(devices: &ComRef) -> u32 {
    let mut count: u32 = 0;
    // SAFETY : nombre de périphériques.
    let get_count: GetCountU32Fn = unsafe { std::mem::transmute(vtable_slot(devices.ptr(), 3)) };
    if unsafe { get_count(devices.ptr(), &mut count) } < 0 {
        return 0;
    }
    count
}

/// Périphérique n° `index` d'une collection (`Item`, emplacement 4).
pub(super) fn collection_item(devices: &ComRef, index: u32) -> Option<ComRef> {
    let mut device_ptr = std::ptr::null_mut();
    // SAFETY : accès au périphérique de la collection.
    let item_fn: ItemFn = unsafe { std::mem::transmute(vtable_slot(devices.ptr(), 4)) };
    if unsafe { item_fn(devices.ptr(), index, &mut device_ptr) } < 0 || device_ptr.is_null() {
        return None;
    }
    Some(ComRef::new(device_ptr))
}

/// Identifiant (non emballé) d'un périphérique (`GetId`, emplacement 5).
pub(super) fn device_id(device: &ComRef) -> Option<String> {
    let mut id_ptr: *mut u16 = std::ptr::null_mut();
    // SAFETY : lecture de l'identifiant du périphérique.
    let get_id_fn: GetIdFn = unsafe { std::mem::transmute(vtable_slot(device.ptr(), 5)) };
    if unsafe { get_id_fn(device.ptr(), &mut id_ptr) } < 0 || id_ptr.is_null() {
        return None;
    }
    let len = (0..1024).find(|&i| unsafe { *id_ptr.add(i) } == 0).unwrap_or(0);
    let id = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(id_ptr, len) });
    // SAFETY : libération de la mémoire allouée par GetId (CoTaskMemAlloc).
    unsafe { CoTaskMemFree(id_ptr as *mut std::ffi::c_void) };
    Some(id)
}

// ---------------------------------------------------------------------------
// Noms conviviaux + listes publiques
// ---------------------------------------------------------------------------

/// Identifiants (non emballés) des périphériques d'un flux selon le masque
/// d'état (DEVICE_STATE_ACTIVE, ou DEVICE_STATE_ALL = 0xF pour inclure les
/// périphériques désactivés/débranchés).
#[cfg(test)] // utilisé seulement par les tests de bout en bout
pub(super) fn list_device_ids_by_state(flow: Flow, state_mask: u32) -> Vec<String> {
    let Some(devices) = enum_devices(flow, state_mask).unwrap_or(None) else {
        return Vec::new();
    };

    let mut ids = Vec::new();
    for index in 0..collection_count(&devices) {
        let Some(device) = collection_item(&devices, index) else {
            continue;
        };
        let Some(id) = device_id(&device) else {
            continue;
        };
        ids.push(id);
    }
    ids
}

/// Identifiants (non emballés) des périphériques actifs d'un flux — utilisé
/// par les tests de bout en bout pour choisir une cible de routage.
#[cfg(test)]
pub(super) fn list_device_ids_noinit(flow: Flow) -> Vec<String> {
    list_device_ids_by_state(flow, DEVICE_STATE_ACTIVE)
}

/// Périphériques actifs d'un flux, version thread-safe : exécute
/// l'énumération sur le thread d'appartement COM (à utiliser hors de
/// l'application, par ex. la CLI `route`).
pub fn active_devices(flow: Flow) -> Vec<(String, String)> {
    with_apartment(move || list_active_devices(flow)).unwrap_or_default()
}

/// Nom convivial d'un périphérique (`PKEY_Device_FriendlyName` via
/// `IPropertyStore`, emplacements 4 puis 5) — le nom affiché par le panneau
/// Son de Windows, identique à l'ancien `$dp.Name` de PowerShell.
pub(super) fn friendly_name(device: &ComRef) -> String {
    type OpenPropertyStoreFn = unsafe extern "system" fn(
        *mut std::ffi::c_void,
        u32,
        *mut *mut std::ffi::c_void,
    ) -> i32;
    type GetValueFn = unsafe extern "system" fn(
        *mut std::ffi::c_void,
        *const PropertyKey,
        *mut PropVariant,
    ) -> i32;

    let mut name = String::new();
    let mut store_ptr = std::ptr::null_mut();
    // SAFETY : ouverture du magasin de propriétés du périphérique.
    let open_store: OpenPropertyStoreFn =
        unsafe { std::mem::transmute(vtable_slot(device.ptr(), 4)) };
    let hr = unsafe { open_store(device.ptr(), STGM_READ, &mut store_ptr) };
    if hr >= 0 && !store_ptr.is_null() {
        let store = ComRef::new(store_ptr);
        let mut value: PropVariant = unsafe { std::mem::zeroed() };
        // SAFETY : lecture de la valeur du nom convivial.
        let get_value: GetValueFn =
            unsafe { std::mem::transmute(vtable_slot(store.ptr(), 5)) };
        let hr = unsafe { get_value(store.ptr(), &PKEY_DEVICE_FRIENDLY_NAME, &mut value) };
        if hr >= 0 && value.vt == VT_LPWSTR && !value.psz_val.is_null() {
            let len = (0..1024).find(|&i| unsafe { *value.psz_val.add(i) } == 0).unwrap_or(0);
            name = String::from_utf16_lossy(unsafe {
                std::slice::from_raw_parts(value.psz_val, len)
            });
        }
        // SAFETY : libération du PROPVARIANT (même si GetValue a échoué).
        unsafe { PropVariantClear(&mut value) };
    }
    name
}

/// Périphériques actifs d'un flux : `(identifiant non emballé, nom
/// convivial)`. Énumération brute (sans appartement COM) — réservée aux
/// tests et au wrapper `active_devices` ; en production, passer par
/// `active_devices`.
pub(super) fn list_active_devices(flow: Flow) -> Vec<(String, String)> {
    let Some(devices) = enum_devices(flow, DEVICE_STATE_ACTIVE).unwrap_or(None) else {
        return Vec::new();
    };

    let mut result = Vec::new();
    for index in 0..collection_count(&devices) {
        let Some(device) = collection_item(&devices, index) else {
            continue;
        };
        let Some(id) = device_id(&device) else {
            continue;
        };
        result.push((id, friendly_name(&device)));
    }
    result
}

// ---------------------------------------------------------------------------
// Vue d'ensemble (« overview ») — 100 % COM, remplace l'action PowerShell.
// ---------------------------------------------------------------------------

/// ERole console (0) : le rôle « périphérique par défaut » de Windows,
/// identique à celui seedé par la veille `watch` et au panneau Son.
const ROLE_CONSOLE: i32 = 0;

// IMMDevice : 3 Activate.
type ActivateFn = unsafe extern "system" fn(
    *mut std::ffi::c_void,
    *const Guid,
    u32,
    *mut std::ffi::c_void,
    *mut *mut std::ffi::c_void,
) -> i32;
// IMMDeviceEnumerator : 4 GetDefaultAudioEndpoint.
type GetDefaultAudioEndpointFn = unsafe extern "system" fn(
    *mut std::ffi::c_void,
    i32,
    i32,
    *mut *mut std::ffi::c_void,
) -> i32;
// IAudioEndpointVolume : 9 GetMasterVolumeLevelScalar.
//
// ORDRE VÉRIFIÉ dans le header officiel du SDK (endpointvolume.h,
// 10.0.26100) après IUnknown (0-2) :
//   3 RegisterControlChangeNotify · 4 UnregisterControlChangeNotify
//   5 GetChannelCount · 6 SetMasterVolumeLevel · 7 SetMasterVolumeLevelScalar
//   8 GetMasterVolumeLevel · 9 GetMasterVolumeLevelScalar
// Le slot 6 est le SETTER `SetMasterVolumeLevel(float, LPCGUID)` : l'appeler
// en lecture passait un LPCGUID en R8 (registre non initialisé par notre
// appel) → lecture d'un pointeur poubelle → 0xC0000005 (ntdll) à chaque
// démarrage de l'application.
type GetMasterVolumeScalarFn =
    unsafe extern "system" fn(*mut std::ffi::c_void, *mut f32) -> i32;

/// IID IAudioEndpointVolume (endpointvolume.h).
const IID_IAUDIO_ENDPOINT_VOLUME: Guid = guid(
    0x5CDF_2C82,
    0x841E,
    0x4546,
    [0x97, 0x22, 0x0C, 0xF7, 0x40, 0x78, 0x22, 0x9A],
);

/// Périphérique par défaut de la vue d'ensemble — même forme que l'ancienne
/// réponse PowerShell (`ID`/`Name`/`Volume` → `id`/`name`/`volume`).
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DefaultDeviceInfo {
    pub id: String,
    pub name: String,
    pub volume: Option<f64>,
}

/// État audio de la vue d'ensemble hors `moduleAvailable` (ajouté par la
/// commande `overview`) : compteurs de périphériques actifs + défauts.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceOverview {
    pub playback_count: u32,
    pub recording_count: u32,
    pub default_playback: Option<DefaultDeviceInfo>,
    pub default_recording: Option<DefaultDeviceInfo>,
}

/// Active `IAudioEndpointVolume` sur un périphérique (emplacement 3).
fn endpoint_volume(device: &ComRef) -> Option<ComRef> {
    let mut volume_ptr = std::ptr::null_mut();
    // SAFETY : activation de l'interface de volume de l'endpoint.
    let activate: ActivateFn = unsafe { std::mem::transmute(vtable_slot(device.ptr(), 3)) };
    let hr = unsafe {
        activate(
            device.ptr(),
            &IID_IAUDIO_ENDPOINT_VOLUME,
            CLSCTX_ALL,
            std::ptr::null_mut(),
            &mut volume_ptr,
        )
    };
    if hr < 0 || volume_ptr.is_null() {
        return None;
    }
    Some(ComRef::new(volume_ptr))
}

/// Volume maître d'un périphérique (0..1 → %), via
/// `IAudioEndpointVolume::GetMasterVolumeLevelScalar` (emplacement 9).
/// Calcul identique à l'ancien cmdlet PowerShell (float × 100), mais sans
/// module ni processus.
fn master_volume_percent(device: &ComRef) -> Option<f64> {
    let volume = endpoint_volume(device)?;
    // SAFETY : lecture du volume maître normalisé (0..1) — slot 9 (getter),
    // pas 6 (setter) : voir le commentaire de `GetMasterVolumeScalarFn`.
    let get_scalar: GetMasterVolumeScalarFn =
        unsafe { std::mem::transmute(vtable_slot(volume.ptr(), 9)) };
    let mut scalar = 0.0f32;
    if unsafe { get_scalar(volume.ptr(), &mut scalar) } < 0 {
        return None;
    }
    Some(f64::from(scalar * 100.0))
}

/// Périphérique par défaut d'un flux (rôle console) : identifiant non
/// emballé (même format que l'ancien `$dp.ID`), nom convivial, volume maître.
/// `None` si aucun défaut (ex. session sans périphérique audio).
fn default_device_info_noinit(enumerator: &ComRef, flow: Flow) -> Option<DefaultDeviceInfo> {
    let mut device_ptr = std::ptr::null_mut();
    // SAFETY : périphérique par défaut du flux (emplacement 4).
    let get_default: GetDefaultAudioEndpointFn =
        unsafe { std::mem::transmute(vtable_slot(enumerator.ptr(), 4)) };
    let hr = unsafe { get_default(enumerator.ptr(), flow.value(), ROLE_CONSOLE, &mut device_ptr) };
    if hr < 0 || device_ptr.is_null() {
        return None;
    }
    let device = ComRef::new(device_ptr);
    Some(DefaultDeviceInfo {
        id: device_id(&device)?,
        name: friendly_name(&device),
        volume: master_volume_percent(&device),
    })
}

/// Nombre de périphériques actifs d'un flux (`EnumAudioEndpoints`, masque
/// DEVICE_STATE_ACTIVE) — même comptage que l'ancien
/// `Get-AudioDevice -List`, mesuré identique sur cette machine (13/11).
fn active_device_count(enumerator: &ComRef, flow: Flow) -> u32 {
    enum_devices_with(enumerator, flow, DEVICE_STATE_ACTIVE)
        .ok()
        .flatten()
        .map(|devices| collection_count(&devices))
        .unwrap_or(0)
}

/// État audio de la vue d'ensemble — remplace intégralement l'action
/// PowerShell `overview` : défauts (`GetDefaultAudioEndpoint`), noms
/// (`PKEY_Device_FriendlyName`), volumes (`IAudioEndpointVolume`) et
/// compteurs (périphériques actifs), sans lancer `powershell.exe`.
/// Énumération brute (sans appartement) — via `overview_devices`.
fn overview_noinit() -> Result<DeviceOverview, String> {
    // Énumérateur vérifié une fois : erreur explicite si l'audio est à mort
    // (l'interface affiche alors son badge « Indisponible »).
    let enumerator = device_enumerator()?;
    Ok(DeviceOverview {
        playback_count: active_device_count(&enumerator, Flow::Output),
        recording_count: active_device_count(&enumerator, Flow::Input),
        default_playback: default_device_info_noinit(&enumerator, Flow::Output),
        default_recording: default_device_info_noinit(&enumerator, Flow::Input),
    })
}

/// `overview_devices`, version thread-safe : lecture sur le thread
/// d'appartement COM (à appeler depuis l'interface ou la CLI).
pub fn overview_devices() -> Result<DeviceOverview, String> {
    with_apartment(overview_noinit)?
}

// ---------------------------------------------------------------------------
// Profils audio — 100 % COM, remplace le script PowerShell AudioDeviceCmdlets
// ---------------------------------------------------------------------------

/// État d'un périphérique actif : identifiant MMDevice (format
/// `{0.0.0.00000000}.{guid}`), nom convivial et volume maître en %.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioDeviceState {
    pub id: String,
    pub name: String,
    pub volume: Option<f64>,
}

/// Photo complète de la configuration audio — même contenu qu'un profil
/// (périphériques actifs + défauts, par flux).
#[derive(Debug, Clone, Default)]
pub struct AudioStateSnapshot {
    pub playback: Vec<AudioDeviceState>,
    pub recording: Vec<AudioDeviceState>,
    pub default_playback: Option<AudioDeviceState>,
    pub default_recording: Option<AudioDeviceState>,
}

/// Résultat de l'application d'un profil audio : nombre de réglages
/// appliqués, noms des périphériques par défaut introuvables, échecs non
/// bloquants (`errors` : défaut refusé, `warnings` : volume refusé).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ApplyAudioReport {
    pub applied: u32,
    pub missing: Vec<String>,
    pub warnings: Vec<String>,
    pub errors: Vec<String>,
}

/// CLSID `CPolicyConfigClient` et IID `IPolicyConfig` (policyconfig.h) :
/// interface publique pour changer le périphérique par défaut
/// (`SetDefaultEndpoint`, emplacement 13 de la vtable).
const CLSID_POLICY_CONFIG_CLIENT: Guid =
    guid(0x870a_f99c, 0x171d, 0x4f9e, [0xaf, 0x0d, 0xe6, 0x3d, 0xf4, 0x0c, 0x2b, 0xc9]);
const IID_IPOLICY_CONFIG: Guid =
    guid(0xf867_9f50, 0x850a, 0x41cf, [0x9c, 0x72, 0x43, 0x0f, 0x29, 0x02, 0x90, 0xc8]);
/// `IPolicyConfig::SetDefaultEndpoint` : IUnknown (0-2) puis 10 méthodes
/// (GetMixFormat … SetPropertyValue) → emplacement 13.
const INDEX_SET_DEFAULT_ENDPOINT: usize = 13;
/// `IAudioEndpointVolume::SetMasterVolumeLevelScalar` (setter, emplacement 7).
type SetMasterVolumeScalarFn =
    unsafe extern "system" fn(*mut std::ffi::c_void, f32, *const Guid) -> i32;

/// Définit `device_id` comme périphérique par défaut des rôles console et
/// multimédia (le rôle communications n'est pas touché, comme l'ancien
/// `Set-AudioDevice -DefaultOnly`).
fn set_default_endpoint_noinit(device_id: &str) -> Result<(), String> {
    let wide: Vec<u16> = device_id.encode_utf16().chain(Some(0)).collect();
    let mut policy_ptr = std::ptr::null_mut();
    // SAFETY : création de l'objet COM standard CPolicyConfigClient.
    let hr = unsafe {
        CoCreateInstance(
            &CLSID_POLICY_CONFIG_CLIENT,
            std::ptr::null_mut(),
            CLSCTX_ALL,
            &IID_IPOLICY_CONFIG,
            &mut policy_ptr,
        )
    };
    if hr < 0 || policy_ptr.is_null() {
        return Err(format!("Politique audio indisponible (0x{:08X})", hr as u32));
    }
    let policy = ComRef::new(policy_ptr);
    type SetDefaultEndpointFn = unsafe extern "system" fn(
        *mut std::ffi::c_void,
        *const u16,
        i32,
    ) -> i32;
    // SAFETY : emplacement 13 vérifié (policyconfig.h, IPolicyConfig).
    let set_default: SetDefaultEndpointFn =
        unsafe { std::mem::transmute(vtable_slot(policy.ptr(), INDEX_SET_DEFAULT_ENDPOINT)) };
    // eConsole (0) + eMultimedia (1) : « périphérique par défaut ».
    for role in [0i32, 1i32] {
        let hr = unsafe { set_default(policy.ptr(), wide.as_ptr(), role) };
        if hr < 0 {
            return Err(format!(
                "Impossible de définir le périphérique par défaut (0x{:08X})",
                hr as u32
            ));
        }
    }
    Ok(())
}

/// Règle le volume maître d'un périphérique (`0..100 %`).
fn set_master_volume_scalar_noinit(device: &ComRef, percent: f64) -> Result<(), String> {
    let volume = endpoint_volume(device)
        .ok_or_else(|| "Volume du périphérique indisponible".to_string())?;
    let scalar = (percent / 100.0).clamp(0.0, 1.0) as f32;
    // SAFETY : emplacement 7 (setter, voir `GetMasterVolumeScalarFn`).
    let set_scalar: SetMasterVolumeScalarFn =
        unsafe { std::mem::transmute(vtable_slot(volume.ptr(), 7)) };
    let hr = unsafe { set_scalar(volume.ptr(), scalar, std::ptr::null()) };
    if hr < 0 {
        return Err(format!("Réglage du volume impossible (0x{:08X})", hr as u32));
    }
    Ok(())
}

/// Périphériques actifs d'un flux avec leur objet COM (pour régler leur
/// volume) — énumération brute, sur le thread d'appartement.
fn collect_flow_devices(enumerator: &ComRef, flow: Flow) -> Vec<(String, String, ComRef)> {
    let Some(devices) = enum_devices_with(enumerator, flow, DEVICE_STATE_ACTIVE)
        .ok()
        .flatten()
    else {
        return Vec::new();
    };
    let mut result = Vec::new();
    for index in 0..collection_count(&devices) {
        let Some(device) = collection_item(&devices, index) else {
            continue;
        };
        let Some(id) = device_id(&device) else {
            continue;
        };
        let name = friendly_name(&device);
        result.push((id, name, device));
    }
    result
}

/// Retrouve un périphérique enregistré parmi les périphériques actifs :
/// identifiant d'abord, puis nom exact (insensible à la casse) — même règle
/// que `Find-Device` de l'ancien script PowerShell.
fn find_flow_device<'a>(
    devices: &'a [(String, String, ComRef)],
    saved: &AudioDeviceState,
) -> Option<&'a (String, String, ComRef)> {
    devices.iter().find(|(id, name, _)| {
        id.eq_ignore_ascii_case(&saved.id) || name.eq_ignore_ascii_case(&saved.name)
    })
}

/// Photo de l'état audio courant (énumération brute, sans appartement).
fn capture_audio_state_noinit() -> Result<AudioStateSnapshot, String> {
    let enumerator = device_enumerator()?;
    let collect = |flow: Flow| -> Vec<AudioDeviceState> {
        let mut out = Vec::new();
        for (id, name, device) in collect_flow_devices(&enumerator, flow) {
            out.push(AudioDeviceState {
                id,
                name,
                volume: master_volume_percent(&device),
            });
        }
        out
    };
    let playback = collect(Flow::Output);
    let recording = collect(Flow::Input);
    let to_state = |info: DefaultDeviceInfo| AudioDeviceState {
        id: info.id,
        name: info.name,
        volume: info.volume,
    };
    Ok(AudioStateSnapshot {
        playback,
        recording,
        default_playback: default_device_info_noinit(&enumerator, Flow::Output).map(to_state),
        default_recording: default_device_info_noinit(&enumerator, Flow::Input).map(to_state),
    })
}

/// Deux périphériques enregistrés désignent-ils le même matériel ?
/// (identifiant d'abord, puis nom exact insensible à la casse)
fn same_saved_device(a: &AudioDeviceState, b: &AudioDeviceState) -> bool {
    a.id.eq_ignore_ascii_case(&b.id) || a.name.eq_ignore_ascii_case(&b.name)
}

/// Applique un profil audio : défauts (rôles console + multimédia) puis
/// volumes de tous les périphériques enregistrés. Un périphérique par défaut
/// absent est signalé dans `missing` ; un échec (défaut ou volume) est
/// consigné dans `errors`/`warnings` sans interrompre les réglages suivants.
/// Le volume du défaut n'est écrit qu'une fois (via les listes du profil ;
/// à défaut, via le défaut lui-même s'il n'y figure pas).
fn apply_audio_state_noinit(snapshot: &AudioStateSnapshot) -> Result<ApplyAudioReport, String> {
    let enumerator = device_enumerator()?;
    let playback = collect_flow_devices(&enumerator, Flow::Output);
    let recording = collect_flow_devices(&enumerator, Flow::Input);
    let mut report = ApplyAudioReport::default();

    let apply_default = |saved: &AudioDeviceState,
                          devices: &[(String, String, ComRef)],
                          report: &mut ApplyAudioReport| {
        match find_flow_device(devices, saved) {
            Some((id, _, _)) => match set_default_endpoint_noinit(id) {
                Ok(()) => report.applied += 1,
                Err(e) => {
                    if !report.errors.contains(&e) {
                        report.errors.push(e);
                    }
                }
            },
            None => report.missing.push(saved.name.clone()),
        }
    };
    if let Some(saved) = &snapshot.default_playback {
        apply_default(saved, &playback, &mut report);
    }
    if let Some(saved) = &snapshot.default_recording {
        apply_default(saved, &recording, &mut report);
    }

    let apply_volume = |saved: &AudioDeviceState,
                        devices: &[(String, String, ComRef)],
                        report: &mut ApplyAudioReport| {
        let Some(volume) = saved.volume else {
            return;
        };
        let Some((_, _, device)) = find_flow_device(devices, saved) else {
            return;
        };
        match set_master_volume_scalar_noinit(device, volume) {
            Ok(()) => report.applied += 1,
            Err(e) => report.warnings.push(format!("{} : {e}", saved.name)),
        }
    };
    for (saved_devices, devices) in [
        (&snapshot.playback, &playback),
        (&snapshot.recording, &recording),
    ] {
        for saved in saved_devices {
            apply_volume(saved, devices, &mut report);
        }
    }
    // Volume du défaut s'il n'apparaît pas dans les listes enregistrées
    // (profil incomplet ou édité à la main).
    for (saved_default, saved_list, devices) in [
        (&snapshot.default_playback, &snapshot.playback, &playback),
        (&snapshot.default_recording, &snapshot.recording, &recording),
    ] {
        if let Some(saved) = saved_default {
            if !saved_list.iter().any(|d| same_saved_device(d, saved)) {
                apply_volume(saved, devices, &mut report);
            }
        }
    }
    Ok(report)
}

/// Photo de l'état audio courant, version thread-safe (thread d'appartement
/// COM) — sert à l'export des profils.
pub fn capture_audio_state() -> Result<AudioStateSnapshot, String> {
    with_apartment(capture_audio_state_noinit)?
}

/// Applique un profil audio, version thread-safe (thread d'appartement COM).
pub fn apply_audio_state(snapshot: AudioStateSnapshot) -> Result<ApplyAudioReport, String> {
    with_apartment(move || apply_audio_state_noinit(&snapshot))?
}
