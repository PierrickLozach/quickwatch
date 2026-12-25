//! Automatic updates.
//!
//! Checks GitHub Releases at launch and every 6 hours. Updates are signed
//! (minisign key in tauri.conf.json); an update whose signature does not match
//! is rejected by the updater plugin.
//!
//! Installing never interrupts a video:
//! - macOS: the new app bundle is installed in place as soon as it is
//!   downloaded; it starts the next time Quickwatch opens (or now, from the
//!   banner).
//! - Windows: the installer must close the app, so it runs when Quickwatch
//!   quits, or after 20 minutes without playback while the window is in the
//!   background.

use std::sync::Arc;
use std::time::Duration;
#[cfg(windows)]
use std::time::Instant;

use parking_lot::Mutex;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::UpdaterExt;

use crate::browser::UI_WEBVIEW;
use crate::state::AppState;

const CHECK_EVERY: Duration = Duration::from_secs(6 * 3600);
#[cfg(windows)]
const IDLE_BEFORE_INSTALL: Duration = Duration::from_secs(20 * 60);

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStatus {
    pub current: String,
    pub available: Option<String>,
    pub notes: Option<String>,
    /// "idle", "checking", "downloading", "ready", "installed", "error", "upToDate"
    pub phase: String,
    pub error: Option<String>,
    pub last_check: Option<u64>,
}

#[derive(Default)]
pub struct Updates {
    status: Mutex<UpdateStatus>,
    #[cfg_attr(not(windows), allow(dead_code))]
    pending: Mutex<Option<(tauri_plugin_updater::Update, Vec<u8>)>>,
    checking: Mutex<bool>,
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

impl Updates {
    pub fn status(&self) -> UpdateStatus {
        self.status.lock().clone()
    }

    fn set(&self, app: &AppHandle, f: impl FnOnce(&mut UpdateStatus)) {
        let snapshot = {
            let mut status = self.status.lock();
            f(&mut status);
            status.clone()
        };
        let _ = app.emit_to(UI_WEBVIEW, "update-status", snapshot);
    }

    pub fn spawn(self: &Arc<Self>, app: AppHandle) {
        self.set(&app, |s| {
            s.current = app.package_info().version.to_string();
            s.phase = "idle".into();
        });
        let updates = self.clone();
        let checker_app = app.clone();
        tauri::async_runtime::spawn(async move {
            let app = checker_app;
            tokio::time::sleep(Duration::from_secs(15)).await;
            loop {
                let auto = app.state::<AppState>().settings.lock().auto_update;
                if auto {
                    updates.check(&app, true).await;
                }
                tokio::time::sleep(CHECK_EVERY).await;
            }
        });
        #[cfg(windows)]
        {
            let updates = self.clone();
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let mut idle_since = Instant::now();
                loop {
                    tokio::time::sleep(Duration::from_secs(30)).await;
                    let state = app.state::<AppState>();
                    if state.is_playing() {
                        idle_since = Instant::now();
                        continue;
                    }
                    let focused = app
                        .get_window(crate::browser::MAIN_WINDOW)
                        .and_then(|w| w.is_focused().ok())
                        .unwrap_or(false);
                    if focused {
                        idle_since = Instant::now();
                        continue;
                    }
                    if idle_since.elapsed() >= IDLE_BEFORE_INSTALL && updates.pending.lock().is_some() {
                        updates.install_pending(&app);
                    }
                }
            });
        }
    }

    /// Check, download and (macOS) install. `background` hides "up to date".
    pub async fn check(&self, app: &AppHandle, background: bool) {
        {
            let mut checking = self.checking.lock();
            if *checking {
                return;
            }
            *checking = true;
        }
        self.set(app, |s| {
            s.phase = "checking".into();
            s.error = None;
        });
        let result = self.check_inner(app).await;
        *self.checking.lock() = false;
        match result {
            Ok(Some(())) => {}
            Ok(None) => self.set(app, |s| {
                s.phase = if background { "idle".into() } else { "upToDate".into() };
                s.last_check = Some(now_ms());
            }),
            Err(error) => {
                log::warn!("update check failed: {error}");
                self.set(app, |s| {
                    s.phase = "error".into();
                    s.error = Some(error);
                    s.last_check = Some(now_ms());
                });
            }
        }
    }

    async fn check_inner(&self, app: &AppHandle) -> Result<Option<()>, String> {
        let updater = app.updater().map_err(|e| e.to_string())?;
        let Some(update) = updater.check().await.map_err(|e| e.to_string())? else {
            return Ok(None);
        };
        let version = update.version.clone();
        let notes = update.body.clone();
        self.set(app, |s| {
            s.phase = "downloading".into();
            s.available = Some(version.clone());
            s.notes = notes.clone();
            s.last_check = Some(now_ms());
        });
        let bytes = update.download(|_, _| {}, || {}).await.map_err(|e| e.to_string())?;

        #[cfg(not(windows))]
        {
            // Replacing the bundle is safe while the app runs; the new version
            // starts at the next launch.
            update.install(bytes).map_err(|e| e.to_string())?;
            self.set(app, |s| s.phase = "installed".into());
        }
        #[cfg(windows)]
        {
            *self.pending.lock() = Some((update, bytes));
            self.set(app, |s| s.phase = "ready".into());
        }
        Ok(Some(()))
    }

    /// Windows: run the downloaded installer (it closes and reopens the app).
    pub fn install_pending(&self, app: &AppHandle) {
        let pending = self.pending.lock().take();
        if let Some((update, bytes)) = pending {
            app.state::<Arc<crate::browser::Browser>>().hide(app, true);
            app.state::<crate::display::watchdog::Watchdog>().release();
            if let Err(error) = update.install(bytes) {
                log::warn!("update install failed: {error}");
                self.set(app, |s| {
                    s.phase = "error".into();
                    s.error = Some(error.to_string());
                });
            }
        }
    }

    pub fn has_pending(&self) -> bool {
        self.pending.lock().is_some()
    }
}
