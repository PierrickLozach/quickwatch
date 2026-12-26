//! Watches the display mode once a second, logs every change with what was
//! playing at the time, and puts the locked mode back according to policy.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use super::{DisplayMode, HdrState, Scope};
use crate::state::AppState;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum RestorePolicy {
    /// Only log changes.
    Never,
    /// Put the mode back as soon as nothing is playing (default).
    #[default]
    WhenStopped,
    /// Put the mode back at once, even during playback.
    Immediately,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LockConfig {
    pub display_id: String,
    pub mode: DisplayMode,
    pub scope: Scope,
    #[serde(default)]
    pub apply_at_launch: bool,
    #[serde(default)]
    pub restore: RestorePolicy,
    /// Some(true/false) keeps Windows HDR on/off; None leaves it alone.
    #[serde(default)]
    pub hdr: Option<bool>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DisplayEvent {
    pub at: u64,
    pub display_id: String,
    pub from: String,
    pub to: String,
    pub hdr_from: Option<bool>,
    pub hdr_to: Option<bool>,
    pub during_playback: bool,
    pub provider: Option<String>,
    /// "external" (another program or the driver), "quickwatch" (applied by
    /// the lock), "restore" (lock put the mode back), "gaveUp".
    pub cause: String,
}

const MAX_EVENTS: usize = 300;
const MAX_RESTORES: usize = 3;
const RESTORE_WINDOW: Duration = Duration::from_secs(600);

#[derive(Default)]
struct Inner {
    lock: Option<LockConfig>,
    last: HashMap<String, (DisplayMode, Option<HdrState>)>,
    events: VecDeque<DisplayEvent>,
    restores: VecDeque<Instant>,
    gave_up: bool,
    ours_until: Option<Instant>,
    /// The mode (and HDR state) Quickwatch just asked for: only a change to
    /// exactly this is logged as Quickwatch's; anything else is external.
    ours_target: Option<(DisplayMode, Option<bool>)>,
    applied_once: bool,
}

#[derive(Clone, Default)]
pub struct Watchdog {
    inner: Arc<Mutex<Inner>>,
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

impl Watchdog {
    pub fn load_events(&self, events: Vec<DisplayEvent>) {
        let mut inner = self.inner.lock();
        inner.events = events.into_iter().rev().take(MAX_EVENTS).rev().collect();
    }

    pub fn events(&self) -> Vec<DisplayEvent> {
        self.inner.lock().events.iter().cloned().collect()
    }

    pub fn clear_events(&self) {
        self.inner.lock().events.clear();
    }

    pub fn lock_config(&self) -> Option<LockConfig> {
        self.inner.lock().lock.clone()
    }

    pub fn set_lock(&self, lock: Option<LockConfig>) {
        let mut inner = self.inner.lock();
        if inner.lock != lock {
            inner.gave_up = false;
            inner.restores.clear();
        }
        inner.lock = lock;
    }

    /// Apply a mode chosen by the user. Refused while a video plays unless forced.
    pub fn apply_now(&self, app: &AppHandle, display_id: &str, mode: &DisplayMode, scope: Scope, force: bool)
        -> Result<DisplayMode, String> {
        let state = app.state::<AppState>();
        if state.is_playing() && !force {
            return Err("playbackActive".into());
        }
        {
            let mut inner = self.inner.lock();
            inner.ours_until = Some(Instant::now() + Duration::from_secs(6));
            inner.ours_target = Some((mode.clone(), None));
        }
        super::apply(display_id, mode, scope)
    }

    /// Called once at launch, before anything plays.
    pub fn apply_at_launch(&self, app: &AppHandle) {
        let Some(lock) = self.lock_config() else { return };
        if !lock.apply_at_launch {
            return;
        }
        if let Err(error) = self.apply_now(app, &lock.display_id, &lock.mode, lock.scope, false) {
            log::warn!("could not apply the locked display mode at launch: {error}");
        }
        if let Some(hdr) = lock.hdr {
            if let Ok((_, Some(state))) = super::current(&lock.display_id) {
                if state.supported && state.enabled != hdr {
                    let mut inner = self.inner.lock();
                    inner.ours_until = Some(Instant::now() + Duration::from_secs(6));
                    inner.ours_target = Some((lock.mode.clone(), Some(hdr)));
                    drop(inner);
                    let _ = super::set_hdr(&lock.display_id, hdr);
                }
            }
        }
        self.inner.lock().applied_once = true;
    }

    /// Undo an app-only mode before quitting (Windows does not always do it).
    pub fn release(&self) {
        let lock = self.lock_config();
        if let Some(lock) = lock {
            if lock.scope == Scope::App {
                #[cfg(windows)]
                super::windows_restore_registry_mode(&lock.display_id);
            }
        }
    }

    pub fn spawn(&self, app: AppHandle) {
        let watchdog = self.clone();
        std::thread::Builder::new()
            .name("display-watchdog".into())
            .spawn(move || {
                let mut ids: Vec<String> = Vec::new();
                let mut last_scan = Instant::now() - Duration::from_secs(60);
                loop {
                    // A failure in one round must never stop the watchdog.
                    let round = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        if last_scan.elapsed() > Duration::from_secs(30) {
                            ids = super::list().map(|l| l.into_iter().map(|d| d.id).collect()).unwrap_or_default();
                            last_scan = Instant::now();
                        }
                        for id in &ids {
                            if let Ok(current) = super::current(id) {
                                watchdog.tick(&app, id, current);
                            }
                        }
                    }));
                    if round.is_err() {
                        log::error!("display watchdog round failed");
                        std::thread::sleep(Duration::from_secs(5));
                    }
                    std::thread::sleep(Duration::from_secs(1));
                }
            })
            .expect("display watchdog thread");
    }

    fn tick(&self, app: &AppHandle, id: &str, current: (DisplayMode, Option<HdrState>)) {
        let state = app.state::<AppState>();
        let playing = state.is_playing();
        let mut new_event: Option<DisplayEvent> = None;
        let mut restore: Option<(LockConfig, bool, bool)> = None;
        {
            let mut inner = self.inner.lock();
            let previous = inner.last.insert(id.to_string(), current.clone());
            if let Some((prev_mode, prev_hdr)) = previous {
                let mode_changed = !prev_mode.same_signal(&current.0) || prev_mode.width != current.0.width;
                let hdr_changed = prev_hdr.as_ref().map(|h| h.enabled) != current.1.as_ref().map(|h| h.enabled);
                if mode_changed || hdr_changed {
                    let recent = inner.ours_until.map(|t| Instant::now() < t).unwrap_or(false);
                    let ours = recent
                        && inner.ours_target.as_ref().is_some_and(|(mode, hdr)| {
                            mode.same_signal(&current.0)
                                && mode.width == current.0.width
                                && hdr.is_none_or(|h| current.1.as_ref().map(|c| c.enabled) == Some(h))
                        });
                    let event = DisplayEvent {
                        at: now_ms(),
                        display_id: id.to_string(),
                        from: prev_mode.label(),
                        to: current.0.label(),
                        hdr_from: prev_hdr.map(|h| h.enabled),
                        hdr_to: current.1.as_ref().map(|h| h.enabled),
                        during_playback: playing,
                        provider: state.active_provider(),
                        cause: if ours { "quickwatch".into() } else { "external".into() },
                    };
                    inner.events.push_back(event.clone());
                    while inner.events.len() > MAX_EVENTS {
                        inner.events.pop_front();
                    }
                    new_event = Some(event);
                }
            }
            if let Some(lock) = inner.lock.clone() {
                if lock.display_id == id && !inner.gave_up {
                    let ours = inner.ours_until.map(|t| Instant::now() < t).unwrap_or(false);
                    let mode_off = !lock.mode.same_signal(&current.0);
                    let hdr_off = match (lock.hdr, &current.1) {
                        (Some(wanted), Some(h)) => h.supported && h.enabled != wanted,
                        _ => false,
                    };
                    let allowed = match lock.restore {
                        RestorePolicy::Never => false,
                        RestorePolicy::WhenStopped => !playing,
                        RestorePolicy::Immediately => true,
                    };
                    if (mode_off || hdr_off) && allowed && !ours {
                        while inner.restores.front().map(|t| t.elapsed() > RESTORE_WINDOW).unwrap_or(false) {
                            inner.restores.pop_front();
                        }
                        if inner.restores.len() >= MAX_RESTORES {
                            inner.gave_up = true;
                            let event = DisplayEvent {
                                at: now_ms(),
                                display_id: id.to_string(),
                                from: current.0.label(),
                                to: lock.mode.label(),
                                hdr_from: None,
                                hdr_to: None,
                                during_playback: playing,
                                provider: state.active_provider(),
                                cause: "gaveUp".into(),
                            };
                            inner.events.push_back(event.clone());
                            new_event = Some(event);
                        } else {
                            inner.restores.push_back(Instant::now());
                            inner.ours_until = Some(Instant::now() + Duration::from_secs(6));
                            inner.ours_target = Some((lock.mode.clone(), lock.hdr));
                            restore = Some((lock, mode_off, hdr_off));
                        }
                    }
                }
            }
        }
        if let Some((lock, mode_off, hdr_off)) = restore {
            if mode_off {
                if let Err(error) = super::apply(&lock.display_id, &lock.mode, lock.scope) {
                    log::warn!("could not restore the display mode: {error}");
                }
            }
            if hdr_off {
                if let Some(wanted) = lock.hdr {
                    let _ = super::set_hdr(&lock.display_id, wanted);
                }
            }
        }
        if let Some(event) = new_event {
            let _ = app.emit("display-event", &event);
            let events = self.events();
            if let Some(store) = app.try_state::<crate::store::Store>() {
                let _ = store.save("display-log", &serde_json::to_value(events).unwrap_or_default());
            }
        }
    }
}
