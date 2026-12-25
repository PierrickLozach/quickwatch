//! Windows backend: GDI display settings + DisplayConfig (HDR, exact refresh).

use std::mem::size_of;

use windows::core::PCWSTR;
use windows::Win32::Devices::Display::{
    DisplayConfigGetDeviceInfo, DisplayConfigSetDeviceInfo, GetDisplayConfigBufferSizes, QueryDisplayConfig,
    DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO, DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
    DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, DISPLAYCONFIG_DEVICE_INFO_HEADER,
    DISPLAYCONFIG_DEVICE_INFO_SET_ADVANCED_COLOR_STATE, DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO, DISPLAYCONFIG_MODE_INFO,
    DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE, DISPLAYCONFIG_SOURCE_DEVICE_NAME,
    DISPLAYCONFIG_TARGET_DEVICE_NAME, QDC_ONLY_ACTIVE_PATHS,
};
use windows::Win32::Foundation::{ERROR_SUCCESS, LUID};
use windows::Win32::Graphics::Gdi::{
    ChangeDisplaySettingsExW, EnumDisplayDevicesW, EnumDisplaySettingsExW, CDS_FULLSCREEN, CDS_GLOBAL, CDS_TEST,
    CDS_TYPE, CDS_UPDATEREGISTRY, DEVMODEW, DISPLAY_DEVICEW, DISPLAY_DEVICE_ATTACHED_TO_DESKTOP,
    DISPLAY_DEVICE_PRIMARY_DEVICE, DISP_CHANGE, DISP_CHANGE_SUCCESSFUL, DM_BITSPERPEL, DM_DISPLAYFLAGS,
    DM_DISPLAYFREQUENCY, DM_PELSHEIGHT, DM_PELSWIDTH, ENUM_CURRENT_SETTINGS, ENUM_DISPLAY_SETTINGS_FLAGS,
    ENUM_DISPLAY_SETTINGS_MODE,
};
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_DWORD, REG_SZ, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
};

use super::{DisplayInfo, DisplayMode, HdrState, Scope, SystemCheck};

const INTERLACED_FLAG: u32 = 2;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

struct Adapter {
    device_name: String,
    primary: bool,
}

fn adapters() -> Vec<Adapter> {
    let mut out = Vec::new();
    for index in 0..32u32 {
        let mut device = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
        let ok = unsafe { EnumDisplayDevicesW(PCWSTR::null(), index, &mut device, 0) };
        if !ok.as_bool() {
            break;
        }
        if device.StateFlags.0 & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP.0 == 0 {
            continue;
        }
        out.push(Adapter {
            device_name: from_wide(&device.DeviceName),
            primary: device.StateFlags.0 & DISPLAY_DEVICE_PRIMARY_DEVICE.0 != 0,
        });
    }
    out
}

/// What DisplayConfig knows about the monitor behind a GDI device name.
#[derive(Default, Clone)]
struct TargetInfo {
    friendly_name: Option<String>,
    exact_refresh: Option<f64>,
    hdr: Option<HdrState>,
    adapter: Option<LUID>,
    target_id: u32,
}

fn header(kind: windows::Win32::Devices::Display::DISPLAYCONFIG_DEVICE_INFO_TYPE, size: usize, adapter: LUID, id: u32)
    -> DISPLAYCONFIG_DEVICE_INFO_HEADER {
    DISPLAYCONFIG_DEVICE_INFO_HEADER { r#type: kind, size: size as u32, adapterId: adapter, id }
}

fn target_info(gdi_name: &str) -> TargetInfo {
    let mut path_count = 0u32;
    let mut mode_count = 0u32;
    unsafe {
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count) != ERROR_SUCCESS {
            return TargetInfo::default();
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
        if QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut path_count,
            paths.as_mut_ptr(),
            &mut mode_count,
            modes.as_mut_ptr(),
            None,
        ) != ERROR_SUCCESS
        {
            return TargetInfo::default();
        }
        paths.truncate(path_count as usize);
        for path in &paths {
            let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
                header: header(
                    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                    size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>(),
                    path.sourceInfo.adapterId,
                    path.sourceInfo.id,
                ),
                ..Default::default()
            };
            if DisplayConfigGetDeviceInfo(&mut source.header) != 0 || from_wide(&source.viewGdiDeviceName) != gdi_name {
                continue;
            }
            let mut info = TargetInfo {
                adapter: Some(path.targetInfo.adapterId),
                target_id: path.targetInfo.id,
                ..Default::default()
            };
            let rate = path.targetInfo.refreshRate;
            if rate.Denominator != 0 {
                info.exact_refresh = Some(rate.Numerator as f64 / rate.Denominator as f64);
            }
            let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME {
                header: header(
                    DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                    size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>(),
                    path.targetInfo.adapterId,
                    path.targetInfo.id,
                ),
                ..Default::default()
            };
            if DisplayConfigGetDeviceInfo(&mut target.header) == 0 {
                let name = from_wide(&target.monitorFriendlyDeviceName);
                if !name.is_empty() {
                    info.friendly_name = Some(name);
                }
            }
            let mut color = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO {
                header: header(
                    DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO,
                    size_of::<DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO>(),
                    path.targetInfo.adapterId,
                    path.targetInfo.id,
                ),
                ..Default::default()
            };
            if DisplayConfigGetDeviceInfo(&mut color.header) == 0 {
                let bits = color.Anonymous.value;
                info.hdr = Some(HdrState { supported: bits & 1 != 0, enabled: bits & 2 != 0 });
            }
            return info;
        }
    }
    TargetInfo::default()
}

fn devmode_to_mode(dm: &DEVMODEW, exact_refresh: Option<f64>) -> DisplayMode {
    let flags = unsafe { dm.Anonymous2.dmDisplayFlags };
    let hz = dm.dmDisplayFrequency;
    // GDI rounds 23.976/59.94 down to 23/59; DisplayConfig has the exact value.
    let refresh = match exact_refresh {
        Some(exact) if (exact - hz as f64).abs() < 1.0 => (exact * 1000.0).round() / 1000.0,
        _ => match hz {
            23 => 23.976,
            29 => 29.97,
            59 => 59.94,
            119 => 119.88,
            other => other as f64,
        },
    };
    DisplayMode {
        width: dm.dmPelsWidth,
        height: dm.dmPelsHeight,
        pixel_width: dm.dmPelsWidth,
        pixel_height: dm.dmPelsHeight,
        refresh,
        bits: dm.dmBitsPerPel,
        interlaced: flags & INTERLACED_FLAG != 0,
        native_id: hz as i64,
    }
}

fn read_mode(device: &[u16], index: ENUM_DISPLAY_SETTINGS_MODE) -> Option<DEVMODEW> {
    let mut dm = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
    let ok = unsafe { EnumDisplaySettingsExW(PCWSTR(device.as_ptr()), index, &mut dm, ENUM_DISPLAY_SETTINGS_FLAGS(0)) };
    ok.as_bool().then_some(dm)
}

pub fn list() -> Result<Vec<DisplayInfo>, String> {
    let mut out = Vec::new();
    for adapter in adapters() {
        let device = wide(&adapter.device_name);
        let Some(current_dm) = read_mode(&device, ENUM_CURRENT_SETTINGS) else { continue };
        let target = target_info(&adapter.device_name);
        let current = devmode_to_mode(&current_dm, target.exact_refresh);
        let mut modes: Vec<DisplayMode> = Vec::new();
        for index in 0..4096u32 {
            let Some(dm) = read_mode(&device, ENUM_DISPLAY_SETTINGS_MODE(index)) else { break };
            let mode = devmode_to_mode(&dm, None);
            if mode.bits >= 24 && !modes.iter().any(|m| m == &mode) {
                modes.push(mode);
            }
        }
        modes.sort_by(|a, b| {
            (b.pixel_width * b.pixel_height)
                .cmp(&(a.pixel_width * a.pixel_height))
                .then(b.refresh.partial_cmp(&a.refresh).unwrap_or(std::cmp::Ordering::Equal))
        });
        let name = target.friendly_name.clone().unwrap_or_else(|| adapter.device_name.trim_start_matches("\\\\.\\").to_string());
        out.push(DisplayInfo {
            id: adapter.device_name.clone(),
            name,
            primary: adapter.primary,
            builtin: false,
            current,
            modes,
            hdr: target.hdr,
        });
    }
    Ok(out)
}

pub fn current(display_id: &str) -> Result<(DisplayMode, Option<HdrState>), String> {
    let device = wide(display_id);
    let dm = read_mode(&device, ENUM_CURRENT_SETTINGS).ok_or_else(|| format!("display {display_id} not found"))?;
    let target = target_info(display_id);
    Ok((devmode_to_mode(&dm, target.exact_refresh), target.hdr))
}

fn disp_change_message(code: DISP_CHANGE) -> String {
    match code.0 {
        1 => "the computer must be restarted for this mode".into(),
        -1 => "the display driver refused this mode".into(),
        -2 => "this mode is not supported".into(),
        -3 => "Windows could not save the setting".into(),
        -4 => "invalid flags".into(),
        -5 => "invalid parameter".into(),
        -6 => "the display adapter is busy".into(),
        other => format!("Windows error {other}"),
    }
}

pub fn set_mode(display_id: &str, mode: &DisplayMode, scope: Scope) -> Result<(), String> {
    let device = wide(display_id);
    let mut dm = read_mode(&device, ENUM_CURRENT_SETTINGS).ok_or_else(|| format!("display {display_id} not found"))?;
    dm.dmPelsWidth = mode.pixel_width;
    dm.dmPelsHeight = mode.pixel_height;
    dm.dmBitsPerPel = mode.bits;
    dm.dmDisplayFrequency = mode.native_id as u32;
    dm.Anonymous2.dmDisplayFlags = if mode.interlaced { INTERLACED_FLAG } else { 0 };
    dm.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_BITSPERPEL | DM_DISPLAYFREQUENCY | DM_DISPLAYFLAGS;

    let test = unsafe { ChangeDisplaySettingsExW(PCWSTR(device.as_ptr()), Some(&dm), None, CDS_TEST, None) };
    if test != DISP_CHANGE_SUCCESSFUL {
        return Err(disp_change_message(test));
    }
    let flags: CDS_TYPE = match scope {
        Scope::App => CDS_FULLSCREEN,
        Scope::Session => CDS_TYPE(0),
        Scope::Permanent => CDS_UPDATEREGISTRY | CDS_GLOBAL,
    };
    let result = unsafe { ChangeDisplaySettingsExW(PCWSTR(device.as_ptr()), Some(&dm), None, flags, None) };
    if result == DISP_CHANGE_SUCCESSFUL {
        Ok(())
    } else {
        Err(disp_change_message(result))
    }
}

pub fn restore_registry_mode(display_id: &str) {
    let device = wide(display_id);
    unsafe {
        let _ = ChangeDisplaySettingsExW(PCWSTR(device.as_ptr()), None, None, CDS_TYPE(0), None);
    }
}

pub fn set_hdr(display_id: &str, enabled: bool) -> Result<(), String> {
    let target = target_info(display_id);
    let adapter = target.adapter.ok_or("HDR state is not available for this display")?;
    if !target.hdr.map(|h| h.supported).unwrap_or(false) {
        return Err("this display does not support HDR".into());
    }
    let mut state = DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE {
        header: header(
            DISPLAYCONFIG_DEVICE_INFO_SET_ADVANCED_COLOR_STATE,
            size_of::<DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE>(),
            adapter,
            target.target_id,
        ),
        ..Default::default()
    };
    state.Anonymous.value = u32::from(enabled);
    let code = unsafe { DisplayConfigSetDeviceInfo(&state.header) };
    if code == 0 {
        Ok(())
    } else {
        Err(format!("Windows refused to change HDR (error {code})"))
    }
}

// ---- Known Windows settings that make projectors re-sync --------------------

const VIDEO_SETTINGS: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\VideoSettings";
const GPU_PREFS: &str = "Software\\Microsoft\\DirectX\\UserGpuPreferences";

fn read_dword(subkey: &str, value: &str) -> Option<u32> {
    let (subkey, value) = (wide(subkey), wide(value));
    let mut data = 0u32;
    let mut size = size_of::<u32>() as u32;
    let code = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut data as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    (code == ERROR_SUCCESS).then_some(data)
}

fn write_dword(subkey: &str, value: &str, data: u32) -> Result<(), String> {
    let (subkey, value) = (wide(subkey), wide(value));
    let code = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value.as_ptr()),
            REG_DWORD.0,
            Some(&data as *const u32 as *const _),
            size_of::<u32>() as u32,
        )
    };
    if code == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(format!("registry write failed ({})", code.0))
    }
}

fn read_string(subkey: &str, value: &str) -> Option<String> {
    let (subkey, value) = (wide(subkey), wide(value));
    let mut buf = vec![0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    let code = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut size),
        )
    };
    (code == ERROR_SUCCESS).then(|| from_wide(&buf))
}

fn write_string(subkey: &str, value: &str, data: &str) -> Result<(), String> {
    let (subkey, value, data) = (wide(subkey), wide(value), wide(data));
    let code = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value.as_ptr()),
            REG_SZ.0,
            Some(data.as_ptr() as *const _),
            (data.len() * 2) as u32,
        )
    };
    if code == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(format!("registry write failed ({})", code.0))
    }
}

/// `DirectXUserGlobalSettings` is a `key=value;` list shared by several toggles.
fn global_gpu_flag(name: &str) -> Option<bool> {
    let settings = read_string(GPU_PREFS, "DirectXUserGlobalSettings")?;
    settings
        .split(';')
        .filter_map(|pair| pair.split_once('='))
        .find(|(key, _)| key.trim() == name)
        .map(|(_, value)| value.trim() == "1")
}

pub fn set_global_flag_in(settings: &str, name: &str, on: bool) -> String {
    let mut pairs: Vec<(String, String)> = settings
        .split(';')
        .filter_map(|pair| pair.split_once('='))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .filter(|(k, _)| !k.is_empty())
        .collect();
    let value = if on { "1" } else { "0" }.to_string();
    match pairs.iter_mut().find(|(k, _)| k == name) {
        Some(pair) => pair.1 = value,
        None => pairs.push((name.to_string(), value)),
    }
    pairs.iter().map(|(k, v)| format!("{k}={v};")).collect()
}

fn on_off(value: Option<bool>) -> String {
    match value {
        Some(true) => "on".into(),
        Some(false) => "off".into(),
        None => "default".into(),
    }
}

pub fn system_checks() -> Vec<SystemCheck> {
    vec![
        SystemCheck {
            // Settings > Apps > Video playback > "Stream HDR video".
            id: "streamHdrVideo".into(),
            state: on_off(read_dword(VIDEO_SETTINGS, "EnableHDRForPlayback").map(|v| v != 0)),
            recommended: "off".into(),
            fixable: true,
        },
        SystemCheck {
            // "Automatically process video to enhance it".
            id: "autoEnhanceVideo".into(),
            state: on_off(read_dword(VIDEO_SETTINGS, "EnableAutoEnhanceDuringPlayback").map(|v| v != 0)),
            recommended: "off".into(),
            fixable: true,
        },
        SystemCheck {
            // Settings > Display > Graphics > Auto HDR.
            id: "autoHdr".into(),
            state: on_off(global_gpu_flag("AutoHDREnable")),
            recommended: "off".into(),
            fixable: true,
        },
        SystemCheck {
            // Settings > Display > Graphics > Variable refresh rate.
            id: "variableRefreshRate".into(),
            state: on_off(global_gpu_flag("VRROptimizeEnable")),
            recommended: "off".into(),
            fixable: true,
        },
    ]
}

pub fn apply_system_fix(id: &str, value: &str) -> Result<(), String> {
    let on = match value {
        "on" => true,
        "off" => false,
        _ => return Err("value must be on or off".into()),
    };
    match id {
        "streamHdrVideo" => write_dword(VIDEO_SETTINGS, "EnableHDRForPlayback", u32::from(on)),
        "autoEnhanceVideo" => write_dword(VIDEO_SETTINGS, "EnableAutoEnhanceDuringPlayback", u32::from(on)),
        "autoHdr" | "variableRefreshRate" => {
            let key = if id == "autoHdr" { "AutoHDREnable" } else { "VRROptimizeEnable" };
            let current = read_string(GPU_PREFS, "DirectXUserGlobalSettings").unwrap_or_default();
            write_string(GPU_PREFS, "DirectXUserGlobalSettings", &set_global_flag_in(&current, key, on))
        }
        _ => Err(format!("unknown setting {id}")),
    }
}

// ---- Start with Windows -------------------------------------------------------

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE: &str = "Quickwatch";

pub fn autostart_enabled() -> bool {
    read_string(RUN_KEY, RUN_VALUE).is_some()
}

/// Start Quickwatch hidden at login so the display lock is always active.
pub fn set_autostart(enabled: bool) -> Result<(), String> {
    if enabled {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        write_string(RUN_KEY, RUN_VALUE, &format!("\"{}\" --background", exe.display()))
    } else {
        let (subkey, value) = (wide(RUN_KEY), wide(RUN_VALUE));
        let code = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, PCWSTR(subkey.as_ptr()), PCWSTR(value.as_ptr())) };
        if code == ERROR_SUCCESS || code.0 == 2 {
            Ok(())
        } else {
            Err(format!("registry delete failed ({})", code.0))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::set_global_flag_in;

    #[test]
    fn global_flags_are_edited_in_place() {
        assert_eq!(set_global_flag_in("", "AutoHDREnable", false), "AutoHDREnable=0;");
        assert_eq!(
            set_global_flag_in("SwapEffectUpgradeEnable=1;AutoHDREnable=1;", "AutoHDREnable", false),
            "SwapEffectUpgradeEnable=1;AutoHDREnable=0;"
        );
        assert_eq!(
            set_global_flag_in("VRROptimizeEnable=0;", "AutoHDREnable", true),
            "VRROptimizeEnable=0;AutoHDREnable=1;"
        );
    }
}
