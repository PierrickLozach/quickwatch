//! Display mode lock.
//!
//! Projectors and AV receivers re-sync (black screen for several seconds)
//! whenever the HDMI signal changes: resolution, refresh rate, bit depth or
//! HDR state. This module lets the user pick one exact mode, applies it only
//! when nothing is playing, watches for anything else changing it, logs every
//! change with its context, and can put the chosen mode back.

use serde::{Deserialize, Serialize};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as platform;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use self::windows as platform;

#[cfg(not(any(windows, target_os = "macos")))]
mod other;
#[cfg(not(any(windows, target_os = "macos")))]
use other as platform;

pub mod watchdog;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DisplayMode {
    /// Logical width (macOS points; equals pixels on Windows).
    pub width: u32,
    pub height: u32,
    /// Real pixel size sent over the cable.
    pub pixel_width: u32,
    pub pixel_height: u32,
    /// Exact refresh rate in Hz (23.976, 24, 50, 59.94, 60...).
    pub refresh: f64,
    /// Bits per pixel (32 = 8-bit colour, 30 = 10-bit).
    pub bits: u32,
    pub interlaced: bool,
    /// Platform value that identifies the mode exactly
    /// (Windows: dmDisplayFrequency in Hz, macOS: IODisplayModeID).
    pub native_id: i64,
}

impl DisplayMode {
    /// Two modes are the same signal if pixels, refresh, depth and scan match.
    pub fn same_signal(&self, other: &DisplayMode) -> bool {
        self.pixel_width == other.pixel_width
            && self.pixel_height == other.pixel_height
            && (self.refresh - other.refresh).abs() < 0.05
            && (self.bits == other.bits || self.bits == 0 || other.bits == 0)
            && self.interlaced == other.interlaced
    }

    pub fn label(&self) -> String {
        let scan = if self.interlaced { "i" } else { "" };
        format!("{}x{}{} @ {:.3} Hz", self.pixel_width, self.pixel_height, scan, self.refresh)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HdrState {
    pub supported: bool,
    pub enabled: bool,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DisplayInfo {
    pub id: String,
    pub name: String,
    pub primary: bool,
    pub builtin: bool,
    pub current: DisplayMode,
    pub modes: Vec<DisplayMode>,
    pub hdr: Option<HdrState>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Scope {
    /// Until Quickwatch quits (Windows CDS_FULLSCREEN, macOS ForAppOnly).
    App,
    /// Until logout/reboot.
    Session,
    /// Saved in the system settings.
    Permanent,
}

pub fn list() -> Result<Vec<DisplayInfo>, String> {
    platform::list()
}

pub fn current(display_id: &str) -> Result<(DisplayMode, Option<HdrState>), String> {
    platform::current(display_id)
}

/// Find the platform mode that matches the requested signal, then apply it.
pub fn apply(display_id: &str, wanted: &DisplayMode, scope: Scope) -> Result<DisplayMode, String> {
    let displays = platform::list()?;
    let display = displays
        .iter()
        .find(|d| d.id == display_id)
        .ok_or_else(|| format!("display {display_id} not found"))?;
    if display.current.same_signal(wanted) && display.current.width == wanted.width {
        return Ok(display.current.clone());
    }
    let target = best_match(&display.modes, wanted)
        .ok_or_else(|| format!("{} is not offered by this display", wanted.label()))?;
    platform::set_mode(display_id, &target, scope)?;
    Ok(target)
}

pub fn set_hdr(display_id: &str, enabled: bool) -> Result<(), String> {
    platform::set_hdr(display_id, enabled)
}

/// Windows: go back to the mode saved in the registry (used to undo an
/// app-only mode when Quickwatch quits).
#[cfg(windows)]
pub fn windows_restore_registry_mode(display_id: &str) {
    platform::restore_registry_mode(display_id);
}

/// Exact match first (including logical size for HiDPI on macOS), then the
/// same signal with the closest logical size.
pub fn best_match(modes: &[DisplayMode], wanted: &DisplayMode) -> Option<DisplayMode> {
    if let Some(exact) = modes.iter().find(|m| {
        m.same_signal(wanted) && m.width == wanted.width && m.height == wanted.height && m.bits == wanted.bits
    }) {
        return Some(exact.clone());
    }
    modes
        .iter()
        .filter(|m| m.same_signal(wanted))
        .min_by_key(|m| (m.width as i64 - wanted.width as i64).abs() + (m.height as i64 - wanted.height as i64).abs())
        .cloned()
}

/// Windows/Linux-specific system settings that are known to make the screen
/// re-sync during playback. Read-only list plus an optional fix.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SystemCheck {
    pub id: String,
    /// Current value as shown to the user ("on", "off", "unknown").
    pub state: String,
    /// The value Quickwatch recommends for a projector setup.
    pub recommended: String,
    pub fixable: bool,
}

pub fn system_checks() -> Vec<SystemCheck> {
    platform::system_checks()
}

pub fn apply_system_fix(id: &str, value: &str) -> Result<(), String> {
    platform::apply_system_fix(id, value)
}

pub fn autostart_enabled() -> bool {
    platform::autostart_enabled()
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    platform::set_autostart(enabled)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(w: u32, h: u32, pw: u32, ph: u32, hz: f64, bits: u32) -> DisplayMode {
        DisplayMode { width: w, height: h, pixel_width: pw, pixel_height: ph, refresh: hz, bits, interlaced: false, native_id: 0 }
    }

    #[test]
    fn signal_comparison_tolerates_rounding_only() {
        let a = mode(1920, 1080, 1920, 1080, 59.94, 32);
        assert!(a.same_signal(&mode(1920, 1080, 1920, 1080, 59.9401, 32)));
        assert!(!a.same_signal(&mode(1920, 1080, 1920, 1080, 60.0, 32)));
        assert!(!a.same_signal(&mode(1920, 1080, 1920, 1080, 23.976, 32)));
        assert!(!a.same_signal(&mode(3840, 2160, 3840, 2160, 59.94, 32)));
        assert!(!a.same_signal(&mode(1920, 1080, 1920, 1080, 59.94, 30)));
    }

    /// Runs the real backend on this machine (CI runs it on macOS and Windows).
    #[test]
    fn lists_the_displays_of_this_machine() {
        let displays = list().expect("listing displays");
        for display in &displays {
            assert!(!display.modes.is_empty(), "{} has no modes", display.name);
            assert!(display.current.pixel_width > 0 && display.current.refresh >= 0.0);
            let (current, _) = current(&display.id).expect("current mode");
            assert!(current.same_signal(&display.current));
            assert!(best_match(&display.modes, &display.current).is_some(), "current mode of {} not in its list", display.name);
        }
        let _ = system_checks();
    }

    /// Listing modes over and over must not over-release CoreGraphics objects.
    #[test]
    fn listing_repeatedly_is_memory_safe() {
        let mut total = 0;
        for _ in 0..200 {
            total += list().expect("listing displays").iter().map(|d| d.modes.len()).sum::<usize>();
        }
        assert!(total > 0 || list().unwrap().is_empty());
    }

    #[test]
    fn best_match_prefers_exact_logical_size() {
        let modes = vec![
            mode(1920, 1080, 3840, 2160, 60.0, 32),
            mode(3840, 2160, 3840, 2160, 60.0, 32),
            mode(3840, 2160, 3840, 2160, 24.0, 32),
        ];
        let wanted = mode(3840, 2160, 3840, 2160, 24.0, 32);
        assert_eq!(best_match(&modes, &wanted).unwrap().refresh, 24.0);
        let hidpi = mode(1920, 1080, 3840, 2160, 60.0, 32);
        assert_eq!(best_match(&modes, &hidpi).unwrap().width, 1920);
        assert!(best_match(&modes, &mode(1280, 720, 1280, 720, 50.0, 32)).is_none());
    }
}

#[cfg(test)]
mod debug_dump {
    #[test]
    #[ignore]
    fn dump() {
        for d in super::list().unwrap() {
            println!("{} {:?} current={:?}", d.id, d.name, d.current);
            println!("count {}", d.modes.len()); for m in d.modes.iter().filter(|m| m.width != m.pixel_width) { println!("   {:?}", m); }
        }
    }
}
