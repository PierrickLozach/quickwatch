//! macOS backend: CoreGraphics display modes.

use core_foundation::base::{CFType, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::CFDictionary;
use core_foundation::string::CFString;
use core_graphics::display::{
    kDisplayModeInterlacedFlag, CGConfigureOption, CGDisplay,
    CGDisplayMode,
};

use super::{DisplayInfo, DisplayMode, HdrState, Scope, SystemCheck};

fn to_mode(mode: &CGDisplayMode, display: &CGDisplay) -> DisplayMode {
    let mut refresh = mode.refresh_rate();
    if refresh == 0.0 && display.is_builtin() {
        // Built-in panels report 0; they run at 60 Hz unless ProMotion.
        refresh = 60.0;
    }
    DisplayMode {
        width: mode.width() as u32,
        height: mode.height() as u32,
        pixel_width: mode.pixel_width() as u32,
        pixel_height: mode.pixel_height() as u32,
        refresh: (refresh * 1000.0).round() / 1000.0,
        bits: mode.bit_depth() as u32,
        interlaced: mode.io_flags() & kDisplayModeInterlacedFlag != 0,
        native_id: mode.mode_id() as i64,
    }
}

/// `CGDisplayMode::all_display_modes` in core-graphics 0.25 takes ownership
/// of modes that the array still owns, which over-releases them and crashes
/// later. Retain each mode before wrapping it.
fn copy_all_modes(id: u32, options: &CFDictionary<CFType, CFType>) -> Vec<CGDisplayMode> {
    use core_foundation::array::{CFArray, CFArrayRef};
    use core_graphics::display::{CGDisplayCopyAllDisplayModes, CGDisplayModeRetain};
    use foreign_types::ForeignType;
    unsafe {
        let raw: CFArrayRef = CGDisplayCopyAllDisplayModes(id, options.as_concrete_TypeRef());
        if raw.is_null() {
            return Vec::new();
        }
        let array: CFArray<*const std::ffi::c_void> = CFArray::wrap_under_create_rule(raw);
        array
            .iter()
            .map(|item| {
                let ptr = *item as *mut core_graphics::sys::CGDisplayMode;
                CGDisplayModeRetain(ptr);
                CGDisplayMode::from_ptr(ptr)
            })
            .collect()
    }
}

fn all_modes(id: u32) -> Vec<CGDisplayMode> {
    // kCGDisplayShowDuplicateLowResolutionModes reads as NULL through the
    // crate's binding; its value (checked with Swift on macOS 26) is
    // "kCGDisplayResolution". Without it, HiDPI ("looks like") modes are missing.
    let key = CFString::from_static_string("kCGDisplayResolution");
    let options = CFDictionary::from_CFType_pairs(&[(key.as_CFType(), CFBoolean::true_value().as_CFType())]);
    copy_all_modes(id, &options)
}

fn parse_id(display_id: &str) -> Result<u32, String> {
    display_id.parse::<u32>().map_err(|_| format!("invalid display id {display_id}"))
}

pub fn list() -> Result<Vec<DisplayInfo>, String> {
    let ids = CGDisplay::active_displays().map_err(|e| format!("CoreGraphics error {e}"))?;
    let mut out = Vec::new();
    for id in ids {
        let display = CGDisplay::new(id);
        let Some(current) = display.display_mode() else { continue };
        let current = to_mode(&current, &display);
        let mut modes: Vec<DisplayMode> = Vec::new();
        for mode in all_modes(id) {
            let mode = to_mode(&mode, &display);
            if !modes.iter().any(|m| m == &mode) {
                modes.push(mode);
            }
        }
        modes.sort_by(|a, b| {
            (b.pixel_width * b.pixel_height)
                .cmp(&(a.pixel_width * a.pixel_height))
                .then(b.width.cmp(&a.width))
                .then(b.refresh.partial_cmp(&a.refresh).unwrap_or(std::cmp::Ordering::Equal))
        });
        let name = if display.is_builtin() {
            "Built-in display".to_string()
        } else {
            format!("Display {} ({}x{})", display.unit_number() + 1, current.pixel_width, current.pixel_height)
        };
        out.push(DisplayInfo {
            id: id.to_string(),
            name,
            primary: display.is_main(),
            builtin: display.is_builtin(),
            current,
            modes,
            hdr: None,
        });
    }
    Ok(out)
}

pub fn current(display_id: &str) -> Result<(DisplayMode, Option<HdrState>), String> {
    let display = CGDisplay::new(parse_id(display_id)?);
    let mode = display.display_mode().ok_or_else(|| format!("display {display_id} not found"))?;
    Ok((to_mode(&mode, &display), None))
}

pub fn set_mode(display_id: &str, wanted: &DisplayMode, scope: Scope) -> Result<(), String> {
    let id = parse_id(display_id)?;
    let display = CGDisplay::new(id);
    let mode = all_modes(id)
        .into_iter()
        .find(|m| m.mode_id() as i64 == wanted.native_id && to_mode(m, &display) == *wanted)
        .ok_or("this mode is no longer offered by the display")?;
    let config = display.begin_configuration().map_err(|e| format!("CoreGraphics error {e}"))?;
    if let Err(e) = display.configure_display_with_display_mode(&config, &mode) {
        let _ = display.cancel_configuration(&config);
        return Err(format!("CoreGraphics refused the mode (error {e})"));
    }
    let option = match scope {
        Scope::App => CGConfigureOption::ConfigureForAppOnly,
        Scope::Session => CGConfigureOption::ConfigureForSession,
        Scope::Permanent => CGConfigureOption::ConfigurePermanently,
    };
    display
        .complete_configuration(&config, option)
        .map_err(|e| format!("CoreGraphics could not apply the mode (error {e})"))
}

pub fn set_hdr(_display_id: &str, _enabled: bool) -> Result<(), String> {
    Err("macOS does not let apps switch HDR; use System Settings > Displays".into())
}

pub fn system_checks() -> Vec<SystemCheck> {
    Vec::new()
}

pub fn apply_system_fix(id: &str, _value: &str) -> Result<(), String> {
    Err(format!("{id} is not a macOS setting"))
}

pub fn autostart_enabled() -> bool {
    false
}

pub fn set_autostart(_enabled: bool) -> Result<(), String> {
    Err("start at login is only offered on Windows".into())
}
