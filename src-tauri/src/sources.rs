//! Commands for "My sources": IPTV (Xtream Codes, M3U) and SMB shares.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use serde::Serialize;
use tauri::{State, Webview};

use crate::media::MediaServer;
use crate::smb::{self, Entry, Share};

const MAX_TEXT: usize = 64 * 1024 * 1024;

#[derive(Default)]
pub struct Shares {
    /// Share id (chosen by the UI) -> root folder once connected.
    roots: Mutex<HashMap<String, PathBuf>>,
}

fn ui_only(webview: &Webview) -> Result<(), String> {
    if webview.label() == crate::browser::UI_WEBVIEW {
        Ok(())
    } else {
        Err("not allowed".into())
    }
}

fn valid_id(id: &str) -> Result<(), String> {
    if !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        Ok(())
    } else {
        Err("invalid id".into())
    }
}

/// Download a playlist or an Xtream API answer (http or https).
#[tauri::command]
pub async fn source_fetch(webview: Webview, url: String, user_agent: Option<String>) -> Result<String, String> {
    ui_only(&webview)?;
    let parsed = url::Url::parse(&url).map_err(|_| "invalid address")?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("only http and https addresses can be used".into());
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(90))
        .user_agent(user_agent.filter(|u| !u.trim().is_empty()).unwrap_or_else(|| concat!("Quickwatch/", env!("CARGO_PKG_VERSION")).to_string()))
        .build()
        .map_err(|e| e.to_string())?;
    let mut response = client.get(parsed).send().await.map_err(|e| format!("the server cannot be reached: {e}"))?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("the server answered {status}"));
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        body.extend_from_slice(&chunk);
        if body.len() > MAX_TEXT {
            return Err("the list is too large".into());
        }
    }
    Ok(String::from_utf8_lossy(&body).into_owned())
}

/// Address the built-in player can read for a remote stream.
#[tauri::command]
pub fn source_stream_url(webview: Webview, media: State<'_, Arc<MediaServer>>, url: String, user_agent: Option<String>) -> Result<String, String> {
    ui_only(&webview)?;
    let parsed = url::Url::parse(&url).map_err(|_| "invalid address")?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("only http and https streams can be played".into());
    }
    Ok(media.stream_url(parsed.as_str(), user_agent.as_deref()))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Connected {
    pub root: String,
}

#[tauri::command]
pub async fn smb_connect(
    webview: Webview,
    media: State<'_, Arc<MediaServer>>,
    shares: State<'_, Arc<Shares>>,
    id: String,
    share: Share,
) -> Result<Connected, String> {
    ui_only(&webview)?;
    valid_id(&id)?;
    let root = tauri::async_runtime::spawn_blocking(move || smb::connect(&share)).await.map_err(|e| e.to_string())??;
    media.allow_root(&root);
    shares.roots.lock().insert(id, root.clone());
    Ok(Connected { root: root.to_string_lossy().into_owned() })
}

fn root_of(shares: &Shares, id: &str) -> Result<PathBuf, String> {
    shares.roots.lock().get(id).cloned().ok_or_else(|| "this share is not connected".to_string())
}

#[tauri::command]
pub async fn smb_list(webview: Webview, shares: State<'_, Arc<Shares>>, id: String, path: String) -> Result<Vec<Entry>, String> {
    ui_only(&webview)?;
    let root = root_of(&shares, &id)?;
    tauri::async_runtime::spawn_blocking(move || smb::list(&root, &path)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn smb_file_url(
    webview: Webview,
    media: State<'_, Arc<MediaServer>>,
    shares: State<'_, Arc<Shares>>,
    id: String,
    path: String,
) -> Result<String, String> {
    ui_only(&webview)?;
    let file = smb::inside(&root_of(&shares, &id)?, &path)?;
    media.file_url(&file)
}

#[tauri::command]
pub fn smb_disconnect(webview: Webview, media: State<'_, Arc<MediaServer>>, shares: State<'_, Arc<Shares>>, id: String) -> Result<(), String> {
    ui_only(&webview)?;
    if let Some(root) = shares.roots.lock().remove(&id) {
        media.forget_root(&root);
        smb::disconnect(&root);
    }
    Ok(())
}

/// External players Quickwatch can hand a stream or a file to (for formats
/// the built-in player cannot decode: MKV, DTS, TrueHD...).
fn external_player() -> Option<(String, Vec<String>)> {
    #[cfg(target_os = "macos")]
    {
        for app in ["/Applications/IINA.app", "/Applications/VLC.app", "/Applications/mpv.app"] {
            if std::path::Path::new(app).exists() {
                return Some(("/usr/bin/open".into(), vec!["-a".into(), app.into()]));
            }
        }
        None
    }
    #[cfg(windows)]
    {
        let mut candidates: Vec<PathBuf> = Vec::new();
        for var in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
            if let Some(base) = std::env::var_os(var) {
                let base = PathBuf::from(base);
                candidates.push(base.join("VideoLAN").join("VLC").join("vlc.exe"));
                candidates.push(base.join("mpv").join("mpv.exe"));
                candidates.push(base.join("Programs").join("mpv").join("mpv.exe"));
            }
        }
        candidates.into_iter().find(|p| p.exists()).map(|p| (p.to_string_lossy().into_owned(), Vec::new()))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        None
    }
}

#[tauri::command]
pub fn external_player_name(webview: Webview) -> Result<Option<String>, String> {
    ui_only(&webview)?;
    Ok(external_player().map(|(program, args)| {
        let path = args.last().cloned().unwrap_or(program);
        std::path::Path::new(&path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or(path)
    }))
}

/// Play in IINA / VLC / mpv. `target` is a stream URL or a share id + path.
#[tauri::command]
pub fn open_in_external_player(
    webview: Webview,
    shares: State<'_, Arc<Shares>>,
    url: Option<String>,
    share_id: Option<String>,
    path: Option<String>,
) -> Result<(), String> {
    ui_only(&webview)?;
    let target = match (url, share_id, path) {
        (Some(url), _, _) => {
            let parsed = url::Url::parse(&url).map_err(|_| "invalid address")?;
            if !matches!(parsed.scheme(), "http" | "https") {
                return Err("only http and https streams can be opened".into());
            }
            parsed.to_string()
        }
        (None, Some(id), Some(path)) => smb::inside(&root_of(&shares, &id)?, &path)?.to_string_lossy().into_owned(),
        _ => return Err("nothing to play".into()),
    };
    let (program, mut args) = external_player().ok_or("no external player found: install IINA or VLC")?;
    args.push(target);
    std::process::Command::new(program).args(args).spawn().map_err(|e| e.to_string())?;
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyCheck {
    pub ip: String,
    pub country: String,
}

/// Check a proxy and show where it makes you appear (Cloudflare trace).
#[tauri::command]
pub async fn proxy_test(webview: Webview, proxy: String) -> Result<ProxyCheck, String> {
    ui_only(&webview)?;
    let proxy_url = crate::state::valid_proxy(&proxy)?;
    let client = reqwest::Client::builder()
        .proxy(reqwest::Proxy::all(proxy_url.as_str()).map_err(|e| e.to_string())?)
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?;
    let text = client
        .get("https://www.cloudflare.com/cdn-cgi/trace")
        .send()
        .await
        .map_err(|e| format!("the proxy does not answer: {e}"))?
        .text()
        .await
        .map_err(|e| e.to_string())?;
    let field = |name: &str| text.lines().find_map(|l| l.strip_prefix(&format!("{name}="))).unwrap_or("").to_string();
    Ok(ProxyCheck { ip: field("ip"), country: field("loc") })
}
