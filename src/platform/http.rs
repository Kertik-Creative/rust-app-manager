use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::core::{w, PCWSTR};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_CUSTOM, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE,
};

use crate::core::github::format_github_http_error;
use crate::platform::to_wide_null;

const USER_AGENT: &str = concat!("rust-app-manager/", env!("CARGO_PKG_VERSION"));
pub const MAX_TEXT_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_INSTALLER_BYTES: usize = 256 * 1024 * 1024;

struct WinHttpGuard(*mut core::ffi::c_void);

impl Drop for WinHttpGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn split_url(url: &str, allow_http: bool) -> Result<(String, u16, String, bool), String> {
    let trimmed = url.trim();
    let (is_https, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
        (true, r)
    } else if allow_http {
        if let Some(r) = trimmed.strip_prefix("http://") {
            (false, r)
        } else {
            return Err("Only HTTP/HTTPS URLs are permitted.".to_string());
        }
    } else {
        return Err("Only HTTPS URLs are permitted.".to_string());
    };
    let (host_port, path_and_query) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if host_port.is_empty() {
        return Err("URL missing host.".to_string());
    }
    let default_port = if is_https { 443u16 } else { 80u16 };
    let (host, port) = if let Some((h, p)) = host_port.rsplit_once(':') {
        let port_num = p
            .parse::<u16>()
            .map_err(|_| format!("Invalid port in URL: {p}"))?;
        (h.to_string(), port_num)
    } else {
        (host_port.to_string(), default_port)
    };
    Ok((host, port, path_and_query.to_string(), is_https))
}

fn query_custom_u64_header(req: *mut core::ffi::c_void, name: &str) -> Option<u64> {
    let name_w = to_wide_null(OsStr::new(name));
    let mut buf = [0u16; 64];
    let mut buf_bytes = (buf.len() * 2) as u32;
    let mut idx = 0u32;
    let ok = unsafe {
        WinHttpQueryHeaders(
            req,
            WINHTTP_QUERY_CUSTOM,
            PCWSTR(name_w.as_ptr()),
            Some(buf.as_mut_ptr().cast()),
            &mut buf_bytes,
            &mut idx,
        )
    }
    .is_ok();
    if !ok {
        return None;
    }
    let len = (buf_bytes as usize / 2).min(buf.len());
    let text = String::from_utf16_lossy(&buf[..len]);
    text.trim().trim_end_matches('\0').parse::<u64>().ok()
}

fn query_content_length(req: *mut core::ffi::c_void) -> Option<u64> {
    let mut buf = [0u16; 64];
    let mut buf_bytes = (buf.len() * 2) as u32;
    let mut idx = 0u32;
    let ok = unsafe {
        WinHttpQueryHeaders(
            req,
            WINHTTP_QUERY_CONTENT_LENGTH,
            PCWSTR::null(),
            Some(buf.as_mut_ptr().cast()),
            &mut buf_bytes,
            &mut idx,
        )
    }
    .is_ok();
    if !ok {
        return None;
    }
    let len = (buf_bytes as usize / 2).min(buf.len());
    String::from_utf16_lossy(&buf[..len])
        .trim()
        .trim_end_matches('\0')
        .parse::<u64>()
        .ok()
}

fn perform_get<F>(
    url: &str,
    headers: &str,
    dest_file: Option<&Path>,
    max_bytes: usize,
    allow_http: bool,
    cancel: Option<&AtomicBool>,
    mut on_progress: F,
) -> Result<Vec<u8>, String>
where
    F: FnMut(u64, Option<u64>),
{
    let (host, port, object_name, is_https) = split_url(url, allow_http)?;
    let agent_w = to_wide_null(OsStr::new(USER_AGENT));

    let mut session = unsafe {
        WinHttpOpen(
            PCWSTR(agent_w.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        )
    };
    if session.is_null() {
        session = unsafe {
            WinHttpOpen(
                PCWSTR(agent_w.as_ptr()),
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            )
        };
    }
    if session.is_null() {
        return Err(format!(
            "WinHttpOpen failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    let _session_guard = WinHttpGuard(session);

    let host_w = to_wide_null(OsStr::new(&host));
    let conn = unsafe { WinHttpConnect(session, PCWSTR(host_w.as_ptr()), port, 0) };
    if conn.is_null() {
        return Err(format!(
            "WinHttpConnect({host}) failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    let _conn_guard = WinHttpGuard(conn);

    let path_w = to_wide_null(OsStr::new(&object_name));
    let accept_all = w!("*/*");
    let accept_arr = [accept_all, PCWSTR::null()];
    let req = unsafe {
        WinHttpOpenRequest(
            conn,
            w!("GET"),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            accept_arr.as_ptr(),
            if is_https { WINHTTP_FLAG_SECURE } else { Default::default() },
        )
    };
    if req.is_null() {
        return Err(format!(
            "WinHttpOpenRequest failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    let _req_guard = WinHttpGuard(req);

    let headers_w: Vec<u16> = headers.encode_utf16().collect();
    let header_slice = (!headers_w.is_empty()).then_some(headers_w.as_slice());
    unsafe { WinHttpSendRequest(req, header_slice, None, 0, 0, 0) }
        .map_err(|e| format!("Network request failed: {e}"))?;
    unsafe { WinHttpReceiveResponse(req, std::ptr::null_mut()) }
        .map_err(|e| format!("Network response failed: {e}"))?;

    let mut status_code: u32 = 0;
    let mut status_size = std::mem::size_of::<u32>() as u32;
    let mut header_idx = 0u32;
    unsafe {
        WinHttpQueryHeaders(
            req,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut status_code as *mut u32).cast()),
            &mut status_size,
            &mut header_idx,
        )
    }
    .map_err(|e| format!("WinHttpQueryHeaders failed: {e}"))?;

    if !(200..=299).contains(&status_code) {
        let remaining = query_custom_u64_header(req, "X-RateLimit-Remaining");
        let reset = query_custom_u64_header(req, "X-RateLimit-Reset");
        return Err(format_github_http_error(status_code, remaining, reset));
    }

    let content_len = query_content_length(req);
    if let Some(len) = content_len {
        if len as usize > max_bytes {
            return Err(format!(
                "Download exceeds safety limit ({len} bytes > {max_bytes} bytes)."
            ));
        }
    }

    let mut out_file = if let Some(path) = dest_file {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("Failed to create dir: {e}"))?;
        }
        Some(File::create(path).map_err(|e| format!("Failed to create download file: {e}"))?)
    } else {
        None
    };

    let mut total_read = 0usize;
    let mut mem_buf = Vec::new();
    let mut chunk = vec![0u8; 64 * 1024];

    loop {
        if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            drop(out_file);
            if let Some(path) = dest_file {
                let _ = fs::remove_file(path);
            }
            return Err("Download cancelled.".to_string());
        }
        let mut read_now = 0u32;
        unsafe {
            WinHttpReadData(
                req,
                chunk.as_mut_ptr().cast(),
                chunk.len() as u32,
                &mut read_now,
            )
        }
        .map_err(|e| format!("WinHttpReadData failed: {e}"))?;
        if read_now == 0 {
            break;
        }
        let n = read_now as usize;
        total_read = total_read.saturating_add(n);
        if total_read > max_bytes {
            drop(out_file);
            if let Some(path) = dest_file {
                let _ = fs::remove_file(path);
            }
            return Err("Download exceeded maximum allowed size.".to_string());
        }
        if let Some(file) = out_file.as_mut() {
            file.write_all(&chunk[..n])
                .map_err(|e| format!("Failed to write download: {e}"))?;
        } else {
            mem_buf.extend_from_slice(&chunk[..n]);
        }
        on_progress(total_read as u64, content_len);
    }

    if let Some(file) = out_file.as_mut() {
        file.flush()
            .map_err(|e| format!("Failed to flush download: {e}"))?;
    }

    Ok(mem_buf)
}

pub fn http_get_text(url: &str, extra_headers: &str) -> Result<String, String> {
    let bytes = perform_get(url, extra_headers, None, MAX_TEXT_BYTES, false, None, |_, _| {})?;
    String::from_utf8(bytes).map_err(|e| format!("Invalid UTF-8 response: {e}"))
}

/// Fetches a JSON catalog text document, allowing plain `http://` (e.g. VPS dashboard endpoint).
/// Installer binary downloads remain strictly HTTPS-only.
pub fn http_get_catalog_text(url: &str, extra_headers: &str) -> Result<String, String> {
    let bytes = perform_get(url, extra_headers, None, MAX_TEXT_BYTES, true, None, |_, _| {})?;
    String::from_utf8(bytes).map_err(|e| format!("Invalid UTF-8 response: {e}"))
}

pub fn http_download_file<F>(
    url: &str,
    dest: &Path,
    cancel: &AtomicBool,
    on_progress: F,
) -> Result<(), String>
where
    F: FnMut(u64, Option<u64>),
{
    let headers = "Accept: application/octet-stream\r\n";
    perform_get(
        url,
        headers,
        Some(dest),
        MAX_INSTALLER_BYTES,
        false,
        Some(cancel),
        on_progress,
    )?;
    Ok(())
}
