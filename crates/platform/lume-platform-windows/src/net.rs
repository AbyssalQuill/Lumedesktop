//! [`Net`] on Windows (`platform/windows/weather/weather_http.cpp`,
//! `weather_backend.cpp`): HTTPS through WinHTTP with the system proxy
//! (or past it, for location lookups), gzip and deflate decoded; the
//! location service's position when the user already lets desktop apps
//! use it (never a prompt); the region and language countries; the
//! system clock's offset. Everything blocks and runs on worker threads.

use lume_platform::net::{Fix, FixSource, Net, Request, Response};
use windows::Devices::Geolocation::{Geolocator, PositionSource, PositionStatus};
use windows::Foundation::TimeSpan;
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::Globalization::{GetUserDefaultGeoName, GetUserDefaultLocaleName};
use windows::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
    WINHTTP_ACCESS_TYPE_NO_PROXY, WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_FLAG_SECURE,
    WINHTTP_OPTION_DECOMPRESSION, WINHTTP_QUERY_EXPIRES, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_LAST_MODIFIED, WINHTTP_QUERY_RETRY_AFTER, WINHTTP_QUERY_STATUS_CODE,
    WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts,
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW,
};
use windows::Win32::System::Time::{
    FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime,
};
use windows_core::{HSTRING, PCWSTR};

/// 100-ns ticks from 1601 to 1970.
const EPOCH_TICKS: i64 = 116_444_736_000_000_000;
const DECOMPRESS_ALL: u32 = 3;

#[derive(Debug, Default)]
pub struct WinNet;

/// Closes a WinHTTP handle when it goes.
struct Handle(*mut core::ffi::c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            let _ = unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// A header's text, empty when absent.
fn header(request: *mut core::ffi::c_void, level: u32) -> String {
    let mut buffer = [0u16; 256];
    let mut bytes = (buffer.len() * 2) as u32;
    let mut index = 0;
    let ok = unsafe {
        WinHttpQueryHeaders(
            request,
            level,
            PCWSTR::null(),
            Some(buffer.as_mut_ptr().cast()),
            &mut bytes,
            &mut index,
        )
    };
    if ok.is_err() {
        return String::new();
    }
    String::from_utf16_lossy(&buffer[..(bytes as usize / 2).min(buffer.len())])
}

fn get(r: &Request) -> Option<Response> {
    let rest = r.url.strip_prefix("https://")?;
    let (host, path) = rest
        .find('/')
        .map_or((rest, "/"), |i| (&rest[..i], &rest[i..]));
    if host.is_empty() || host.contains(['@', ':']) {
        return None;
    }
    let agent = r
        .headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("User-Agent"))
        .map_or("Lume", |(_, v)| v.as_str());
    let open = |access: WINHTTP_ACCESS_TYPE| {
        Handle(unsafe {
            WinHttpOpen(
                &HSTRING::from(agent),
                access,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            )
        })
    };
    let mut session = open(if r.direct {
        WINHTTP_ACCESS_TYPE_NO_PROXY
    } else {
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY
    });
    if session.0.is_null() && !r.direct {
        // Before Windows 8.1: the proxy WinHTTP itself was set to.
        session = open(WINHTTP_ACCESS_TYPE_DEFAULT_PROXY);
    }
    if session.0.is_null() {
        return None;
    }
    let t = r.timeout_ms.min(60_000) as i32;
    unsafe {
        let _ = WinHttpSetTimeouts(session.0, t, t, t, t);
        let _ = WinHttpSetOption(
            Some(session.0),
            WINHTTP_OPTION_DECOMPRESSION,
            Some(&DECOMPRESS_ALL.to_ne_bytes()),
        );
    }
    let connection = Handle(unsafe { WinHttpConnect(session.0, &HSTRING::from(host), 443, 0) });
    if connection.0.is_null() {
        return None;
    }
    let request = Handle(unsafe {
        WinHttpOpenRequest(
            connection.0,
            &HSTRING::from("GET"),
            &HSTRING::from(path),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        )
    });
    if request.0.is_null() {
        return None;
    }
    for (k, v) in &r.headers {
        if k.eq_ignore_ascii_case("User-Agent")
            || k.contains([':', '\r', '\n'])
            || v.contains(['\r', '\n'])
        {
            continue;
        }
        let line = wide(&format!("{k}: {v}"));
        let _ = unsafe {
            WinHttpAddRequestHeaders(request.0, &line[..line.len() - 1], WINHTTP_ADDREQ_FLAG_ADD)
        };
    }
    unsafe {
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).ok()?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).ok()?;
    }
    let mut status = 0u32;
    let mut size = 4u32;
    let mut index = 0;
    unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut status).cast()),
            &mut size,
            &mut index,
        )
        .ok()?;
    }
    let mut body = Vec::new();
    loop {
        let mut available = 0u32;
        unsafe { WinHttpQueryDataAvailable(request.0, &mut available).ok()? };
        if available == 0 {
            break;
        }
        if body.len() + available as usize > r.max_bytes {
            return None;
        }
        let start = body.len();
        body.resize(start + available as usize, 0);
        let mut read = 0u32;
        unsafe {
            WinHttpReadData(
                request.0,
                body[start..].as_mut_ptr().cast(),
                available,
                &mut read,
            )
            .ok()?;
        }
        body.truncate(start + read as usize);
        if read == 0 {
            break;
        }
    }
    Some(Response {
        status: u16::try_from(status).unwrap_or(0),
        body: String::from_utf8(body).ok()?,
        retry_after: header(request.0, WINHTTP_QUERY_RETRY_AFTER),
        expires: header(request.0, WINHTTP_QUERY_EXPIRES),
        last_modified: header(request.0, WINHTTP_QUERY_LAST_MODIFIED),
    })
}

fn consent(root: HKEY, path: &str) -> Option<String> {
    let mut value = [0u16; 16];
    let mut bytes = (value.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(
            root,
            &HSTRING::from(path),
            &HSTRING::from("Value"),
            RRF_RT_REG_SZ,
            None,
            Some(value.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    r.is_ok()
        .then(|| String::from_utf16_lossy(&value[..(bytes as usize / 2).saturating_sub(1)]))
}

/// The user already lets desktop apps use location: asking prompts no one.
fn location_allowed() -> bool {
    const STORE: &str =
        r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\location";
    let desktop = format!(r"{STORE}\NonPackaged");
    consent(HKEY_LOCAL_MACHINE, STORE).as_deref() != Some("Deny")
        && consent(HKEY_CURRENT_USER, STORE).as_deref() == Some("Allow")
        && consent(HKEY_CURRENT_USER, &desktop).as_deref() == Some("Allow")
}

fn locate() -> Option<Fix> {
    if !location_allowed() {
        return None;
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let g = Geolocator::new().ok()?;
    if matches!(
        g.LocationStatus().ok()?,
        PositionStatus::Disabled | PositionStatus::NotAvailable
    ) {
        return None;
    }
    let position = g
        .GetGeopositionAsyncWithAgeAndTimeout(
            TimeSpan {
                Duration: 15 * 60 * 10_000_000,
            },
            TimeSpan {
                Duration: 10 * 10_000_000,
            },
        )
        .ok()?
        .get()
        .ok()?;
    let c = position.Coordinate().ok()?;
    let p = c.Point().ok()?.Position().ok()?;
    let source = match c.PositionSource().unwrap_or(PositionSource::Unknown) {
        PositionSource::Satellite => FixSource::Satellite,
        PositionSource::WiFi => FixSource::Wifi,
        PositionSource::Cellular => FixSource::Cellular,
        _ => FixSource::Coarse,
    };
    Some(Fix {
        latitude: p.Latitude,
        longitude: p.Longitude,
        accuracy_meters: c.Accuracy().ok()?,
        source,
        at: (c.Timestamp().ok()?.UniversalTime - EPOCH_TICKS) / 10_000,
    })
}

fn countries() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut add = |code: &[u16]| {
        let s = String::from_utf16_lossy(code);
        if s.len() == 2 && s.bytes().all(|c| c.is_ascii_uppercase()) && !out.contains(&s) {
            out.push(s);
        }
    };
    let mut region = [0u16; 16];
    let n = unsafe { GetUserDefaultGeoName(&mut region) };
    if n > 1 {
        add(&region[..n as usize - 1]);
    }
    let mut locale = [0u16; 85];
    let n = unsafe { GetUserDefaultLocaleName(&mut locale) };
    if n > 1 {
        let name = &locale[..n as usize - 1];
        if let Some(dash) = name.iter().rposition(|c| *c == u16::from(b'-')) {
            add(&name[dash + 1..]);
        }
    }
    out
}

fn offset(at: i64) -> Option<i32> {
    let ticks = at.checked_mul(10_000)?.checked_add(EPOCH_TICKS)?;
    let utc = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let mut system = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    let mut back = FILETIME::default();
    unsafe {
        FileTimeToSystemTime(&utc, &mut system).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &system, &mut local).ok()?;
        SystemTimeToFileTime(&local, &mut back).ok()?;
    }
    let local = (i64::from(back.dwHighDateTime) << 32) | i64::from(back.dwLowDateTime);
    Some(((local - ticks) / 600_000_000) as i32)
}

impl Net for WinNet {
    fn get(&self, request: &Request) -> Option<Response> {
        get(request)
    }

    fn locate(&self) -> Option<Fix> {
        locate()
    }

    fn countries(&self) -> Vec<String> {
        countries()
    }

    fn utc_offset(&self, at: i64) -> Option<i32> {
        offset(at)
    }

    fn now(&self) -> i64 {
        crate::clockwall::epoch_millis()
    }
}
