//! Fallback for platforms without a display backend (Linux builds compile, but
//! the display lock is unavailable there).

use super::{DisplayInfo, DisplayMode, HdrState, Scope, SystemCheck};

pub fn list() -> Result<Vec<DisplayInfo>, String> {
    Ok(Vec::new())
}

pub fn current(_display_id: &str) -> Result<(DisplayMode, Option<HdrState>), String> {
    Err("display control is not available on this system".into())
}

pub fn set_mode(_display_id: &str, _mode: &DisplayMode, _scope: Scope) -> Result<(), String> {
    Err("display control is not available on this system".into())
}

pub fn set_hdr(_display_id: &str, _enabled: bool) -> Result<(), String> {
    Err("display control is not available on this system".into())
}

pub fn system_checks() -> Vec<SystemCheck> {
    Vec::new()
}

pub fn apply_system_fix(id: &str, _value: &str) -> Result<(), String> {
    Err(format!("{id} is not available on this system"))
}

pub fn autostart_enabled() -> bool {
    false
}

pub fn set_autostart(_enabled: bool) -> Result<(), String> {
    Err("start at login is only offered on Windows".into())
}
