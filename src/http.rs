//! A plain HTTPS GET through WinHTTP: Windows' own TLS and proxy settings, nothing to launch.

use std::ffi::c_void;

use windows::core::*;
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Networking::WinHttp::*;

struct Handle(*mut c_void);

impl Handle {
    fn new(h: *mut c_void) -> Result<Handle> {
        if h.is_null() {
            Err(Error::from_win32())
        } else {
            Ok(Handle(h))
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

/// The body of `https://<host><path>`, if the answer is 200 OK.
pub fn get(host: &str, path: &str) -> Result<String> {
    const LIMIT: usize = 1 << 20;
    unsafe {
        let session = Handle::new(WinHttpOpen(w!("MacWin"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
        WinHttpSetTimeouts(session.0, 10_000, 10_000, 10_000, 15_000)?;
        let conn = Handle::new(WinHttpConnect(session.0, &HSTRING::from(host), INTERNET_DEFAULT_HTTPS_PORT, 0))?;
        let req = Handle::new(WinHttpOpenRequest(conn.0, w!("GET"), &HSTRING::from(path), None, None, std::ptr::null(), WINHTTP_FLAG_SECURE))?;
        WinHttpSendRequest(req.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(req.0, std::ptr::null_mut())?;
        let (mut status, mut len) = (0u32, 4u32);
        WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            None,
            Some(&mut status as *mut u32 as *mut c_void),
            &mut len,
            std::ptr::null_mut(),
        )?;
        if status != 200 {
            return Err(Error::new(E_FAIL, format!("HTTP {status}")));
        }
        let mut body = Vec::new();
        let mut buf = [0u8; 8192];
        loop {
            let mut n = 0;
            WinHttpReadData(req.0, buf.as_mut_ptr() as *mut c_void, buf.len() as u32, &mut n)?;
            if n == 0 {
                return Ok(String::from_utf8_lossy(&body).into_owned());
            }
            body.extend_from_slice(&buf[..n as usize]);
            if body.len() > LIMIT {
                return Err(Error::new(E_FAIL, "answer too long"));
            }
        }
    }
}
