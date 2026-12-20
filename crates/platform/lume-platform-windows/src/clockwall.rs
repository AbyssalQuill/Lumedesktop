//! Wall-clock time and the time zone's city (the time widget's city card).

use lume_platform::LocalTime;
use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_SZ, RegCloseKey, RegGetValueW,
    RegLoadMUIStringW, RegOpenKeyExW,
};
use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTimeAsFileTime};
use windows::Win32::System::Time::{
    DYNAMIC_TIME_ZONE_INFORMATION, GetDynamicTimeZoneInformation, GetTimeZoneInformationForYear,
    TIME_ZONE_INFORMATION,
};
use windows_core::{HSTRING, PCWSTR, PWSTR, w};

use crate::util::from_wide;

pub fn now() -> LocalTime {
    let t = unsafe { GetLocalTime() };
    LocalTime {
        year: t.wYear,
        month: t.wMonth as u8,
        day: t.wDay as u8,
        hour: t.wHour as u8,
        minute: t.wMinute as u8,
        second: t.wSecond as u8,
        millis: t.wMilliseconds,
    }
}

/// The first city Windows names for the current zone: its display name
/// ("(UTC+08:00) 北京，重庆，香港特别行政区，乌鲁木齐") after the offset, up to
/// the first separator. The localized name first, as the original read it.
pub fn zone_city() -> Option<String> {
    let mut zone = DYNAMIC_TIME_ZONE_INFORMATION::default();
    if unsafe { GetDynamicTimeZoneInformation(&mut zone) } == u32::MAX {
        return None;
    }
    let key_name = from_wide(&zone.TimeZoneKeyName);
    if key_name.is_empty() {
        return None;
    }
    let path = HSTRING::from(format!(
        "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Time Zones\\{key_name}"
    ));
    let mut key = HKEY::default();
    unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, &path, None, KEY_READ, &mut key) }
        .ok()
        .ok()?;
    let mut display = [0u16; 256];
    let mut ok = unsafe {
        RegLoadMUIStringW(
            key,
            w!("MUI_Display"),
            Some(PWSTR(display.as_mut_ptr())),
            (display.len() * 2) as u32,
            None,
            0,
            PCWSTR::null(),
        )
    }
    .is_ok();
    if !ok {
        let mut bytes = (display.len() * 2 - 2) as u32;
        ok = unsafe {
            RegGetValueW(
                key,
                None,
                w!("Display"),
                RRF_RT_REG_SZ,
                None,
                Some(display.as_mut_ptr().cast()),
                Some(&mut bytes),
            )
        }
        .is_ok();
    }
    let _ = unsafe { RegCloseKey(key) };
    ok.then(|| city(&from_wide(&display))).flatten()
}

fn city(display: &str) -> Option<String> {
    let rest = display.split_once(')').map_or(display, |(_, r)| r);
    let first = rest.split([',', '，', '、', ';', '；']).next()?.trim();
    (!first.is_empty()).then(|| first.to_owned())
}

#[cfg(test)]
mod tests {
    #[test]
    fn city_from_display_name() {
        assert_eq!(
            super::city("(UTC+08:00) 北京，重庆，香港特别行政区，乌鲁木齐").as_deref(),
            Some("北京")
        );
        assert_eq!(
            super::city("(UTC) Coordinated Universal Time"),
            Some("Coordinated Universal Time".into())
        );
        assert_eq!(super::city("(UTC+01:00) "), None);
    }
}

fn switch(t: &SYSTEMTIME) -> Option<lume_platform::ZoneSwitch> {
    (t.wMonth != 0).then_some(lume_platform::ZoneSwitch {
        year: t.wYear,
        month: t.wMonth as u8,
        day: t.wDay as u8,
        weekday: t.wDayOfWeek as u8,
        hour: t.wHour as u8,
        minute: t.wMinute as u8,
        second: t.wSecond as u8,
        millis: t.wMilliseconds,
    })
}

/// The zone's rules for `year`: Windows' own history of the zone, or its
/// fixed rules when dynamic daylight time is off.
pub fn zone_rules(year: i32) -> Option<lume_platform::ZoneRules> {
    let year = u16::try_from(year)
        .ok()
        .filter(|y| (1..=9999).contains(y))?;
    let mut zone = DYNAMIC_TIME_ZONE_INFORMATION::default();
    if unsafe { GetDynamicTimeZoneInformation(&mut zone) } == u32::MAX {
        return None;
    }
    let mut r = TIME_ZONE_INFORMATION::default();
    if zone.DynamicDaylightTimeDisabled {
        r.Bias = zone.Bias;
        r.StandardBias = zone.StandardBias;
        r.DaylightBias = zone.DaylightBias;
        r.StandardDate = zone.StandardDate;
        r.DaylightDate = zone.DaylightDate;
    } else {
        unsafe { GetTimeZoneInformationForYear(year, Some(&zone), &mut r) }.ok()?;
    }
    Some(lume_platform::ZoneRules {
        bias: r.Bias,
        standard_bias: r.StandardBias,
        daylight_bias: r.DaylightBias,
        standard: switch(&r.StandardDate),
        daylight: switch(&r.DaylightDate),
    })
}

pub fn epoch_millis() -> i64 {
    let ft = unsafe { GetSystemTimeAsFileTime() };
    let ticks = (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime);
    (ticks / 10_000) as i64 - 11_644_473_600_000
}
