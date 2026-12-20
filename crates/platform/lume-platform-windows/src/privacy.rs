//! Whether a privacy-guarded capability (Wi-Fi control, which Windows ties
//! to location access) may be used without a prompt the user didn't ask
//! for (`silent_privacy.h`). Only an explicit refusal counts: an
//! unpackaged build, where the check itself is unavailable, goes ahead.

use windows::Security::Authorization::AppCapabilityAccess::{
    AppCapability, AppCapabilityAccessStatus,
};
use windows_core::HSTRING;

pub fn allowed(capability: &str) -> bool {
    !AppCapability::Create(&HSTRING::from(capability))
        .and_then(|c| c.CheckAccess())
        .is_ok_and(|s| {
            s == AppCapabilityAccessStatus::DeniedByUser
                || s == AppCapabilityAccessStatus::DeniedBySystem
        })
}
