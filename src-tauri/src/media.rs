//! Local media server for IPTV streams and files on network shares.
//!
//! The app's own player (a <video> element in the interface) cannot read
//! most IPTV servers directly: they use plain http and send no CORS headers,
//! which the web engines refuse. Files on SMB shares are not web pages
//! either. This server, bound to 127.0.0.1 only and protected by a random
//! token in every URL, streams both to the player:
//!
//!   /<token>/u/<base64url(url)>[?ua=<base64url(user agent)>]   remote stream
//!   /<token>/f/<base64url(path)>                              local file
//!
//! HLS playlists are rewritten so every segment also goes through the
//! server. Files are only served from folders registered by the app
//! (mounted shares), never from anywhere else on the disk.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use parking_lot::RwLock;

const MAX_PLAYLIST: u64 = 8 * 1024 * 1024;

pub struct MediaServer {
    port: u16,
    token: String,
    roots: Arc<RwLock<Vec<PathBuf>>>,
    pub transcoder: Arc<crate::transcode::Transcoder>,
}

static PATCHES: std::sync::LazyLock<crate::mp4fix::PatchCache> = std::sync::LazyLock::new(Default::default);

fn random_token() -> String {
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes).expect("random token");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn encode(value: &str) -> String {
    URL_SAFE_NO_PAD.encode(value.as_bytes())
}

fn decode(value: &str) -> Option<String> {
    URL_SAFE_NO_PAD.decode(value).ok().and_then(|bytes| String::from_utf8(bytes).ok())
}

pub fn content_type_for(path: &str) -> &'static str {
    let lower = path.to_ascii_lowercase();
    let ext = lower.rsplit('.').next().unwrap_or("");
    match ext {
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "ts" | "m2ts" | "mts" => "video/mp2t",
        "avi" => "video/x-msvideo",
        "m3u8" => "application/vnd.apple.mpegurl",
        "mp3" => "audio/mpeg",
        "m4a" | "aac" => "audio/mp4",
        "flac" => "audio/flac",
        "srt" => "application/x-subrip",
        "vtt" => "text/vtt",
        _ => "application/octet-stream",
    }
}

/// Parse "bytes=START-END" (END optional). Suffix ranges ("bytes=-N") too.
pub fn parse_range(header: &str, len: u64) -> Option<(u64, u64)> {
    let spec = header.trim().strip_prefix("bytes=")?;
    let first = spec.split(',').next()?.trim();
    let (start, end) = first.split_once('-')?;
    if len == 0 {
        return None;
    }
    if start.is_empty() {
        let suffix: u64 = end.parse().ok()?;
        if suffix == 0 {
            return None;
        }
        return Some((len.saturating_sub(suffix), len - 1));
    }
    let start: u64 = start.parse().ok()?;
    if start >= len {
        return None;
    }
    let end = if end.is_empty() { len - 1 } else { end.parse::<u64>().ok()?.min(len - 1) };
    (end >= start).then_some((start, end))
}

/// Rewrite every URI of an HLS playlist so it goes through `proxy(url)`.
pub fn rewrite_playlist(text: &str, base: &url::Url, proxy: impl Fn(&str) -> String) -> String {
    let resolve = |raw: &str| base.join(raw.trim()).map(|u| u.to_string()).unwrap_or_else(|_| raw.trim().to_string());
    let mut out = String::with_capacity(text.len() + 1024);
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            out.push('\n');
            continue;
        }
        if trimmed.starts_with('#') {
            // URI="..." attributes (keys, init segments, alternative renditions).
            let mut rewritten = String::new();
            let mut rest = line;
            while let Some(pos) = rest.find("URI=\"") {
                let (head, tail) = rest.split_at(pos + 5);
                rewritten.push_str(head);
                if let Some(end) = tail.find('"') {
                    rewritten.push_str(&proxy(&resolve(&tail[..end])));
                    rest = &tail[end..];
                } else {
                    rest = tail;
                    break;
                }
            }
            rewritten.push_str(rest);
            out.push_str(&rewritten);
        } else {
            out.push_str(&proxy(&resolve(trimmed)));
        }
        out.push('\n');
    }
    out
}

fn header(name: &str, value: &str) -> tiny_http::Header {
    tiny_http::Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("valid header")
}

fn cors() -> tiny_http::Header {
    header("Access-Control-Allow-Origin", "*")
}

impl MediaServer {
    pub fn start(transcoder: Arc<crate::transcode::Transcoder>) -> std::io::Result<Self> {
        let server = tiny_http::Server::http("127.0.0.1:0").map_err(|e| std::io::Error::other(e.to_string()))?;
        let port = server.server_addr().to_ip().map(|a| a.port()).ok_or_else(|| std::io::Error::other("no port"))?;
        let token = random_token();
        let roots: Arc<RwLock<Vec<PathBuf>>> = Arc::default();
        let server = Arc::new(server);
        let http = reqwest::blocking::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .timeout(None)
            .redirect(reqwest::redirect::Policy::limited(10))
            .build()
            .map_err(|e| std::io::Error::other(e.to_string()))?;
        for _ in 0..8 {
            let server = server.clone();
            let token = token.clone();
            let roots = roots.clone();
            let http = http.clone();
            let transcoder = transcoder.clone();
            std::thread::Builder::new().name("media-server".into()).spawn(move || {
                while let Ok(request) = server.recv() {
                    let token = token.clone();
                    let roots = roots.clone();
                    let http = http.clone();
                    let transcoder = transcoder.clone();
                    // One thread per request: live streams never end.
                    let _ = std::thread::Builder::new()
                        .name("media-request".into())
                        .spawn(move || handle(request, &token, port, &roots, &http, &transcoder));
                }
            })?;
        }
        Ok(Self { port, token, roots, transcoder })
    }

    pub fn base(&self) -> String {
        format!("http://127.0.0.1:{}/{}", self.port, self.token)
    }

    pub fn stream_url(&self, url: &str, user_agent: Option<&str>) -> String {
        let mut out = format!("{}/u/{}", self.base(), encode(url));
        if let Some(ua) = user_agent.filter(|ua| !ua.trim().is_empty()) {
            out.push_str("?ua=");
            out.push_str(&encode(ua));
        }
        out
    }

    pub fn file_url(&self, path: &Path) -> Result<String, String> {
        let canonical = path.canonicalize().map_err(|e| e.to_string())?;
        if !allowed(&self.roots.read(), &canonical) {
            return Err("this file is not in a shared folder added to Quickwatch".into());
        }
        Ok(format!("{}/f/{}", self.base(), encode(&canonical.to_string_lossy())))
    }

    /// Converted (HLS) address of a file on a share.
    pub fn converted_file_url(&self, path: &Path) -> Result<String, String> {
        let canonical = path.canonicalize().map_err(|e| e.to_string())?;
        if !allowed(&self.roots.read(), &canonical) {
            return Err("this file is not in a shared folder added to Quickwatch".into());
        }
        Ok(format!("{}/x/{}/index.m3u8", self.base(), encode(&canonical.to_string_lossy())))
    }

    /// Converted (HLS) address of a remote file (IPTV films in MKV...).
    pub fn converted_stream_url(&self, url: &str, user_agent: Option<&str>) -> String {
        let mut out = format!("{}/y/{}/index.m3u8", self.base(), encode(url));
        if let Some(ua) = user_agent.filter(|ua| !ua.trim().is_empty()) {
            out.push_str("?ua=");
            out.push_str(&encode(ua));
        }
        out
    }

    pub fn is_allowed(&self, path: &Path) -> bool {
        path.canonicalize().is_ok_and(|c| allowed(&self.roots.read(), &c))
    }

    pub fn allow_root(&self, root: &Path) {
        if let Ok(canonical) = root.canonicalize() {
            let mut roots = self.roots.write();
            if !roots.contains(&canonical) {
                roots.push(canonical);
            }
        }
    }

    pub fn forget_root(&self, root: &Path) {
        if let Ok(canonical) = root.canonicalize() {
            self.roots.write().retain(|r| r != &canonical);
        }
    }
}

fn allowed(roots: &[PathBuf], path: &Path) -> bool {
    roots.iter().any(|root| path.starts_with(root))
}

fn respond_status(request: tiny_http::Request, code: u16) {
    let _ = request.respond(tiny_http::Response::empty(code).with_header(cors()));
}

fn handle(
    request: tiny_http::Request,
    token: &str,
    port: u16,
    roots: &RwLock<Vec<PathBuf>>,
    http: &reqwest::blocking::Client,
    transcoder: &crate::transcode::Transcoder,
) {
    if request.method() == &tiny_http::Method::Options {
        let response = tiny_http::Response::empty(204)
            .with_header(cors())
            .with_header(header("Access-Control-Allow-Headers", "Range"))
            .with_header(header("Access-Control-Allow-Methods", "GET, HEAD, OPTIONS"));
        let _ = request.respond(response);
        return;
    }
    let raw = request.url().to_string();
    let (path, query) = raw.split_once('?').unwrap_or((raw.as_str(), ""));
    let mut parts = path.trim_start_matches('/').splitn(3, '/');
    let (Some(given), Some(kind), Some(arg)) = (parts.next(), parts.next(), parts.next()) else {
        return respond_status(request, 404);
    };
    // Constant-time-ish comparison of the token.
    if given.len() != token.len() || given.bytes().zip(token.bytes()).fold(0u8, |acc, (a, b)| acc | (a ^ b)) != 0 {
        return respond_status(request, 403);
    }
    // Converted files: /x/<file>/index.m3u8, /x/<file>/seg<N>.ts (and /y/ for URLs).
    if kind == "x" || kind == "y" {
        let Some((encoded, item)) = arg.split_once('/') else { return respond_status(request, 404) };
        let Some(target) = decode(encoded) else { return respond_status(request, 400) };
        let input = if kind == "x" {
            let Ok(canonical) = Path::new(&target).canonicalize() else { return respond_status(request, 404) };
            if !allowed(&roots.read(), &canonical) {
                return respond_status(request, 403);
            }
            crate::transcode::Input::File(canonical)
        } else {
            let ok = url::Url::parse(&target).is_ok_and(|u| {
                matches!(u.scheme(), "http" | "https") && !matches!(u.host_str(), None | Some("127.0.0.1") | Some("localhost") | Some("[::1]") | Some("0.0.0.0"))
            });
            if !ok {
                return respond_status(request, 403);
            }
            let ua = query.split('&').find_map(|kv| kv.strip_prefix("ua=")).and_then(decode);
            crate::transcode::Input::Url { url: target, user_agent: crate::sources::user_agent_or_default(ua.as_deref()) }
        };
        return serve_converted(request, transcoder, input, item);
    }
    let Some(target) = decode(arg) else { return respond_status(request, 400) };
    let range = request
        .headers()
        .iter()
        .find(|h| h.field.equiv("Range"))
        .map(|h| h.value.as_str().to_string());
    match kind {
        "f" => serve_file(request, Path::new(&target), range.as_deref(), roots),
        "u" => {
            let ua = query.split('&').find_map(|kv| kv.strip_prefix("ua=")).and_then(decode);
            serve_remote(request, &target, range.as_deref(), ua.as_deref(), token, port, http)
        }
        _ => respond_status(request, 404),
    }
}

fn serve_file(request: tiny_http::Request, path: &Path, range: Option<&str>, roots: &RwLock<Vec<PathBuf>>) {
    let Ok(canonical) = path.canonicalize() else { return respond_status(request, 404) };
    if !allowed(&roots.read(), &canonical) {
        return respond_status(request, 403);
    }
    let Ok(mut file) = std::fs::File::open(&canonical) else { return respond_status(request, 404) };
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let content_type = content_type_for(&canonical.to_string_lossy());
    let head_only = request.method() == &tiny_http::Method::Head;
    let (status, start, end) = match range.and_then(|r| parse_range(r, len)) {
        Some((start, end)) => (206, start, end),
        None if range.is_some() && len > 0 => {
            let response = tiny_http::Response::empty(416)
                .with_header(cors())
                .with_header(header("Content-Range", &format!("bytes */{len}")));
            let _ = request.respond(response);
            return;
        }
        None => (200, 0, len.saturating_sub(1)),
    };
    let size = if len == 0 { 0 } else { end - start + 1 };
    if std::env::var_os("QW_DEBUG").is_some() {
        eprintln!("[media] file {} range={:?} -> {status} {start}-{end}/{len}", canonical.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), range);
    }
    let patches = PATCHES.get(&canonical, &mut file);
    if file.seek(SeekFrom::Start(start)).is_err() {
        return respond_status(request, 500);
    }
    let body: Box<dyn Read + Send> = if head_only {
        Box::new(std::io::empty())
    } else if patches.is_empty() {
        Box::new(file.take(size))
    } else {
        Box::new(crate::mp4fix::Patched::new(file.take(size), start, patches))
    };
    let mut response = tiny_http::Response::new(
        tiny_http::StatusCode(status),
        vec![cors(), header("Content-Type", content_type), header("Accept-Ranges", "bytes")],
        body,
        Some(size as usize),
        None,
    );
    if status == 206 {
        response.add_header(header("Content-Range", &format!("bytes {start}-{end}/{len}")));
    }
    let _ = request.respond(response);
}

fn serve_converted(request: tiny_http::Request, transcoder: &crate::transcode::Transcoder, input: crate::transcode::Input, item: &str) {
    if item == "index.m3u8" {
        return match transcoder.playlist(input) {
            Ok(text) => {
                let response = tiny_http::Response::from_string(text)
                    .with_header(cors())
                    .with_header(header("Content-Type", "application/vnd.apple.mpegurl"))
                    .with_header(header("Cache-Control", "no-store"));
                let _ = request.respond(response);
            }
            Err(error) => {
                log::warn!("conversion: {error}");
                let response = tiny_http::Response::from_string(error).with_status_code(502).with_header(cors());
                let _ = request.respond(response);
            }
        };
    }
    let Some(n) = item.strip_prefix("seg").and_then(|s| s.strip_suffix(".ts")).and_then(|n| n.parse::<u32>().ok()) else {
        return respond_status(request, 404);
    };
    match transcoder.segment(input, n) {
        Ok(path) => match std::fs::File::open(&path) {
            Ok(file) => {
                let len = file.metadata().map(|m| m.len() as usize).ok();
                let response = tiny_http::Response::new(
                    tiny_http::StatusCode(200),
                    vec![cors(), header("Content-Type", "video/mp2t"), header("Cache-Control", "no-store")],
                    file,
                    len,
                    None,
                );
                let _ = request.respond(response);
            }
            Err(_) => respond_status(request, 404),
        },
        Err(error) => {
            log::warn!("conversion: {error}");
            let response = tiny_http::Response::from_string(error).with_status_code(502).with_header(cors());
            let _ = request.respond(response);
        }
    }
}

fn serve_remote(
    request: tiny_http::Request,
    target: &str,
    range: Option<&str>,
    user_agent: Option<&str>,
    token: &str,
    port: u16,
    http: &reqwest::blocking::Client,
) {
    let Ok(url) = url::Url::parse(target) else { return respond_status(request, 400) };
    if !matches!(url.scheme(), "http" | "https") {
        return respond_status(request, 400);
    }
    // Never proxy back to ourselves or to other services on this machine.
    if matches!(url.host_str(), Some("127.0.0.1") | Some("localhost") | Some("[::1]") | Some("0.0.0.0")) {
        return respond_status(request, 403);
    }
    let mut upstream = http.get(url.clone()).header("User-Agent", crate::sources::user_agent_or_default(user_agent));
    if let Some(range) = range {
        upstream = upstream.header("Range", range);
    }
    let response = match upstream.send() {
        Ok(response) => response,
        Err(error) => {
            log::warn!("stream request failed: {error}");
            return respond_status(request, 502);
        }
    };
    let status = response.status().as_u16();
    let final_url = response.url().clone();
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let is_playlist = content_type.contains("mpegurl")
        || final_url.path().to_ascii_lowercase().ends_with(".m3u8")
        || url.path().to_ascii_lowercase().ends_with(".m3u8");
    if is_playlist && (200..300).contains(&status) {
        let mut text = String::new();
        if response.take(MAX_PLAYLIST).read_to_string(&mut text).is_err() {
            return respond_status(request, 502);
        }
        let base = format!("http://127.0.0.1:{port}/{token}");
        let ua_query = user_agent.map(|ua| format!("?ua={}", encode(ua))).unwrap_or_default();
        let body = rewrite_playlist(&text, &final_url, |u| format!("{base}/u/{}{ua_query}", encode(u)));
        let response = tiny_http::Response::from_string(body)
            .with_header(cors())
            .with_header(header("Content-Type", "application/vnd.apple.mpegurl"));
        let _ = request.respond(response);
        return;
    }
    let mut headers = vec![cors()];
    for name in ["content-type", "content-range", "accept-ranges", "content-length"] {
        if let Some(value) = response.headers().get(name).and_then(|v| v.to_str().ok()) {
            if name == "content-length" {
                continue;
            }
            headers.push(header(name, value));
        }
    }
    let length = response.content_length().map(|l| l as usize);
    let body: Box<dyn Read + Send> = Box::new(response);
    let _ = request.respond(tiny_http::Response::new(tiny_http::StatusCode(status), headers, body, length, None));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges() {
        assert_eq!(parse_range("bytes=0-", 100), Some((0, 99)));
        assert_eq!(parse_range("bytes=10-19", 100), Some((10, 19)));
        assert_eq!(parse_range("bytes=90-200", 100), Some((90, 99)));
        assert_eq!(parse_range("bytes=-10", 100), Some((90, 99)));
        assert_eq!(parse_range("bytes=100-", 100), None);
        assert_eq!(parse_range("items=0-1", 100), None);
    }

    #[test]
    fn playlists_are_rewritten() {
        let base = url::Url::parse("http://tv.example.com/live/chan/index.m3u8").unwrap();
        let text = "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"key.bin\"\n#EXTINF:6,\nseg1.ts\n#EXTINF:6,\nhttps://cdn.example.net/seg2.ts\n";
        let out = rewrite_playlist(text, &base, |u| format!("P[{u}]"));
        assert!(out.contains("URI=\"P[http://tv.example.com/live/chan/key.bin]\""));
        assert!(out.contains("P[http://tv.example.com/live/chan/seg1.ts]"));
        assert!(out.contains("P[https://cdn.example.net/seg2.ts]"));
        assert!(out.starts_with("#EXTM3U\n"));
    }

    #[test]
    fn serves_files_only_inside_registered_roots_with_ranges() {
        let dir = std::env::temp_dir().join(format!("qw-media-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("share")).unwrap();
        std::fs::write(dir.join("share/movie.mp4"), b"0123456789").unwrap();
        std::fs::write(dir.join("secret.txt"), b"nope").unwrap();
        let server = MediaServer::start(crate::transcode::Transcoder::new(dir.join("cache"))).unwrap();
        server.allow_root(&dir.join("share"));
        assert!(server.file_url(&dir.join("secret.txt")).is_err());
        let url = server.file_url(&dir.join("share/movie.mp4")).unwrap();
        let client = reqwest::blocking::Client::new();
        let full = client.get(&url).send().unwrap();
        assert_eq!(full.status().as_u16(), 200);
        assert_eq!(full.headers()["content-type"], "video/mp4");
        assert_eq!(full.bytes().unwrap().as_ref(), b"0123456789");
        let part = client.get(&url).header("Range", "bytes=2-5").send().unwrap();
        assert_eq!(part.status().as_u16(), 206);
        assert_eq!(part.headers()["content-range"], "bytes 2-5/10");
        assert_eq!(part.bytes().unwrap().as_ref(), b"2345");
        // Paths outside the roots are refused even with a valid token.
        let sneaky = format!("{}/f/{}", server.base(), encode(&dir.join("secret.txt").to_string_lossy()));
        assert_eq!(client.get(&sneaky).send().unwrap().status().as_u16(), 403);
        let traversal = format!("{}/f/{}", server.base(), encode(&dir.join("share/../secret.txt").to_string_lossy()));
        assert_eq!(client.get(&traversal).send().unwrap().status().as_u16(), 403);
        // A wrong token is refused.
        let wrong = url.replace(&server.token, &"0".repeat(server.token.len()));
        assert_eq!(client.get(&wrong).send().unwrap().status().as_u16(), 403);
        // Never proxies to this machine.
        let local = server.stream_url("http://127.0.0.1:1/x", None);
        assert_eq!(client.get(&local).send().unwrap().status().as_u16(), 403);
    }
}
