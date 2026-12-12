//! HTTP GET for the launcher (update check, saves list and downloads, setup downloads).
//!
//! On Windows this is WinHTTP, which ships with the system: no `curl.exe`, no extra crate, and the
//! system's proxy settings and certificate store are used. Elsewhere (only the type checks and tests
//! run there) it falls back to `curl`.

use anyhow::{Result, bail};
use std::path::Path;

/// Tries a GET up to this many times before giving up.
const ATTEMPTS: u32 = 3;

/// Reads `url` into memory.
pub fn get(url: &str, timeout_secs: u32) -> Result<Vec<u8>> {
    let mut body = Vec::new();
    with_retries(|| {
        body.clear();
        fetch(url, timeout_secs, &mut |chunk| {
            body.extend_from_slice(chunk);
            Ok(())
        })
    })?;
    Ok(body)
}

/// Reads `url` into the file `to` (written through `<to>.part`, renamed when whole). `progress` is told
/// how many bytes are in so far.
pub fn download(url: &str, to: &Path, timeout_secs: u32, progress: &mut dyn FnMut(u64)) -> Result<()> {
    let part = to.with_extension("part");
    let result = with_retries(|| {
        use std::io::Write;
        let mut file = std::fs::File::create(&part)?;
        let mut total = 0u64;
        progress(0);
        fetch(url, timeout_secs, &mut |chunk| {
            file.write_all(chunk)?;
            total += chunk.len() as u64;
            progress(total);
            Ok(())
        })?;
        file.flush()?;
        Ok(())
    });
    match result {
        Ok(()) => {
            std::fs::rename(&part, to)?;
            Ok(())
        }
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            Err(e)
        }
    }
}

fn with_retries(mut attempt: impl FnMut() -> Result<()>) -> Result<()> {
    let mut last = None;
    for n in 0..ATTEMPTS {
        match attempt() {
            Ok(()) => return Ok(()),
            Err(e) => {
                last = Some(e);
                if n + 1 < ATTEMPTS {
                    std::thread::sleep(std::time::Duration::from_secs(2));
                }
            }
        }
    }
    Err(last.expect("at least one attempt"))
}

/// Splits `http(s)://host[:port]/path?query` into (secure, host, port, path).
#[cfg_attr(not(windows), allow(dead_code))]
fn split_url(url: &str) -> Result<(bool, &str, u16, &str)> {
    let (secure, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("http://") {
        (false, r)
    } else {
        bail!("not an http(s) address: {url}");
    };
    let (authority, path) = match rest.find(['/', '?']) {
        Some(i) if rest.as_bytes()[i] == b'/' => (&rest[..i], &rest[i..]),
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) if p.chars().all(|c| c.is_ascii_digit()) && !p.is_empty() => (h, p.parse::<u16>()?),
        _ => (authority, if secure { 443 } else { 80 }),
    };
    if host.is_empty() {
        bail!("no host in {url}");
    }
    Ok((secure, host, port, path))
}

#[cfg(windows)]
fn fetch(url: &str, timeout_secs: u32, sink: &mut dyn FnMut(&[u8]) -> Result<()>) -> Result<()> {
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::Networking::WinHttp::*;

    struct Handle(*mut c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { WinHttpCloseHandle(self.0) };
            }
        }
    }
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }
    fn failed(what: &str) -> anyhow::Error {
        anyhow::anyhow!("{what} failed (Windows error {})", unsafe { GetLastError() })
    }

    let (secure, host, port, path) = split_url(url)?;
    let ms = (timeout_secs.max(1) * 1000).min(i32::MAX as u32) as i32;
    unsafe {
        let agent = wide("VIgilante");
        let session = Handle(WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0));
        if session.0.is_null() {
            return Err(failed("WinHttpOpen"));
        }
        // resolve, connect, send, receive: each step may take this long (not the whole download).
        WinHttpSetTimeouts(session.0, ms, ms, ms, ms);
        let host_w = wide(host);
        let connection = Handle(WinHttpConnect(session.0, host_w.as_ptr(), port, 0));
        if connection.0.is_null() {
            return Err(failed("WinHttpConnect"));
        }
        let verb = wide("GET");
        let path_w = wide(&if path.starts_with('/') { path.to_string() } else { format!("/{path}") });
        let flags = if secure { WINHTTP_FLAG_SECURE } else { 0 };
        let request = Handle(WinHttpOpenRequest(connection.0, verb.as_ptr(), path_w.as_ptr(), null(), null(), null_mut(), flags));
        if request.0.is_null() {
            return Err(failed("WinHttpOpenRequest"));
        }
        if WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0) == 0 {
            return Err(failed("sending the request"));
        }
        if WinHttpReceiveResponse(request.0, null_mut()) == 0 {
            return Err(failed("receiving the response"));
        }
        let mut status = 0u32;
        let mut size = std::mem::size_of::<u32>() as u32;
        if WinHttpQueryHeaders(request.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, null(), &mut status as *mut u32 as *mut c_void, &mut size, null_mut()) == 0 {
            return Err(failed("reading the status"));
        }
        if !(200..300).contains(&status) {
            bail!("the server answered HTTP {status}");
        }
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let mut got = 0u32;
            if WinHttpReadData(request.0, buf.as_mut_ptr() as *mut c_void, buf.len() as u32, &mut got) == 0 {
                return Err(failed("reading the data"));
            }
            if got == 0 {
                return Ok(());
            }
            sink(&buf[..got as usize])?;
        }
    }
}

#[cfg(not(windows))]
fn fetch(url: &str, timeout_secs: u32, sink: &mut dyn FnMut(&[u8]) -> Result<()>) -> Result<()> {
    use anyhow::Context;
    let out = std::process::Command::new("curl")
        .args(["--silent", "--show-error", "--fail", "--location", "--max-time", &timeout_secs.to_string(), url])
        .output()
        .context("curl is not available")?;
    if !out.status.success() {
        bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
    }
    sink(&out.stdout)
}

#[cfg(test)]
mod tests {
    use super::split_url;

    /// Needs the network: `cargo test -p vigilante --bin vigilante live_get -- --ignored`.
    #[test]
    #[ignore]
    fn live_get() {
        let body = super::get("https://git.gtahub.st/api/v1/repos/johnders/VIgilante/releases/latest", 30).unwrap();
        assert!(String::from_utf8_lossy(&body).contains("tag_name"));
        let to = std::env::temp_dir().join("vigilante-http-test.json");
        let mut last = 0;
        super::download("https://git.gtahub.st/api/v1/repos/johnders/VIgilante/releases/latest", &to, 30, &mut |n| last = n).unwrap();
        assert_eq!(last as usize, body.len());
        let _ = std::fs::remove_file(&to);
    }

    #[test]
    fn urls_split() {
        assert_eq!(split_url("https://git.gtahub.st/a/b?x=1").unwrap(), (true, "git.gtahub.st", 443, "/a/b?x=1"));
        assert_eq!(split_url("http://h:8080/p").unwrap(), (false, "h", 8080, "/p"));
        assert_eq!(split_url("https://h").unwrap(), (true, "h", 443, "/"));
        assert_eq!(split_url("https://h?q=1").unwrap(), (true, "h", 443, "?q=1"));
        assert!(split_url("ftp://h/").is_err());
    }
}
