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

/// IPTV servers often refuse unknown clients (Pluto TV answers 400 without
/// one): present ourselves like the system's own browser.
#[cfg(target_os = "macos")]
pub const DEFAULT_UA: &str =
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15";
#[cfg(not(target_os = "macos"))]
pub const DEFAULT_UA: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36 Edg/143.0.0.0";

pub fn user_agent_or_default(ua: Option<&str>) -> String {
    ua.map(str::trim).filter(|u| !u.is_empty()).unwrap_or(DEFAULT_UA).to_string()
}

/// The client used to check streams (shared by the command and the tests).
pub fn probe_client(user_agent: Option<&str>) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(10))
        .user_agent(user_agent_or_default(user_agent))
        .build()
        .map_err(|e| e.to_string())
}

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
        .user_agent(user_agent_or_default(user_agent.as_deref()))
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

/// Is this stream alive? Opens it like a player would: a playlist must be a
/// real HLS playlist (and its first variant too), anything else must send
/// at least some bytes with a success status.
/// Streams from a list may point anywhere; never let one reach this machine.
pub fn probe_allowed(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| {
        matches!(u.scheme(), "http" | "https")
            && !matches!(u.host_str(), None | Some("127.0.0.1") | Some("localhost") | Some("[::1]") | Some("0.0.0.0"))
    })
}

pub async fn probe_one(client: &reqwest::Client, url: &str) -> bool {
    let Ok(parsed) = url::Url::parse(url) else { return false };
    async fn first_bytes(client: &reqwest::Client, url: url::Url) -> Option<(url::Url, String, Vec<u8>)> {
        let mut response = client.get(url).header("Range", "bytes=0-65535").send().await.ok()?;
        if !(response.status().is_success()) {
            return None;
        }
        let final_url = response.url().clone();
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        let mut body = Vec::new();
        while body.len() < 65536 {
            match response.chunk().await {
                Ok(Some(chunk)) => body.extend_from_slice(&chunk),
                _ => break,
            }
        }
        Some((final_url, content_type, body))
    }
    /// A media segment (or key, or init file) must answer with data, not a page.
    async fn segment_ok(client: &reqwest::Client, url: url::Url) -> bool {
        match first_bytes(client, url).await {
            Some((_, kind, body)) => !body.is_empty() && !kind.starts_with("text/html"),
            None => false,
        }
    }
    /// The first segment of a media playlist, resolved against its address.
    fn first_segment(text: &str, base: &url::Url) -> Option<url::Url> {
        text.lines()
            .map(str::trim)
            .find(|l| !l.is_empty() && !l.starts_with('#'))
            .and_then(|l| base.join(l).ok())
    }
    let is_playlist = |kind: &str, path: &str, text: &str| {
        kind.contains("mpegurl") || path.to_ascii_lowercase().ends_with(".m3u8") || text.trim_start().starts_with("#EXTM3U")
    };

    let Some((final_url, content_type, body)) = first_bytes(client, parsed.clone()).await else { return false };
    let text = String::from_utf8_lossy(&body).into_owned();
    if !is_playlist(&content_type, parsed.path(), &text) {
        // A stream or a file: a few bytes, and not an HTML error page.
        return !body.is_empty() && !content_type.starts_with("text/html");
    }
    if !text.trim_start().starts_with("#EXTM3U") {
        return false;
    }
    // Master playlist: follow the first variant.
    let (media_text, media_url) = if text.contains("#EXT-X-STREAM-INF") {
        let variant = text
            .lines()
            .skip_while(|l| !l.starts_with("#EXT-X-STREAM-INF"))
            .skip(1)
            .find(|l| !l.trim().is_empty() && !l.starts_with('#'));
        let Some(next) = variant.and_then(|v| final_url.join(v.trim()).ok()) else { return false };
        match first_bytes(client, next).await {
            Some((u, _, b)) => (String::from_utf8_lossy(&b).into_owned(), u),
            None => return false,
        }
    } else {
        (text, final_url)
    };
    if !media_text.trim_start().starts_with("#EXTM3U") {
        return false;
    }
    // Dead servers often still serve the playlist: the first segment must answer.
    match first_segment(&media_text, &media_url) {
        Some(segment) => segment_ok(client, segment).await,
        None => false,
    }
}

/// Check many streams at once; returns one answer per address, in order.
#[tauri::command]
pub async fn source_probe(webview: Webview, urls: Vec<String>, user_agent: Option<String>) -> Result<Vec<bool>, String> {
    ui_only(&webview)?;
    if urls.len() > 20_000 {
        return Err("too many streams to check at once".into());
    }
    let client = probe_client(user_agent.as_deref())?;
    let limit = Arc::new(tokio::sync::Semaphore::new(24));
    let mut tasks = Vec::with_capacity(urls.len());
    for url in urls {
        let client = client.clone();
        let limit = limit.clone();
        tasks.push(tauri::async_runtime::spawn(async move {
            let _permit = limit.acquire_owned().await.ok()?;
            Some(probe_allowed(&url) && probe_one(&client, &url).await)
        }));
    }
    let mut out = Vec::with_capacity(tasks.len());
    for task in tasks {
        out.push(matches!(task.await, Ok(Some(true))));
    }
    Ok(out)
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayTarget {
    pub url: String,
    /// "direct": the engine plays the file; "converted": HLS made by FFmpeg.
    pub mode: &'static str,
}

/// How to play a file of a share: as it is, or converted on the fly.
#[tauri::command]
pub async fn local_play(
    webview: Webview,
    media: State<'_, Arc<MediaServer>>,
    shares: State<'_, Arc<Shares>>,
    id: String,
    path: String,
) -> Result<PlayTarget, String> {
    ui_only(&webview)?;
    let file = smb::inside(&root_of(&shares, &id)?, &path)?;
    if !media.is_allowed(&file) {
        return Err("this file is not in a shared folder added to Quickwatch".into());
    }
    let ext = file.extension().and_then(|e| e.to_str()).unwrap_or("").to_string();
    let media = media.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let transcoder = &media.transcoder;
        if transcoder.availability().available {
            let probe = transcoder.probe(&crate::transcode::Input::File(file.canonicalize().map_err(|e| e.to_string())?))?;
            if crate::transcode::plays_natively(&probe, &ext) {
                return Ok(PlayTarget { url: media.file_url(&file)?, mode: "direct" });
            }
            return Ok(PlayTarget { url: media.converted_file_url(&file)?, mode: "converted" });
        }
        // Without FFmpeg, only formats the engines know can play.
        if matches!(ext.to_ascii_lowercase().as_str(), "mp4" | "m4v" | "mov" | "webm") {
            Ok(PlayTarget { url: media.file_url(&file)?, mode: "direct" })
        } else {
            Err("ffmpeg missing".into())
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

/// A remote film that needs converting (IPTV films in MKV, AVI...).
#[tauri::command]
pub fn remote_play(webview: Webview, media: State<'_, Arc<MediaServer>>, url: String, user_agent: Option<String>) -> Result<PlayTarget, String> {
    ui_only(&webview)?;
    if !probe_allowed(&url) {
        return Err("only http and https streams can be played".into());
    }
    if !media.transcoder.availability().available {
        return Err("ffmpeg missing".into());
    }
    Ok(PlayTarget { url: media.converted_stream_url(&url, user_agent.as_deref()), mode: "converted" })
}

/// The player closed: stop converting.
#[tauri::command]
pub fn transcode_stop(webview: Webview, media: State<'_, Arc<MediaServer>>) -> Result<(), String> {
    ui_only(&webview)?;
    media.transcoder.stop_all();
    Ok(())
}

#[tauri::command]
pub fn transcode_available(webview: Webview, media: State<'_, Arc<MediaServer>>) -> Result<bool, String> {
    ui_only(&webview)?;
    Ok(media.transcoder.availability().available)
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

/// Diagnostics from the interface, printed only with QW_DEBUG.
#[tauri::command]
pub fn ui_log(webview: Webview, message: String) -> Result<bool, String> {
    ui_only(&webview)?;
    let on = std::env::var_os("QW_DEBUG").is_some();
    if on {
        eprintln!("[ui] {}", message.chars().take(2000).collect::<String>());
    }
    Ok(on)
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Local HTTP server answering fixed routes.
    fn serve(routes: Vec<(&'static str, &'static str, &'static str)>) -> String {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let port = server.server_addr().to_ip().unwrap().port();
        std::thread::spawn(move || {
            for request in server.incoming_requests() {
                let path = request.url().to_string();
                match routes.iter().find(|(p, _, _)| *p == path) {
                    Some((_, kind, body)) => {
                        let header = tiny_http::Header::from_bytes(&b"Content-Type"[..], kind.as_bytes()).unwrap();
                        let _ = request.respond(tiny_http::Response::from_string(*body).with_header(header));
                    }
                    None => {
                        let _ = request.respond(tiny_http::Response::empty(404));
                    }
                }
            }
        });
        format!("http://127.0.0.1:{port}")
    }

    #[test]
    fn probes_streams_like_a_player() {
        let base = serve(vec![
            ("/live.m3u8", "application/vnd.apple.mpegurl", "#EXTM3U\n#EXTINF:6,\nseg1.ts\n"),
            ("/seg1.ts", "video/mp2t", "G@....."),
            ("/v/a.ts", "video/mp2t", "G@....."),
            ("/no-segments.m3u8", "application/vnd.apple.mpegurl", "#EXTM3U\n#EXTINF:6,\nmissing.ts\n"),
            ("/master.m3u8", "application/vnd.apple.mpegurl", "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1\nv/index.m3u8\n"),
            ("/v/index.m3u8", "application/vnd.apple.mpegurl", "#EXTM3U\n#EXTINF:6,\na.ts\n"),
            ("/broken-master.m3u8", "application/vnd.apple.mpegurl", "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1\nmissing.m3u8\n"),
            ("/html.m3u8", "text/html", "<html>offline</html>"),
            ("/empty.m3u8", "application/vnd.apple.mpegurl", "#EXTM3U\n"),
            ("/movie.mp4", "video/mp4", "....ftyp"),
            ("/page", "text/html", "<html>error</html>"),
        ]);
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let client = reqwest::Client::builder().timeout(Duration::from_secs(5)).build().unwrap();
        let check = |path: &str| rt.block_on(probe_one(&client, &format!("{base}{path}")));
        assert!(check("/live.m3u8"));
        assert!(check("/master.m3u8"));
        assert!(!check("/broken-master.m3u8"));
        assert!(!check("/html.m3u8"));
        assert!(!check("/empty.m3u8"));
        // The playlist answers but its video segments are gone.
        assert!(!check("/no-segments.m3u8"));
        assert!(check("/movie.mp4"));
        assert!(!check("/page"));
        assert!(!check("/nothing-here.m3u8"));
        // Unreachable server.
        assert!(!rt.block_on(probe_one(&client, "http://127.0.0.1:1/x.m3u8")));
        // Lists cannot make Quickwatch reach this machine.
        assert!(!probe_allowed("http://127.0.0.1:8080/x.m3u8"));
        assert!(!probe_allowed("http://localhost/x"));
        assert!(!probe_allowed("file:///etc/passwd"));
        assert!(probe_allowed("http://99.27.51.147:8080/M6/index.m3u8"));
    }
}

#[cfg(test)]
mod live {
    use super::*;

    /// QW_M3U=/tmp/fr.m3u cargo test probe_live_playlist -- --ignored --nocapture
    #[test]
    #[ignore]
    fn probe_live_playlist() {
        let text = std::fs::read_to_string(std::env::var("QW_M3U").unwrap()).unwrap();
        let urls: Vec<String> = text.lines().map(str::trim).filter(|l| l.starts_with("http")).map(String::from).collect();
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
        let client = probe_client(None).unwrap();
        let started = std::time::Instant::now();
        let results: Vec<bool> = rt.block_on(async {
            let limit = Arc::new(tokio::sync::Semaphore::new(24));
            let tasks: Vec<_> = urls
                .iter()
                .cloned()
                .map(|u| {
                    let client = client.clone();
                    let limit = limit.clone();
                    tokio::spawn(async move {
                        let _p = limit.acquire_owned().await.unwrap();
                        probe_allowed(&u) && probe_one(&client, &u).await
                    })
                })
                .collect();
            let mut out = Vec::new();
            for t in tasks {
                out.push(t.await.unwrap_or(false));
            }
            out
        });
        let alive = results.iter().filter(|b| **b).count();
        println!("{alive} of {} streams alive, checked in {:?}", urls.len(), started.elapsed());
        for (u, ok) in urls.iter().zip(&results).filter(|(_, ok)| !**ok) {
            println!("  {} {}", if *ok { "OK  " } else { "DEAD" }, u);
        }
    }
}

