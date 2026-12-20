//! Transport HTTP de la mise à jour : GET HTTPS via WinHTTP (FFI direct),
//! redirections suivies mais refusées hors HTTPS, délais bornés.

use super::{error, wide};
use std::ffi::c_void;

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
pub(super) fn https_get(host: &str, path: &str, headers: &str) -> Result<(u16, Vec<u8>), String> {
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
pub(super) fn download(url: &str) -> Result<Vec<u8>, String> {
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
