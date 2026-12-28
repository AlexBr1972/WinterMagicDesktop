//! Blocking WinHTTP, used only on a worker thread. No credentials, cookies,
//! arbitrary asset URLs or automatic redirects.
use super::*;
use std::{ffi::c_void, ptr};
use windows::Win32::Networking::WinHttp::*;

struct Handle(*mut c_void);
impl Handle {
    fn new(raw: *mut c_void) -> Result<Self> {
        if raw.is_null() {
            Err(Error::from_thread())
        } else {
            Ok(Self(raw))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: Each successful WinHTTP call transfers one owned handle.
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

pub(super) fn latest() -> Result<Vec<u8>> {
    get(
        "api.github.com",
        "/repos/AlexBr1972/WinterMagicDesktop/releases/latest",
        1024 * 1024,
    )
}

pub(super) fn asset(tag: &str, size: usize) -> Result<Vec<u8>> {
    let path = format!("/AlexBr1972/WinterMagicDesktop/releases/download/{tag}/{EXE}");
    get("github.com", &path, size)
}

fn get(host: &str, path: &str, limit: usize) -> Result<Vec<u8>> {
    // SAFETY: Synchronous session; the request and its parents stay alive for
    // all reads. WinHTTP receives the byte capacity of each local buffer.
    unsafe {
        let session = Handle::new(WinHttpOpen(
            w!("WinterMagicDesktop"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            None,
            None,
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 5000, 10000, 10000, 20000)?;
        let connection = Handle::new(WinHttpConnect(session.0, &HSTRING::from(host), 443, 0))?;
        let request = Handle::new(WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            &HSTRING::from(path),
            None,
            None,
            ptr::null(),
            WINHTTP_FLAG_SECURE | WINHTTP_FLAG_ESCAPE_DISABLE_QUERY,
        ))?;
        let disable =
            WINHTTP_DISABLE_AUTHENTICATION | WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_COOKIES;
        WinHttpSetOption(
            Some(request.0),
            WINHTTP_OPTION_DISABLE_FEATURE,
            Some(&disable.to_ne_bytes()),
        )?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(request.0, ptr::null_mut())?;
        let mut status = 0u32;
        let mut bytes = 4;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            None,
            Some(ptr::from_mut(&mut status).cast()),
            &mut bytes,
            ptr::null_mut(),
        )?;
        if host == "github.com" && matches!(status, 301 | 302 | 303 | 307 | 308) {
            let mut buf = [0u16; 8192];
            bytes = size_of_val(&buf) as u32;
            WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_LOCATION,
                None,
                Some(buf.as_mut_ptr().cast()),
                &mut bytes,
                ptr::null_mut(),
            )?;
            let url = String::from_utf16(&buf[..bytes as usize / 2]).map_err(|_| invalid())?;
            let path = url
                .strip_prefix("https://release-assets.githubusercontent.com")
                .filter(|s| s.starts_with('/') && s.bytes().all(|b| b.is_ascii_graphic()))
                .ok_or_else(invalid)?;
            return get("release-assets.githubusercontent.com", path, limit);
        }
        if status != 200 {
            return Err(Error::new(E_FAIL, format!("HTTP {status}")));
        }
        let mut data = Vec::with_capacity(if host == "api.github.com" {
            16384
        } else {
            limit
        });
        let mut chunk = [0u8; 32768];
        loop {
            WinHttpReadData(
                request.0,
                chunk.as_mut_ptr().cast(),
                chunk.len() as u32,
                &mut bytes,
            )?;
            if bytes == 0 {
                return Ok(data);
            }
            if data.len() + bytes as usize > limit {
                return Err(invalid());
            }
            data.extend_from_slice(&chunk[..bytes as usize]);
        }
    }
}
