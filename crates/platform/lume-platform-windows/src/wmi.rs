//! A built-in screen's brightness through WMI (`root\WMI`,
//! `WmiMonitorBrightness`), as the original's `WmiRead` and `WmiWrite`.
//! Runs on the system worker.

use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, CoSetProxyBlanket, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
    RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemLocator, IWbemServices, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY, WbemLocator,
};
use windows_core::{BSTR, PCWSTR, w};

/// `RPC_C_AUTHN_WINNT`, `RPC_C_AUTHZ_NONE`.
const AUTHN_WINNT: u32 = 10;
const AUTHZ_NONE: u32 = 0;

fn services() -> Option<IWbemServices> {
    let locator: IWbemLocator =
        unsafe { CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER) }.ok()?;
    let empty = BSTR::new();
    let services = unsafe {
        locator.ConnectServer(
            &BSTR::from("ROOT\\WMI"),
            &empty,
            &empty,
            &empty,
            0,
            &empty,
            None,
        )
    }
    .ok()?;
    unsafe {
        let _ = CoSetProxyBlanket(
            &services,
            AUTHN_WINNT,
            AUTHZ_NONE,
            PCWSTR::null(),
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        );
    }
    Some(services)
}

/// The first active row of `query`.
fn first(services: &IWbemServices, query: &str) -> Option<IWbemClassObject> {
    let rows = unsafe {
        services.ExecQuery(
            &BSTR::from("WQL"),
            &BSTR::from(query),
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            None,
        )
    }
    .ok()?;
    let mut row = [None];
    let mut returned = 0u32;
    unsafe { rows.Next(2000, &mut row, &mut returned) }
        .ok()
        .ok()?;
    if returned == 0 {
        return None;
    }
    row[0].take()
}

/// The built-in screen's brightness, 0–100.
pub fn brightness() -> Option<u8> {
    let services = services()?;
    let row = first(
        &services,
        "SELECT CurrentBrightness FROM WmiMonitorBrightness WHERE Active=TRUE",
    )?;
    let mut value = VARIANT::default();
    unsafe { row.Get(w!("CurrentBrightness"), 0, &mut value, None, None) }.ok()?;
    u32::try_from(&value).ok().map(|v| v.min(100) as u8)
}

pub fn set_brightness(percent: u8) -> bool {
    (|| -> Option<()> {
        let services = services()?;
        let row = first(
            &services,
            "SELECT * FROM WmiMonitorBrightnessMethods WHERE Active=TRUE",
        )?;
        let mut path = VARIANT::default();
        unsafe { row.Get(w!("__PATH"), 0, &mut path, None, None) }.ok()?;
        let path = BSTR::try_from(&path).ok()?;
        let mut class = None;
        unsafe {
            services.GetObject(
                &BSTR::from("WmiMonitorBrightnessMethods"),
                Default::default(),
                None,
                Some(&mut class),
                None,
            )
        }
        .ok()?;
        let mut signature = None;
        unsafe {
            class?.GetMethod(
                w!("WmiSetBrightness"),
                0,
                &mut signature,
                std::ptr::null_mut(),
            )
        }
        .ok()?;
        let input = unsafe { signature?.SpawnInstance(0) }.ok()?;
        unsafe {
            input.Put(w!("Timeout"), 0, &VARIANT::from(0i32), 0).ok()?;
            input
                .Put(w!("Brightness"), 0, &VARIANT::from(percent.min(100)), 0)
                .ok()?;
            services
                .ExecMethod(
                    &path,
                    &BSTR::from("WmiSetBrightness"),
                    Default::default(),
                    None,
                    &input,
                    None,
                    None,
                )
                .ok()?;
        }
        Some(())
    })()
    .is_some()
}
