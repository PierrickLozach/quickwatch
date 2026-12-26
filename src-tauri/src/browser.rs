//! Streaming service webviews.
//!
//! Each service gets its own native webview (WKWebView on macOS, WebView2 on
//! Windows), laid over the content area of the main window. Webviews stay
//! alive when you switch services so sign-ins and pages are instant, and
//! playback is paused when a service is hidden.
//!
//! Services never talk to the app: a poller reads `window.__QW.poll()` once a
//! second and forwards the snapshot to the UI.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tauri::webview::{NewWindowResponse, PageLoadEvent};
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Rect, WebviewUrl};

use crate::state::AppState;

pub const MAIN_WINDOW: &str = "main";
pub const UI_WEBVIEW: &str = "ui";
const MAX_LIVE_VIEWS: usize = 5;

const PLAYER_JS: &str = include_str!("../scripts/player.js");
const FORMATS_JS: &str = include_str!("../scripts/formats.js");
const CW_OBSERVER_JS: &str = include_str!("../scripts/cw/ContinueWatchingObserver.js");
const CW_NETFLIX_JS: &str = include_str!("../scripts/cw/Netflix.js");
const CW_PRIME_JS: &str = include_str!("../scripts/cw/PrimeVideo.js");
const CW_DISNEY_JS: &str = include_str!("../scripts/cw/DisneyPlus.js");
const CW_APPLE_JS: &str = include_str!("../scripts/cw/AppleTV.js");
const CW_HBO_JS: &str = include_str!("../scripts/cw/HBOMax.js");

/// What the UI tells us about a service (from the shared catalogue or a
/// custom site the user added).
#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ProviderSpec {
    pub id: String,
    pub name: String,
    pub home_url: String,
    pub hosts: Vec<String>,
    /// Wianu Continue Watching reader to install ("netflix", "primeVideo", ...).
    #[serde(default)]
    pub cw: Option<String>,
}

impl ProviderSpec {
    fn validate(&self) -> Result<(), String> {
        let id_ok = !self.id.is_empty()
            && self.id.len() <= 40
            && self.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        if !id_ok {
            return Err("invalid provider id".into());
        }
        let home = url::Url::parse(&self.home_url).map_err(|_| "invalid home URL")?;
        if home.scheme() != "https" {
            return Err("the home URL must use https".into());
        }
        if self.hosts.is_empty() || self.hosts.len() > 20 {
            return Err("a provider needs 1 to 20 hosts".into());
        }
        for host in &self.hosts {
            let ok = host.len() <= 100
                && host.contains('.')
                && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
            if !ok {
                return Err(format!("invalid host {host}"));
            }
        }
        Ok(())
    }

    pub fn label(&self) -> String {
        format!("p-{}", self.id)
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Default)]
pub struct Bounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// Height of the UI viewport (window.innerHeight), used on macOS to find
    /// where the content area starts.
    #[serde(default, rename = "viewportHeight")]
    pub viewport_height: f64,
}

struct View {
    spec: ProviderSpec,
    last_used: Instant,
}

#[derive(Default)]
pub struct Browser {
    views: Mutex<HashMap<String, View>>,
    active: Mutex<Option<String>>,
    bounds: Mutex<Bounds>,
    visible: AtomicBool,
    cinema: AtomicBool,
    /// Cinema was entered because the page went fullscreen (so it ends when
    /// the page leaves fullscreen).
    cinema_auto: AtomicBool,
    popup_counter: AtomicU32,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct SnapshotEvent {
    provider: String,
    snapshot: serde_json::Value,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct PageEvent {
    provider: String,
    url: String,
    loading: bool,
}

/// `eval_with_callback` hands back JSON; WebView2 wraps string results in an
/// extra layer of quotes, WKWebView may not. Accept both.
pub fn parse_eval_result(raw: &str) -> Option<serde_json::Value> {
    let value: serde_json::Value = serde_json::from_str(raw).ok()?;
    match value {
        serde_json::Value::String(inner) => serde_json::from_str(&inner).ok().or(Some(serde_json::Value::String(inner))),
        serde_json::Value::Null => None,
        other => Some(other),
    }
}

pub fn safari_user_agent() -> String {
    #[cfg(target_os = "macos")]
    {
        let version = std::fs::read_to_string("/Applications/Safari.app/Contents/version.plist")
            .ok()
            .or_else(|| std::fs::read_to_string("/Applications/Safari.app/Contents/Info.plist").ok())
            .and_then(|plist| {
                let key = plist.find("CFBundleShortVersionString")?;
                let rest = &plist[key..];
                let start = rest.find("<string>")? + 8;
                let end = rest[start..].find("</string>")? + start;
                Some(rest[start..end].trim().to_string())
            })
            .filter(|v| v.chars().all(|c| c.is_ascii_digit() || c == '.') && !v.is_empty())
            .unwrap_or_else(|| "26.0".into());
        format!(
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/{version} Safari/605.1.15"
        )
    }
    #[cfg(not(target_os = "macos"))]
    {
        String::new()
    }
}

fn player_script(spec: &ProviderSpec, formats: &crate::state::FormatRules, keep_playing: bool) -> String {
    let config = serde_json::json!({
        "providerId": spec.id,
        "hosts": spec.hosts,
        "formats": formats,
        "keepPlaying": keep_playing,
    });
    format!("{FORMATS_JS}\n{}", PLAYER_JS.replacen("/*QW_CONFIG*/ null", &config.to_string(), 1))
}

fn cw_script(spec: &ProviderSpec) -> Option<String> {
    let (reader, name, hosts): (&str, &str, Vec<&str>) = match spec.cw.as_deref()? {
        "netflix" => (CW_NETFLIX_JS, "Netflix", vec!["netflix.com"]),
        "primeVideo" => (CW_PRIME_JS, "Prime Video", vec!["primevideo.com", "amazon.com", "amazon.fr", "amazon.de", "amazon.co.uk"]),
        "disneyPlus" => (CW_DISNEY_JS, "Disney+", vec!["disneyplus.com"]),
        "appleTV" => (CW_APPLE_JS, "Apple TV", vec!["tv.apple.com"]),
        "hboMax" => return Some(CW_HBO_JS.to_string()),
        _ => return None,
    };
    let config = serde_json::json!({ "id": spec.cw, "name": name, "hosts": hosts });
    Some(format!(
        "(() => {{\n{CW_OBSERVER_JS}\n{reader}\nobserveContinueWatching({config}, createContinueWatchingReader);\n}})();"
    ))
}

/// On macOS, child webviews are placed relative to the whole window (title
/// bar included) while the UI measures from the visible content area. The
/// difference between the window height and the UI viewport height is the
/// title bar (0 in full screen).
fn title_bar_height(app: &AppHandle, viewport_height: f64) -> f64 {
    #[cfg(target_os = "macos")]
    {
        if viewport_height <= 0.0 {
            return 0.0;
        }
        if let Some(window) = app.get_window(MAIN_WINDOW) {
            if let (Ok(inner), Ok(scale)) = (window.inner_size(), window.scale_factor()) {
                let diff = inner.height as f64 / scale - viewport_height;
                if diff > 0.5 && diff < 120.0 {
                    return diff.round();
                }
            }
        }
        0.0
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, viewport_height);
        0.0
    }
}

/// Stable 16-byte data store id for a proxied service.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn profile_id(service: &str) -> [u8; 16] {
    let mut out = [0u8; 16];
    let mut h: u64 = 0xcbf29ce484222325;
    for (i, b) in format!("quickwatch-proxy-{service}").bytes().enumerate() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
        out[i % 16] ^= (h >> 24) as u8;
    }
    out[..8].copy_from_slice(&h.to_le_bytes());
    out
}

/// Edge (WebView2) options. Every page sharing a data folder must be
/// created with exactly the same options, or WebView2 refuses to create it,
/// so the interface and the services all use this one string.
/// QW_WEBVIEW2_EXTRA adds options for testing (e.g. a debugging port).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn webview2_args() -> String {
    let mut args = String::from("--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --autoplay-policy=no-user-gesture-required");
    if let Ok(extra) = std::env::var("QW_WEBVIEW2_EXTRA") {
        if !extra.trim().is_empty() {
            args.push(' ');
            args.push_str(extra.trim());
        }
    }
    args
}

fn allowed_navigation(url: &url::Url) -> bool {
    matches!(url.scheme(), "https" | "http" | "about" | "blob" | "data")
}

impl Browser {
    pub fn active(&self) -> Option<String> {
        self.active.lock().clone()
    }

    fn rect(&self, app: &AppHandle) -> Rect {
        if self.cinema.load(Ordering::SeqCst) {
            if let Some(window) = app.get_window(MAIN_WINDOW) {
                let scale = window.scale_factor().unwrap_or(1.0);
                if let Ok(size) = window.inner_size() {
                    let size = size.to_logical::<f64>(scale);
                    return Rect {
                        position: LogicalPosition::new(0.0, 0.0).into(),
                        size: LogicalSize::new(size.width, size.height).into(),
                    };
                }
            }
        }
        let b = *self.bounds.lock();
        let top = title_bar_height(app, b.viewport_height);
        Rect {
            position: LogicalPosition::new(b.x, b.y + top).into(),
            size: LogicalSize::new(b.width.max(1.0), b.height.max(1.0)).into(),
        }
    }

    fn create(&self, app: &AppHandle, spec: &ProviderSpec, url: &url::Url) -> Result<(), String> {
        let window = app.get_window(MAIN_WINDOW).ok_or("main window missing")?;
        let settings = app.state::<AppState>().settings.lock().clone();
        let label = spec.label();
        let provider_id = spec.id.clone();
        let page_app = app.clone();
        let popup_app = app.clone();
        let user_agent = if settings.user_agent.trim().is_empty() { safari_user_agent() } else { settings.user_agent.clone() };
        let popup_ua = user_agent.clone();
        let counter = self.popup_counter.fetch_add(1, Ordering::SeqCst);

        let block_ads = settings.block_ads && !settings.block_ads_except.iter().any(|id| id == &spec.id);
        // With the ad blocker, start blank so the rules are in place before
        // the service's first page loads.
        let first_url = if block_ads { url::Url::parse("about:blank").expect("about:blank") } else { url.clone() };
        let mut builder = tauri::webview::WebviewBuilder::new(&label, WebviewUrl::External(first_url))
            .initialization_script_for_all_frames(player_script(spec, &settings.effective_formats(), settings.keep_playing))
            .on_navigation(allowed_navigation)
            .on_page_load(move |_webview, payload| {
                if payload.url().scheme() == "about" {
                    return;
                }
                if matches!(payload.event(), PageLoadEvent::Finished) {
                    log::info!("page loaded: {}", payload.url().host_str().unwrap_or(""));
                }
                let event = PageEvent {
                    provider: provider_id.clone(),
                    url: payload.url().to_string(),
                    loading: matches!(payload.event(), PageLoadEvent::Started),
                };
                let _ = page_app.emit_to(UI_WEBVIEW, "provider-page", event);
            })
            .on_new_window(move |url, features| {
                // Sign-in pop-ups (Apple, Google, Canal+ account...) need a real
                // window linked to their opener.
                if !allowed_navigation(&url) {
                    return NewWindowResponse::Deny;
                }
                let label = format!("popup-{counter}-{}", popup_app.webview_windows().len());
                let mut builder = tauri::WebviewWindowBuilder::new(&popup_app, label, WebviewUrl::External("about:blank".parse().unwrap()))
                    .window_features(features)
                    .title("Quickwatch")
                    .inner_size(520.0, 720.0)
                    .on_document_title_changed(|window, title| {
                        let _ = window.set_title(&title);
                    });
                if !popup_ua.is_empty() {
                    builder = builder.user_agent(&popup_ua);
                }
                match builder.build() {
                    Ok(window) => NewWindowResponse::Create { window },
                    Err(_) => NewWindowResponse::Deny,
                }
            })
            .on_download(|_, _| false);
        if let Some(script) = cw_script(spec) {
            builder = builder.initialization_script(script);
        }
        if !user_agent.is_empty() {
            builder = builder.user_agent(&user_agent);
        }
        #[cfg(windows)]
        {
            builder = builder.additional_browser_args(&webview2_args());
        }
        if settings.keep_playing {
            // Keep timers, players and ads running when the window is in the
            // background (macOS 14+; WebView2 does not throttle media).
            builder = builder.background_throttling(tauri::utils::config::BackgroundThrottlingPolicy::Disabled);
        }
        #[cfg(target_os = "macos")]
        crate::webcrypto_key::ensure_installed();
        if let Some(proxy) = settings.proxy_for(&spec.id) {
            // A proxy applies to a whole data store (macOS) or browser
            // process (Windows), so a proxied service gets its own: it
            // needs one new sign-in, and the other services stay direct.
            builder = builder.proxy_url(proxy);
            #[cfg(target_os = "macos")]
            {
                builder = builder.profile_identifier(profile_id(&spec.id));
            }
            #[cfg(windows)]
            {
                if let Ok(dir) = app.path().app_local_data_dir() {
                    builder = builder.data_directory(dir.join("proxied").join(&spec.id));
                }
            }
        }
        let rect = self.rect(app);
        log::info!("creating the page of {} (ad blocker {block_ads}, proxy {})", spec.id, settings.proxy_for(&spec.id).is_some());
        let webview = window.add_child(builder, rect.position, rect.size).map_err(|e| e.to_string())?;
        if block_ads {
            crate::adblock::attach(app, &webview, spec.hosts.clone());
            webview.navigate(url.clone()).map_err(|e| e.to_string())?;
        }
        self.views.lock().insert(label, View { spec: spec.clone(), last_used: Instant::now() });
        Ok(())
    }

    fn evict_old_views(&self, app: &AppHandle, keep: &str) {
        let victims: Vec<String> = {
            let views = self.views.lock();
            if views.len() <= MAX_LIVE_VIEWS {
                return;
            }
            let mut entries: Vec<(&String, &View)> = views.iter().filter(|(label, _)| label.as_str() != keep).collect();
            entries.sort_by_key(|(_, view)| view.last_used);
            entries.iter().take(views.len() - MAX_LIVE_VIEWS).map(|(label, _)| (*label).clone()).collect()
        };
        for label in victims {
            self.close_label(app, &label);
        }
    }

    fn close_label(&self, app: &AppHandle, label: &str) {
        if let Some(webview) = app.get_webview(label) {
            let _ = webview.close();
        }
        self.views.lock().remove(label);
        app.state::<AppState>().set_view_playing(label, false);
    }

    pub fn open(&self, app: &AppHandle, spec: ProviderSpec, target: Option<String>) -> Result<(), String> {
        spec.validate()?;
        let label = spec.label();
        let url = match target {
            Some(t) => {
                let parsed = url::Url::parse(&t).map_err(|_| "invalid URL")?;
                if parsed.scheme() != "https" {
                    return Err("only https pages can be opened".into());
                }
                Some(parsed)
            }
            None => None,
        };
        let exists = app.get_webview(&label).is_some();
        if !exists {
            let start = url.clone().unwrap_or(url::Url::parse(&spec.home_url).map_err(|e| e.to_string())?);
            self.create(app, &spec, &start)?;
        } else if let Some(url) = url {
            let webview = app.get_webview(&label).ok_or("webview missing")?;
            webview.navigate(url).map_err(|e| e.to_string())?;
        }
        // Hide and pause the other services.
        let previous = self.active.lock().replace(spec.id.clone());
        if let Some(previous) = previous.filter(|p| p != &spec.id) {
            if let Some(webview) = app.get_webview(&format!("p-{previous}")) {
                let _ = webview.eval("window.__QW && window.__QW.pauseAll()");
                let _ = webview.hide();
            }
        }
        if let Some(view) = self.views.lock().get_mut(&label) {
            view.last_used = Instant::now();
            view.spec = spec.clone();
        }
        let webview = app.get_webview(&label).ok_or("webview missing")?;
        let _ = webview.set_bounds(self.rect(app));
        let _ = webview.show();
        let _ = webview.set_focus();
        self.visible.store(true, Ordering::SeqCst);
        app.state::<AppState>().set_active_provider(Some(spec.id.clone()));
        self.evict_old_views(app, &label);
        Ok(())
    }

    /// Leave the service view (back to the app's own pages).
    pub fn hide(&self, app: &AppHandle, pause: bool) {
        let active = self.active.lock().clone();
        if let Some(id) = active {
            if let Some(webview) = app.get_webview(&format!("p-{id}")) {
                if pause {
                    let _ = webview.eval("window.__QW && window.__QW.pauseAll()");
                }
                let _ = webview.hide();
            }
        }
        if pause {
            *self.active.lock() = None;
            app.state::<AppState>().set_active_provider(None);
        }
        self.visible.store(false, Ordering::SeqCst);
        if self.cinema.load(Ordering::SeqCst) {
            self.set_cinema(app, false);
        }
    }

    /// Show the active service again after an overlay closed.
    pub fn reveal(&self, app: &AppHandle) {
        if let Some(id) = self.active() {
            if let Some(webview) = app.get_webview(&format!("p-{id}")) {
                let _ = webview.set_bounds(self.rect(app));
                let _ = webview.show();
                self.visible.store(true, Ordering::SeqCst);
            }
        }
    }

    pub fn set_bounds(&self, app: &AppHandle, bounds: Bounds) {
        if std::env::var_os("QW_DEBUG").is_some() {
            eprintln!("[qw] bounds {bounds:?}");
        }
        *self.bounds.lock() = bounds;
        if let Some(id) = self.active() {
            if let Some(webview) = app.get_webview(&format!("p-{id}")) {
                let _ = webview.set_bounds(self.rect(app));
            }
        }
    }

    pub fn navigate(&self, app: &AppHandle, provider: &str, action: &str) -> Result<(), String> {
        let label = format!("p-{provider}");
        let webview = app.get_webview(&label).ok_or("service is not open")?;
        match action {
            "back" => webview.eval("history.back()").map_err(|e| e.to_string()),
            "forward" => webview.eval("history.forward()").map_err(|e| e.to_string()),
            "reload" => webview.reload().map_err(|e| e.to_string()),
            "home" => {
                let home = self.views.lock().get(&label).map(|v| v.spec.home_url.clone()).ok_or("unknown service")?;
                webview.navigate(url::Url::parse(&home).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
            }
            _ => Err(format!("unknown action {action}")),
        }
    }

    pub fn seek(&self, app: &AppHandle, provider: &str, seconds: f64) -> Result<(), String> {
        if !seconds.is_finite() || seconds < 0.0 || seconds > 86_400.0 {
            return Err("invalid position".into());
        }
        let webview = app.get_webview(&format!("p-{provider}")).ok_or("service is not open")?;
        webview.eval(format!("window.__QW && window.__QW.seek({seconds:.1})")).map_err(|e| e.to_string())
    }

    /// Run the playback check in an open service page (DRM, HDR, codecs).
    pub async fn probe(&self, app: &AppHandle, provider: Option<String>) -> Result<serde_json::Value, String> {
        let label = match provider {
            Some(id) => format!("p-{id}"),
            None => self
                .active()
                .map(|id| format!("p-{id}"))
                .or_else(|| self.views.lock().keys().next().cloned())
                .ok_or("noService")?,
        };
        let webview = app.get_webview(&label).ok_or("noService")?;
        webview.eval("window.__QW && window.__QW.probe()").map_err(|e| e.to_string())?;
        for _ in 0..40 {
            tokio::time::sleep(Duration::from_millis(250)).await;
            let (tx, rx) = tokio::sync::oneshot::channel::<String>();
            let tx = Mutex::new(Some(tx));
            webview
                .eval_with_callback("window.__QW ? window.__QW.probeResult() : null", move |raw| {
                    if let Some(tx) = tx.lock().take() {
                        let _ = tx.send(raw);
                    }
                })
                .map_err(|e| e.to_string())?;
            if let Ok(Ok(raw)) = tokio::time::timeout(Duration::from_secs(3), rx).await {
                if let Some(value) = parse_eval_result(&raw) {
                    let provider = label.trim_start_matches("p-").to_string();
                    return Ok(serde_json::json!({ "provider": provider, "result": value }));
                }
            }
        }
        Err("timeout".into())
    }

    pub fn close(&self, app: &AppHandle, provider: &str) {
        let label = format!("p-{provider}");
        if self.active().as_deref() == Some(provider) {
            self.hide(app, true);
        }
        self.close_label(app, &label);
    }

    /// Close every service view (after changing playback settings, so new
    /// scripts are injected). Sign-ins are kept: they live in the cookie store.
    pub fn close_all(&self, app: &AppHandle) {
        let labels: Vec<String> = self.views.lock().keys().cloned().collect();
        self.hide(app, true);
        for label in labels {
            self.close_label(app, &label);
        }
    }

    pub fn is_cinema(&self) -> bool {
        self.cinema.load(Ordering::SeqCst)
    }

    /// Cinema mode: borderless fullscreen window (never exclusive fullscreen,
    /// so Windows never switches the display mode), service view fills it.
    pub fn set_cinema(&self, app: &AppHandle, on: bool) {
        if !on {
            self.cinema_auto.store(false, Ordering::SeqCst);
        }
        let was = self.cinema.swap(on, Ordering::SeqCst);
        if was == on {
            return;
        }
        if let Some(window) = app.get_window(MAIN_WINDOW) {
            #[cfg(target_os = "macos")]
            let _ = window.set_simple_fullscreen(on);
            #[cfg(not(target_os = "macos"))]
            let _ = window.set_fullscreen(on);
        }
        let app2 = app.clone();
        let this_bounds = self.rect(app);
        let active = self.active();
        // The window size settles a moment after the fullscreen switch.
        tauri::async_runtime::spawn(async move {
            for delay in [0u64, 150, 400] {
                tokio::time::sleep(Duration::from_millis(delay)).await;
                let browser = app2.state::<Arc<Browser>>();
                if let Some(id) = &active {
                    if let Some(webview) = app2.get_webview(&format!("p-{id}")) {
                        let _ = webview.set_bounds(browser.rect(&app2));
                    }
                }
            }
            let _ = this_bounds;
            let _ = app2.emit_to(UI_WEBVIEW, "cinema", on);
        });
        if !on {
            if let Some(id) = self.active() {
                if let Some(webview) = app.get_webview(&format!("p-{id}")) {
                    let _ = webview.eval("window.__QW && window.__QW.exitFullscreen()");
                }
            }
        }
    }

    /// Poll every open service once a second; poll the visible one for
    /// fullscreen changes four times a second.
    pub fn spawn_poller(self: &Arc<Self>, app: AppHandle) {
        let browser = self.clone();
        tauri::async_runtime::spawn(async move {
            let mut tick: u32 = 0;
            loop {
                tokio::time::sleep(Duration::from_millis(250)).await;
                tick = tick.wrapping_add(1);
                if tick % 4 == 0 {
                    let labels: Vec<(String, String)> =
                        browser.views.lock().iter().map(|(label, view)| (label.clone(), view.spec.id.clone())).collect();
                    for (label, provider) in labels {
                        let Some(webview) = app.get_webview(&label) else { continue };
                        let app2 = app.clone();
                        let label2 = label.clone();
                        let _ = webview.eval_with_callback("window.__QW ? window.__QW.poll() : null", move |raw| {
                            let Some(snapshot) = parse_eval_result(&raw) else { return };
                            let playing = snapshot
                                .get("video")
                                .map(|v| {
                                    v.get("paused").and_then(|p| p.as_bool()) == Some(false)
                                        && v.get("ended").and_then(|p| p.as_bool()) != Some(true)
                                })
                                .unwrap_or(false);
                            if std::env::var_os("QW_DEBUG").is_some() && (snapshot.get("video").map(|v| !v.is_null()).unwrap_or(false)
                                    || snapshot.get("mediaLog").and_then(|m| m.as_array()).map(|m| !m.is_empty()).unwrap_or(false))
                            {
                                eprintln!("[qw] snapshot {}", snapshot.to_string().chars().take(2500).collect::<String>());
                            }
                            app2.state::<AppState>().set_view_playing(&label2, playing);
                            let _ = app2.emit_to(UI_WEBVIEW, "player-snapshot", SnapshotEvent { provider: provider.clone(), snapshot });
                        });
                    }
                }
                if !browser.visible.load(Ordering::SeqCst) {
                    continue;
                }
                let Some(active) = browser.active() else { continue };
                let Some(webview) = app.get_webview(&format!("p-{active}")) else { continue };
                let app2 = app.clone();
                let _ = webview.eval_with_callback("window.__QW ? window.__QW.fs() : false", move |raw| {
                    let fullscreen = matches!(parse_eval_result(&raw), Some(serde_json::Value::Bool(true)));
                    let browser = app2.state::<Arc<Browser>>();
                    if !browser.visible.load(Ordering::SeqCst) {
                        return;
                    }
                    if fullscreen && !browser.is_cinema() {
                        browser.cinema_auto.store(true, Ordering::SeqCst);
                        browser.set_cinema(&app2, true);
                    } else if !fullscreen && browser.is_cinema() && browser.cinema_auto.load(Ordering::SeqCst) {
                        browser.set_cinema(&app2, false);
                    }
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eval_results_are_unwrapped() {
        assert_eq!(parse_eval_result("true"), Some(serde_json::Value::Bool(true)));
        assert_eq!(parse_eval_result("null"), None);
        let wrapped = serde_json::to_string(&"{\"v\":1}").unwrap();
        assert_eq!(parse_eval_result(&wrapped), Some(serde_json::json!({"v": 1})));
        assert_eq!(parse_eval_result("{\"v\":1}"), Some(serde_json::json!({"v": 1})));
        assert_eq!(parse_eval_result("not json"), None);
    }

    #[test]
    fn provider_specs_are_validated() {
        let mut spec = ProviderSpec {
            id: "canalplus".into(),
            name: "Canal+".into(),
            home_url: "https://www.canalplus.com/".into(),
            hosts: vec!["canalplus.com".into()],
            cw: None,
        };
        assert!(spec.validate().is_ok());
        spec.home_url = "http://www.canalplus.com/".into();
        assert!(spec.validate().is_err());
        spec.home_url = "https://www.canalplus.com/".into();
        spec.id = "../evil".into();
        assert!(spec.validate().is_err());
        spec.id = "canalplus".into();
        spec.hosts = vec!["canal plus.com".into()];
        assert!(spec.validate().is_err());
    }

    #[test]
    fn config_is_injected_once() {
        let spec = ProviderSpec {
            id: "netflix".into(),
            name: "Netflix".into(),
            home_url: "https://www.netflix.com/browse".into(),
            hosts: vec!["netflix.com".into()],
            cw: Some("netflix".into()),
        };
        let mut formats = crate::state::FormatRules::default();
        formats.video.range = "sdr".into();
        let script = player_script(&spec, &formats, true);
        assert!(script.contains("\"range\":\"sdr\""));
        assert!(script.contains("__qwFormatRules"));
        assert!(!script.contains("QW_CONFIG"));
        assert!(script.contains("const CFG = {"));
        let cw = cw_script(&spec).unwrap();
        assert!(cw.contains("observeContinueWatching("));
        assert!(cw.contains("__qwHandlers"));
        assert!(!cw.contains("webkit?.messageHandlers"));
    }

    #[test]
    fn navigation_schemes() {
        assert!(allowed_navigation(&url::Url::parse("https://www.canalplus.com/").unwrap()));
        assert!(!allowed_navigation(&url::Url::parse("file:///etc/passwd").unwrap()));
        assert!(!allowed_navigation(&url::Url::parse("javascript:alert(1)").unwrap()));
    }
}
