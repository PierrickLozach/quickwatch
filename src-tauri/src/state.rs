//! Process-wide state shared by the commands, the player poller and the
//! display watchdog.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

/// Video formats a service may choose (see scripts/formats.js).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct VideoRules {
    /// 0 = no limit, else 480 / 720 / 1080 / 1440 / 2160.
    pub max_height: u32,
    /// "auto", "sdr", "hdr10", "hdr10plus", "dolbyvision".
    pub range: String,
    /// Allowed codec families: "avc", "hevc", "av1", "vp9" (empty = all).
    pub codecs: Vec<String>,
}

impl Default for VideoRules {
    fn default() -> Self {
        Self { max_height: 0, range: "auto".into(), codecs: Vec::new() }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct AudioRules {
    /// "auto", "stereo", "5.1", "7.1", "atmos".
    pub format: String,
}

impl Default for AudioRules {
    fn default() -> Self {
        Self { format: "auto".into() }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct FormatRules {
    pub video: VideoRules,
    pub audio: AudioRules,
}

impl FormatRules {
    const RANGES: &'static [&'static str] = &["auto", "sdr", "hdr10", "hdr10plus", "dolbyvision"];
    const AUDIO: &'static [&'static str] = &["auto", "stereo", "5.1", "7.1", "atmos"];
    const CODECS: &'static [&'static str] = &["avc", "hevc", "av1", "vp9"];
    const HEIGHTS: &'static [u32] = &[0, 480, 720, 1080, 1440, 2160];

    /// Unknown values fall back to "no rule", never to a broken filter.
    pub fn sanitized(&self) -> Self {
        let mut out = self.clone();
        if !Self::RANGES.contains(&out.video.range.as_str()) {
            out.video.range = "auto".into();
        }
        if !Self::AUDIO.contains(&out.audio.format.as_str()) {
            out.audio.format = "auto".into();
        }
        if !Self::HEIGHTS.contains(&out.video.max_height) {
            out.video.max_height = 0;
        }
        out.video.codecs.retain(|c| Self::CODECS.contains(&c.as_str()));
        out.video.codecs.sort();
        out.video.codecs.dedup();
        out
    }
}

/// Settings the Rust side needs (the UI owns the full settings document).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct NativeSettings {
    /// Ask services for SDR streams only (no HDR / Dolby Vision).
    pub sdr_only: bool,
    /// Ask services for stereo audio only (no 5.1 / Atmos switching).
    pub stereo_only: bool,
    /// Keep the screen awake while a video plays.
    pub keep_awake: bool,
    /// Download and install updates without asking.
    pub auto_update: bool,
    /// Browser user agent override ("" = platform default).
    pub user_agent: String,
    /// Video and audio formats services may choose.
    pub formats: FormatRules,
    /// Service id -> proxy ("socks5://host:port" or "http://host:port").
    pub proxies: std::collections::HashMap<String, String>,
    /// Keep videos (and ads) playing when Quickwatch is in the background.
    pub keep_playing: bool,
    /// Block ads and trackers in service pages.
    pub block_ads: bool,
    /// Services where the ad blocker is turned off (some refuse to play with it).
    pub block_ads_except: Vec<String>,
}

/// A proxy for a service: socks5:// or http:// with a host and a port.
pub fn valid_proxy(value: &str) -> Result<url::Url, String> {
    let url = url::Url::parse(value.trim()).map_err(|_| "invalid proxy address".to_string())?;
    if !matches!(url.scheme(), "socks5" | "http") || url.host_str().is_none() || url.port().is_none() {
        return Err("a proxy looks like socks5://127.0.0.1:40000 or http://host:8080".into());
    }
    Ok(url)
}

impl NativeSettings {
    pub fn proxy_for(&self, service: &str) -> Option<url::Url> {
        self.proxies.get(service).and_then(|p| valid_proxy(p).ok())
    }

    /// The format rules to apply, taking the old "SDR only" / "stereo only"
    /// switches into account for settings saved by earlier versions.
    pub fn effective_formats(&self) -> FormatRules {
        let mut rules = self.formats.sanitized();
        if self.sdr_only && rules.video.range == "auto" {
            rules.video.range = "sdr".into();
        }
        if self.stereo_only && rules.audio.format == "auto" {
            rules.audio.format = "stereo".into();
        }
        rules
    }
}

impl Default for NativeSettings {
    fn default() -> Self {
        Self {
            sdr_only: false,
            stereo_only: false,
            keep_awake: true,
            auto_update: true,
            user_agent: String::new(),
            formats: FormatRules::default(),
            proxies: std::collections::HashMap::new(),
            keep_playing: true,
            block_ads: true,
            block_ads_except: vec!["francetv".into(), "tf1".into(), "m6".into()],
        }
    }
}

#[derive(Default)]
pub struct AppState {
    playing: AtomicBool,
    active_provider: Mutex<Option<String>>,
    /// Webview label -> is a video playing in it.
    playing_by_view: Mutex<HashMap<String, bool>>,
    pub settings: Mutex<NativeSettings>,
    awake: Mutex<Option<keepawake::KeepAwake>>,
}

impl AppState {
    pub fn is_playing(&self) -> bool {
        self.playing.load(Ordering::SeqCst)
    }

    pub fn active_provider(&self) -> Option<String> {
        self.active_provider.lock().clone()
    }

    pub fn set_active_provider(&self, provider: Option<String>) {
        *self.active_provider.lock() = provider;
    }

    /// Record the playback state of one webview; returns the global state.
    pub fn set_view_playing(&self, label: &str, playing: bool) -> bool {
        let any = {
            let mut views = self.playing_by_view.lock();
            if playing {
                views.insert(label.to_string(), true);
            } else {
                views.remove(label);
            }
            !views.is_empty()
        };
        let was = self.playing.swap(any, Ordering::SeqCst);
        if was != any {
            self.update_awake(any);
        }
        any
    }

    fn update_awake(&self, playing: bool) {
        let keep = playing && self.settings.lock().keep_awake;
        let mut awake = self.awake.lock();
        if keep && awake.is_none() {
            match keepawake::Builder::default()
                .display(true)
                .idle(true)
                .reason("Video playback")
                .app_name("Quickwatch")
                .app_reverse_domain("ch.quickwat.quickwatch")
                .create()
            {
                Ok(guard) => *awake = Some(guard),
                Err(error) => log::warn!("could not keep the screen awake: {error}"),
            }
        } else if !keep {
            *awake = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_switches_become_format_rules() {
        let old: NativeSettings = serde_json::from_str(r#"{"sdrOnly":true,"stereoOnly":true}"#).unwrap();
        let rules = old.effective_formats();
        assert_eq!(rules.video.range, "sdr");
        assert_eq!(rules.audio.format, "stereo");
        let new: NativeSettings =
            serde_json::from_str(r#"{"formats":{"video":{"maxHeight":1080,"range":"hdr10","codecs":["hevc","avc","bogus"]},"audio":{"format":"5.1"}}}"#).unwrap();
        let rules = new.effective_formats();
        assert_eq!(rules.video.max_height, 1080);
        assert_eq!(rules.video.codecs, vec!["avc".to_string(), "hevc".to_string()]);
        assert_eq!(rules.audio.format, "5.1");
        let bad: NativeSettings = serde_json::from_str(r#"{"formats":{"video":{"maxHeight":999,"range":"x"},"audio":{"format":"9.9"}}}"#).unwrap();
        assert_eq!(bad.effective_formats(), FormatRules::default());
    }

    #[test]
    fn playing_is_true_while_any_view_plays() {
        let state = AppState::default();
        state.settings.lock().keep_awake = false;
        assert!(!state.is_playing());
        assert!(state.set_view_playing("p-netflix", true));
        assert!(state.set_view_playing("p-canalplus", true));
        assert!(state.set_view_playing("p-netflix", false));
        assert!(state.is_playing());
        assert!(!state.set_view_playing("p-canalplus", false));
        assert!(!state.is_playing());
    }
}
