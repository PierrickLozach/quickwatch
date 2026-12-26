//! Commands the app's own interface can call. Every command checks that the
//! caller is the "ui" webview: streaming service pages can never call them
//! (they also get no capability, see capabilities/ui.json).

use std::sync::Arc;

use serde::Serialize;
use tauri::{AppHandle, Manager, State, Webview};

use crate::browser::{Bounds, Browser, ProviderSpec, UI_WEBVIEW};
use crate::display::watchdog::{DisplayEvent, LockConfig, Watchdog};
use crate::display::{self, DisplayInfo, DisplayMode, Scope, SystemCheck};
use crate::social::Social;
use crate::state::{AppState, NativeSettings};
use crate::store::Store;
use crate::updates::{UpdateStatus, Updates};

type CmdResult<T> = Result<T, String>;

pub(crate) fn ui_only(webview: &Webview) -> CmdResult<()> {
    if webview.label() == UI_WEBVIEW {
        Ok(())
    } else {
        Err("not allowed".into())
    }
}

#[tauri::command]
pub fn store_load(webview: Webview, store: State<'_, Store>, name: String) -> CmdResult<Option<serde_json::Value>> {
    ui_only(&webview)?;
    store.load(&name)
}

#[tauri::command]
pub fn store_save(webview: Webview, store: State<'_, Store>, name: String, value: serde_json::Value) -> CmdResult<()> {
    ui_only(&webview)?;
    store.save(&name, &value)
}

/// Settings the native side needs. `reload_views` closes the open services so
/// they get the new playback options (sign-ins are kept).
/// Async: on Windows, a command that creates or changes a page must not run
/// on the main thread (WebView2 deadlocks), so it runs on a worker thread.
#[tauri::command]
pub async fn native_settings_set(
    webview: Webview,
    app: AppHandle,
    state: State<'_, AppState>,
    browser: State<'_, Arc<Browser>>,
    settings: NativeSettings,
    reload_views: bool,
) -> CmdResult<()> {
    ui_only(&webview)?;
    let changed_playback = {
        let mut current = state.settings.lock();
        let changed = current.effective_formats() != settings.effective_formats()
            || current.user_agent != settings.user_agent
            || current.keep_playing != settings.keep_playing
            || current.block_ads != settings.block_ads
            || current.block_ads_except != settings.block_ads_except
            || current.proxies != settings.proxies;
        *current = settings;
        changed
    };
    if reload_views && changed_playback {
        browser.close_all(&app);
    }
    Ok(())
}

#[tauri::command]
pub async fn browser_open(
    webview: Webview,
    app: AppHandle,
    browser: State<'_, Arc<Browser>>,
    spec: ProviderSpec,
    url: Option<String>,
) -> CmdResult<()> {
    ui_only(&webview)?;
    let id = spec.id.clone();
    log::info!("opening {id}");
    browser.open(&app, spec, url).inspect_err(|e| log::error!("opening {id} failed: {e}"))
}

#[tauri::command]
pub async fn browser_hide(webview: Webview, app: AppHandle, browser: State<'_, Arc<Browser>>, pause: bool) -> CmdResult<()> {
    ui_only(&webview)?;
    browser.hide(&app, pause);
    Ok(())
}

#[tauri::command]
pub async fn browser_reveal(webview: Webview, app: AppHandle, browser: State<'_, Arc<Browser>>) -> CmdResult<()> {
    ui_only(&webview)?;
    browser.reveal(&app);
    Ok(())
}

#[tauri::command]
pub async fn browser_bounds(webview: Webview, app: AppHandle, browser: State<'_, Arc<Browser>>, bounds: Bounds) -> CmdResult<()> {
    ui_only(&webview)?;
    browser.set_bounds(&app, bounds);
    Ok(())
}

#[tauri::command]
pub async fn browser_nav(
    webview: Webview,
    app: AppHandle,
    browser: State<'_, Arc<Browser>>,
    provider: String,
    action: String,
) -> CmdResult<()> {
    ui_only(&webview)?;
    browser.navigate(&app, &provider, &action)
}

#[tauri::command]
pub async fn browser_seek(
    webview: Webview,
    app: AppHandle,
    browser: State<'_, Arc<Browser>>,
    provider: String,
    seconds: f64,
) -> CmdResult<()> {
    ui_only(&webview)?;
    browser.seek(&app, &provider, seconds)
}

#[tauri::command]
pub async fn browser_close(webview: Webview, app: AppHandle, browser: State<'_, Arc<Browser>>, provider: String) -> CmdResult<()> {
    ui_only(&webview)?;
    browser.close(&app, &provider);
    Ok(())
}

#[tauri::command]
pub async fn browser_probe(
    webview: Webview,
    app: AppHandle,
    browser: State<'_, Arc<Browser>>,
    provider: Option<String>,
) -> CmdResult<serde_json::Value> {
    ui_only(&webview)?;
    let browser = browser.inner().clone();
    browser.probe(&app, provider).await
}

#[tauri::command]
pub async fn browser_cinema(webview: Webview, app: AppHandle, browser: State<'_, Arc<Browser>>, on: bool) -> CmdResult<()> {
    ui_only(&webview)?;
    browser.set_cinema(&app, on);
    Ok(())
}

/// Open a page in the system browser, or in Microsoft Edge on Windows (a
/// fallback for services that refuse the embedded player).
#[tauri::command]
pub fn open_external(webview: Webview, url: String, edge: bool) -> CmdResult<()> {
    ui_only(&webview)?;
    let parsed = url::Url::parse(&url).map_err(|_| "invalid URL")?;
    if parsed.scheme() != "https" {
        return Err("only https pages can be opened".into());
    }
    let target = if edge && cfg!(windows) { format!("microsoft-edge:{parsed}") } else { parsed.to_string() };
    tauri_plugin_opener::open_url(target, None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn display_list(webview: Webview) -> CmdResult<Vec<DisplayInfo>> {
    ui_only(&webview)?;
    display::list()
}

#[tauri::command]
pub fn display_apply(
    webview: Webview,
    app: AppHandle,
    watchdog: State<'_, Watchdog>,
    display_id: String,
    mode: DisplayMode,
    scope: Scope,
    force: bool,
) -> CmdResult<DisplayMode> {
    ui_only(&webview)?;
    watchdog.apply_now(&app, &display_id, &mode, scope, force)
}

#[tauri::command]
pub fn display_set_lock(webview: Webview, watchdog: State<'_, Watchdog>, lock: Option<LockConfig>) -> CmdResult<()> {
    ui_only(&webview)?;
    watchdog.set_lock(lock);
    Ok(())
}

#[tauri::command]
pub fn display_set_hdr(webview: Webview, display_id: String, enabled: bool) -> CmdResult<()> {
    ui_only(&webview)?;
    display::set_hdr(&display_id, enabled)
}

#[tauri::command]
pub fn display_events(webview: Webview, watchdog: State<'_, Watchdog>) -> CmdResult<Vec<DisplayEvent>> {
    ui_only(&webview)?;
    Ok(watchdog.events())
}

#[tauri::command]
pub fn display_clear_events(webview: Webview, watchdog: State<'_, Watchdog>, store: State<'_, Store>) -> CmdResult<()> {
    ui_only(&webview)?;
    watchdog.clear_events();
    store.save("display-log", &serde_json::json!([]))
}

#[tauri::command]
pub fn system_checks(webview: Webview) -> CmdResult<Vec<SystemCheck>> {
    ui_only(&webview)?;
    Ok(display::system_checks())
}

#[tauri::command]
pub fn system_fix(webview: Webview, id: String, value: String) -> CmdResult<()> {
    ui_only(&webview)?;
    display::apply_system_fix(&id, &value)
}

#[tauri::command]
pub fn autostart_get(webview: Webview) -> CmdResult<bool> {
    ui_only(&webview)?;
    Ok(display::autostart_enabled())
}

#[tauri::command]
pub fn autostart_set(webview: Webview, enabled: bool) -> CmdResult<()> {
    ui_only(&webview)?;
    display::set_autostart(enabled)
}

#[tauri::command]
pub async fn jw_query(webview: Webview, social: State<'_, Arc<Social>>, body: serde_json::Value) -> CmdResult<serde_json::Value> {
    ui_only(&webview)?;
    social.justwatch(body).await
}

#[tauri::command]
pub async fn lemmy_get(
    webview: Webview,
    social: State<'_, Arc<Social>>,
    instance: String,
    path: String,
    query: Vec<(String, String)>,
) -> CmdResult<serde_json::Value> {
    ui_only(&webview)?;
    social.lemmy(&instance, &path, &query).await
}

#[tauri::command]
pub async fn reddit_read(webview: Webview, app: AppHandle, social: State<'_, Arc<Social>>, url: String) -> CmdResult<serde_json::Value> {
    ui_only(&webview)?;
    social.reddit(&app, &url).await
}

#[tauri::command]
pub fn update_status(webview: Webview, updates: State<'_, Arc<Updates>>) -> CmdResult<UpdateStatus> {
    ui_only(&webview)?;
    Ok(updates.status())
}

#[tauri::command]
pub async fn update_check(webview: Webview, app: AppHandle, updates: State<'_, Arc<Updates>>) -> CmdResult<UpdateStatus> {
    ui_only(&webview)?;
    let updates = updates.inner().clone();
    updates.check(&app, false).await;
    Ok(updates.status())
}

/// Restart into the new version now (refused while a video plays).
#[tauri::command]
pub fn update_restart(webview: Webview, app: AppHandle, state: State<'_, AppState>, updates: State<'_, Arc<Updates>>) -> CmdResult<()> {
    ui_only(&webview)?;
    if state.is_playing() {
        return Err("playbackActive".into());
    }
    if updates.has_pending() {
        updates.install_pending(&app);
        return Ok(());
    }
    app.state::<Watchdog>().release();
    app.restart();
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    version: String,
    platform: &'static str,
    arch: &'static str,
    webview: &'static str,
    /// macOS: the app sits where it cannot replace itself without a password
    /// (an app without an Apple Developer ID in /Applications).
    update_needs_password: bool,
    /// Ad and tracking domains currently blocked.
    adblock_domains: usize,
}

#[tauri::command]
pub fn app_info(webview: Webview, app: AppHandle) -> CmdResult<AppInfo> {
    ui_only(&webview)?;
    Ok(AppInfo {
        version: app.package_info().version.to_string(),
        platform: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        webview: if cfg!(windows) { "WebView2" } else if cfg!(target_os = "macos") { "WKWebView" } else { "WebKitGTK" },
        adblock_domains: app.state::<std::sync::Arc<crate::adblock::AdBlock>>().count(),
        update_needs_password: cfg!(target_os = "macos")
            && std::env::current_exe().map(|p| p.starts_with("/Applications/")).unwrap_or(false),
    })
}

/// Is DisplayLink Manager running (protected video goes black on macOS)?
#[tauri::command]
pub fn displaylink_status(webview: Webview) -> CmdResult<bool> {
    ui_only(&webview)?;
    Ok(crate::displaylink::running())
}

/// Quit or restart DisplayLink Manager (only when the user asks).
#[tauri::command]
pub fn displaylink_set(webview: Webview, running: bool) -> CmdResult<()> {
    ui_only(&webview)?;
    crate::displaylink::set_running(running)
}

#[cfg_attr(not(test), allow(dead_code))]
pub const COMMANDS: &[&str] = &[
    "store_load",
    "store_save",
    "native_settings_set",
    "browser_open",
    "browser_hide",
    "browser_reveal",
    "browser_bounds",
    "browser_nav",
    "browser_seek",
    "browser_close",
    "browser_cinema",
    "browser_probe",
    "open_external",
    "display_list",
    "display_apply",
    "display_set_lock",
    "display_set_hdr",
    "display_events",
    "display_clear_events",
    "system_checks",
    "system_fix",
    "autostart_get",
    "autostart_set",
    "jw_query",
    "lemmy_get",
    "reddit_read",
    "update_status",
    "update_check",
    "update_restart",
    "app_info",
    "displaylink_status",
    "displaylink_set",
    "source_fetch",
    "source_stream_url",
    "smb_connect",
    "smb_list",
    "smb_file_url",
    "smb_disconnect",
    "external_player_name",
    "open_in_external_player",
    "proxy_test",
    "source_probe",
    "ui_log",
    "jellyfin_api",
    "local_play",
    "remote_play",
    "transcode_stop",
    "transcode_available",
];
