//! Process-wide state shared by the commands, the player poller and the
//! display watchdog.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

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
    /// Keep videos (and ads) playing when Quickwatch is in the background.
    pub keep_playing: bool,
    /// Block ads and trackers in service pages.
    pub block_ads: bool,
    /// Services where the ad blocker is turned off (some refuse to play with it).
    pub block_ads_except: Vec<String>,
}

impl Default for NativeSettings {
    fn default() -> Self {
        Self {
            sdr_only: false,
            stereo_only: false,
            keep_awake: true,
            auto_update: true,
            user_agent: String::new(),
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
