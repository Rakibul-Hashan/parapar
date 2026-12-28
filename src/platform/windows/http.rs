//! Reads files from the internet with the HTTP client of Windows, which knows
//! the certificates and the proxy of this computer.
use super::wide;
use anyhow::{bail, ensure, Context, Result};
use std::ffi::c_void;
use std::io;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Networking::WinHttp::*;

const AGENT: &str = concat!("Parapar/", env!("CARGO_PKG_VERSION"));
const SECOND: i32 = 1000;

/// Closes a WinHTTP handle. None can be created from a null handle.
struct Handle(*mut c_void);

impl Handle {
    fn new(handle: *mut c_void) -> Result<Self> {
        ensure!(!handle.is_null(), failure());
        Ok(Self(handle))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle is valid and owned by this value.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn failure() -> String {
    let error = io::Error::last_os_error();
    match error.raw_os_error().map(|code| code as u32) {
        Some(ERROR_WINHTTP_NAME_NOT_RESOLVED | ERROR_WINHTTP_CANNOT_CONNECT) => {
            "GitHub cannot be reached. Check the internet connection.".into()
        }
        Some(ERROR_WINHTTP_TIMEOUT) => "GitHub did not answer in time.".into(),
        Some(ERROR_WINHTTP_SECURE_FAILURE) => "There is no secure connection to GitHub. Check the date and time.".into(),
        _ => format!("The connection to GitHub failed: {error}"),
    }
}

fn check(success: i32) -> Result<()> {
    ensure!(success != 0, failure());
    Ok(())
}

/// Reads a whole file of at most `limit` bytes. `progress` gets the bytes so far.
pub fn get(address: &str, limit: u64, progress: impl Fn(u64)) -> Result<Vec<u8>> {
    let (is_secure, rest) = match address.split_once("://") {
        Some(("https", rest)) => (true, rest),
        // Only for builds that look for releases on a test server.
        Some(("http", rest)) if crate::update::RELEASES.starts_with("http://") => (false, rest),
        _ => bail!("{address} is not a secure address"),
    };
    let (host, path) = rest.split_once('/').context("incomplete address")?;
    let (host, port) = match host.split_once(':') {
        Some((host, port)) => (host, port.parse()?),
        None => (host, if is_secure { 443 } else { 80 }),
    };
    let (agent, host, path, verb) = (wide(AGENT), wide(host), wide(&format!("/{path}")), wide("GET"));
    let mut content = Vec::new();
    // SAFETY: all texts end with zero and outlive the calls, and the handles are
    // closed in reverse order.
    unsafe {
        let session = WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0);
        let session = Handle::new(session)?;
        check(WinHttpSetTimeouts(session.0, 15 * SECOND, 15 * SECOND, 30 * SECOND, 30 * SECOND))?;
        let connection = Handle::new(WinHttpConnect(session.0, host.as_ptr(), port, 0))?;
        let flags = if is_secure { WINHTTP_FLAG_SECURE } else { 0 };
        let request = WinHttpOpenRequest(connection.0, verb.as_ptr(), path.as_ptr(), null(), null(), null(), flags);
        let request = Handle::new(request)?;
        check(WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0))?;
        check(WinHttpReceiveResponse(request.0, null_mut()))?;
        match status(&request)? {
            200 => (),
            403 | 429 => bail!("GitHub is busy. Try again in an hour."),
            404 => bail!("No published version was found."),
            code => bail!("GitHub answered with error {code}."),
        }
        let mut part = vec![0u8; 64 * 1024];
        loop {
            let mut count = 0;
            check(WinHttpReadData(request.0, part.as_mut_ptr().cast(), part.len() as u32, &mut count))?;
            if count == 0 {
                return Ok(content);
            }
            content.extend_from_slice(&part[..count as usize]);
            ensure!(content.len() as u64 <= limit, "The download is larger than expected.");
            progress(content.len() as u64);
        }
    }
}

unsafe fn status(request: &Handle) -> Result<u32> {
    let mut code = 0u32;
    let mut size = size_of::<u32>() as u32;
    let wanted = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
    check(WinHttpQueryHeaders(request.0, wanted, null(), (&raw mut code).cast(), &mut size, null_mut()))?;
    Ok(code)
}
