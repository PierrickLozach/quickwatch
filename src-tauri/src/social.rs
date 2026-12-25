//! Network helpers for search and recommendations.
//!
//! - JustWatch: one search across every service (with direct links), and
//!   genre/popularity lists for recommendations. No key needed.
//! - Lemmy: public JSON API of federated forums (French: jlai.lu).
//! - Reddit: its JSON API refuses apps, so pages are read in a hidden window
//!   with the platform web engine, like a person browsing.

use std::time::Duration;

use parking_lot::Mutex as SyncMutex;
use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Manager, WebviewUrl};
use tokio::sync::Mutex;

use crate::browser::parse_eval_result;

const JUSTWATCH: &str = "https://apis.justwatch.com/graphql";
const REDDIT_JS: &str = include_str!("../scripts/reddit.js");
const SOCIAL_WINDOW: &str = "social";

/// Lemmy instances the app may read.
pub const LEMMY_INSTANCES: &[&str] = &[
    "jlai.lu",
    "lemmy.world",
    "lemmy.ml",
    "sh.itjust.works",
    "feddit.org",
    "feddit.it",
    "feddit.nl",
    "lemmy.pt",
    "lemmy.eco.br",
    "programming.dev",
    "lemmy.ca",
    "lemmy.zip",
];

pub struct Social {
    http: reqwest::Client,
    reddit_lock: Mutex<()>,
    page_loaded: SyncMutex<Option<tokio::sync::watch::Sender<u64>>>,
}

impl Social {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .user_agent(concat!("Quickwatch/", env!("CARGO_PKG_VERSION"), " (+https://github.com/PierrickLozach/quickwatch)"))
            .timeout(Duration::from_secs(20))
            .build()
            .expect("http client");
        Self { http, reddit_lock: Mutex::new(()), page_loaded: SyncMutex::new(None) }
    }

    pub async fn justwatch(&self, body: serde_json::Value) -> Result<serde_json::Value, String> {
        let query = body.get("query").and_then(|q| q.as_str()).ok_or("missing query")?;
        if query.len() > 20_000 || query.contains("mutation") {
            return Err("query refused".into());
        }
        let response = self
            .http
            .post(JUSTWATCH)
            .header("content-type", "application/json")
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("JustWatch is unreachable: {e}"))?;
        let status = response.status();
        let json: serde_json::Value = response.json().await.map_err(|e| e.to_string())?;
        if !status.is_success() {
            return Err(format!("JustWatch answered {status}"));
        }
        Ok(json)
    }

    pub async fn lemmy(&self, instance: &str, path: &str, query: &[(String, String)]) -> Result<serde_json::Value, String> {
        if !LEMMY_INSTANCES.contains(&instance) {
            return Err(format!("{instance} is not an allowed Lemmy instance"));
        }
        let allowed_paths = ["/api/v3/post/list", "/api/v3/comment/list", "/api/v3/community", "/api/v3/search"];
        if !allowed_paths.contains(&path) {
            return Err("path refused".into());
        }
        let mut url = url::Url::parse(&format!("https://{instance}{path}")).map_err(|e| e.to_string())?;
        for (key, value) in query {
            url.query_pairs_mut().append_pair(key, value);
        }
        let response = self.http.get(url).send().await.map_err(|e| format!("{instance} is unreachable: {e}"))?;
        let status = response.status();
        if !status.is_success() {
            return Err(format!("{instance} answered {status}"));
        }
        response.json().await.map_err(|e| e.to_string())
    }

    fn social_webview(&self, app: &AppHandle) -> Result<tauri::WebviewWindow, String> {
        if let Some(window) = app.get_webview_window(SOCIAL_WINDOW) {
            return Ok(window);
        }
        let (tx, _rx) = tokio::sync::watch::channel(0u64);
        *self.page_loaded.lock() = Some(tx);
        let app2 = app.clone();
        let mut builder = tauri::WebviewWindowBuilder::new(app, SOCIAL_WINDOW, WebviewUrl::External("about:blank".parse().unwrap()))
            .visible(false)
            .focused(false)
            .skip_taskbar(true)
            .inner_size(1200.0, 900.0)
            .title("Quickwatch")
            .on_navigation(|url| url.scheme() == "https" || url.scheme() == "about")
            .on_page_load(move |_webview, payload| {
                if matches!(payload.event(), PageLoadEvent::Finished) {
                    if let Some(social) = app2.try_state::<std::sync::Arc<Social>>() {
                        if let Some(tx) = social.page_loaded.lock().as_ref() {
                            tx.send_modify(|n| *n += 1);
                        }
                    }
                }
            });
        let ua = crate::browser::safari_user_agent();
        if !ua.is_empty() {
            builder = builder.user_agent(&ua);
        }
        builder.build().map_err(|e| e.to_string())
    }

    /// Load a Reddit page in the hidden window and read its posts/comments.
    pub async fn reddit(&self, app: &AppHandle, url: &str) -> Result<serde_json::Value, String> {
        let parsed = url::Url::parse(url).map_err(|_| "invalid URL")?;
        if parsed.scheme() != "https" || parsed.host_str() != Some("www.reddit.com") {
            return Err("only https://www.reddit.com pages can be read".into());
        }
        let _guard = self.reddit_lock.lock().await;
        let window = self.social_webview(app)?;
        let mut loaded = self.page_loaded.lock().as_ref().map(|tx| tx.subscribe()).ok_or("social window not ready")?;
        loaded.borrow_and_update();
        window.navigate(parsed).map_err(|e| e.to_string())?;
        let _ = tokio::time::timeout(Duration::from_secs(20), loaded.changed()).await;

        // Reddit renders comments progressively; read until stable.
        let mut best: Option<serde_json::Value> = None;
        let mut stable = 0;
        for _ in 0..30 {
            tokio::time::sleep(Duration::from_millis(700)).await;
            let (tx, rx) = tokio::sync::oneshot::channel::<String>();
            let tx = SyncMutex::new(Some(tx));
            window
                .eval_with_callback(REDDIT_JS, move |raw| {
                    if let Some(tx) = tx.lock().take() {
                        let _ = tx.send(raw);
                    }
                })
                .map_err(|e| e.to_string())?;
            let raw = match tokio::time::timeout(Duration::from_secs(5), rx).await {
                Ok(Ok(raw)) => raw,
                _ => continue,
            };
            let Some(value) = parse_eval_result(&raw) else { continue };
            if value.get("blocked").and_then(|b| b.as_bool()) == Some(true) {
                if std::env::var_os("QW_DEBUG").is_some() {
                    eprintln!("[qw] reddit {url} blocked");
                }
                return Err("reddit refused the request".into());
            }
            let count = |v: &serde_json::Value| {
                v.get("posts").and_then(|p| p.as_array()).map(|a| a.len()).unwrap_or(0)
                    + v.get("comments").and_then(|p| p.as_array()).map(|a| a.len()).unwrap_or(0)
            };
            let ready = value.get("ready").and_then(|r| r.as_bool()).unwrap_or(false);
            let previous = best.as_ref().map(count).unwrap_or(0);
            if best.is_none() || count(&value) > previous {
                best = Some(value);
                stable = 0;
            } else if ready {
                stable += 1;
                if stable >= 2 {
                    break;
                }
            }
        }
        if std::env::var_os("QW_DEBUG").is_some() {
            let summary = best.as_ref().map(|v| {
                (
                    v.get("posts").and_then(|p| p.as_array()).map(|a| a.len()),
                    v.get("comments").and_then(|p| p.as_array()).map(|a| a.len()),
                    v.get("url").cloned(),
                )
            });
            eprintln!("[qw] reddit {url} -> {summary:?}");
            if let Some(first) = best.as_ref().and_then(|v| v.get("comments")).and_then(|c| c.as_array()).and_then(|a| a.get(1)) {
                eprintln!("[qw] reddit sample comment {}", first.to_string().chars().take(600).collect::<String>());
            }
        }
        best.ok_or_else(|| "nothing could be read on this page".into())
    }
}
