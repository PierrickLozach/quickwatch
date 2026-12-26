//! Jellyfin client, native side: one command that sends a request to a
//! Jellyfin server with the "MediaBrowser" authorization header the server
//! expects, and returns the JSON answer. Everything Jellyfin-specific
//! (which endpoints, what to show) lives in the interface (jellyfin.ts),
//! so this stays small and the same on macOS and Windows.

use std::time::Duration;

use serde::Deserialize;
use tauri::Webview;

use crate::commands::ui_only;

const MAX_BODY: usize = 16 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JellyfinRequest {
    /// Server base address, e.g. http://192.168.1.69:8096
    pub server: String,
    /// "GET", "POST" or "DELETE"
    pub method: String,
    /// Path and query, starting with "/"
    pub path: String,
    #[serde(default)]
    pub body: Option<serde_json::Value>,
    #[serde(default)]
    pub token: Option<String>,
    pub device_id: String,
    pub device_name: String,
}

fn quote(value: &str) -> String {
    // The header format has no escaping: keep it to plain characters.
    value.chars().filter(|c| !matches!(c, '"' | '\r' | '\n' | ',')).collect()
}

pub fn authorization(device_name: &str, device_id: &str, token: Option<&str>) -> String {
    let mut header = format!(
        "MediaBrowser Client=\"Quickwatch\", Device=\"{}\", DeviceId=\"{}\", Version=\"{}\"",
        quote(device_name),
        quote(device_id),
        env!("CARGO_PKG_VERSION")
    );
    if let Some(token) = token.filter(|t| !t.is_empty()) {
        header.push_str(&format!(", Token=\"{}\"", quote(token)));
    }
    header
}

/// The server address normalised: scheme + host + port (+ base path), no
/// trailing slash. Jellyfin is often reached as http on the home network.
pub fn normalize_server(input: &str) -> Result<url::Url, String> {
    let trimmed = input.trim().trim_end_matches('/');
    let with_scheme = if trimmed.contains("://") { trimmed.to_string() } else { format!("http://{trimmed}") };
    let url = url::Url::parse(&with_scheme).map_err(|_| "invalid address".to_string())?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err("only http and https addresses can be used".into());
    }
    Ok(url)
}

#[tauri::command]
pub async fn jellyfin_api(webview: Webview, request: JellyfinRequest) -> Result<serde_json::Value, String> {
    ui_only(&webview)?;
    if !request.path.starts_with('/') || request.path.contains("://") {
        return Err("invalid path".into());
    }
    let base = normalize_server(&request.server)?;
    let url = url::Url::parse(&format!("{}{}", base.as_str().trim_end_matches('/'), request.path)).map_err(|_| "invalid path".to_string())?;
    let method = match request.method.as_str() {
        "GET" => reqwest::Method::GET,
        "POST" => reqwest::Method::POST,
        "DELETE" => reqwest::Method::DELETE,
        _ => return Err("unsupported method".into()),
    };
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .connect_timeout(Duration::from_secs(8))
        .build()
        .map_err(|e| e.to_string())?;
    let mut builder = client
        .request(method, url)
        .header("Authorization", authorization(&request.device_name, &request.device_id, request.token.as_deref()))
        .header("Accept", "application/json");
    if let Some(body) = &request.body {
        builder = builder.json(body);
    }
    let mut response = builder.send().await.map_err(|e| {
        if e.is_timeout() || e.is_connect() {
            format!("{} cannot be reached", base.host_str().unwrap_or(""))
        } else {
            format!("the server cannot be reached: {e}")
        }
    })?;
    let status = response.status();
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        body.extend_from_slice(&chunk);
        if body.len() > MAX_BODY {
            return Err("the answer is too large".into());
        }
    }
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Err("the user name or password was refused".into());
    }
    if !status.is_success() {
        return Err(format!("the server answered {status}"));
    }
    if body.is_empty() {
        return Ok(serde_json::Value::Null);
    }
    serde_json::from_slice(&body).map_err(|_| "notJellyfin".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalises_server_addresses() {
        assert_eq!(normalize_server("192.168.1.69:8096").unwrap().as_str(), "http://192.168.1.69:8096/");
        assert_eq!(normalize_server("https://jf.example.com/jellyfin/").unwrap().as_str(), "https://jf.example.com/jellyfin");
        assert!(normalize_server("ftp://x").is_err());
        assert!(normalize_server("").is_err());
    }

    #[test]
    fn builds_the_authorization_header() {
        let h = authorization("Salon \"PC\"", "abc", Some("tok"));
        assert!(h.starts_with("MediaBrowser Client=\"Quickwatch\", Device=\"Salon PC\", DeviceId=\"abc\""));
        assert!(h.ends_with(", Token=\"tok\""));
        assert!(!authorization("x", "y", None).contains("Token"));
    }
}
