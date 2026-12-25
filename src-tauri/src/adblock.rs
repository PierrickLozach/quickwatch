//! Ad blocker for service pages.
//!
//! Blocks requests to known ad and tracking servers, like the network part of
//! a browser ad blocker:
//! - macOS: a WebKit content rule list (the engine Safari content blockers
//!   use), compiled once and cached by WebKit.
//! - Windows: a WebView2 request filter that answers 403 to blocked servers.
//!
//! The list is EasyList's domain rules plus Peter Lowe's ad server list,
//! bundled with the app and refreshed weekly. A service's own domains are
//! never blocked, and the blocker can be turned off per service (some refuse
//! to play when their ads are blocked).

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use parking_lot::RwLock;
use tauri::{AppHandle, Manager};

const BUNDLED: &str = include_str!("../scripts/adblock-domains.txt");
const EXTRA: &str = include_str!("../scripts/adblock-extra.txt");
const CACHE_FILE: &str = "adblock-domains.txt";
const REFRESH_EVERY: Duration = Duration::from_secs(7 * 24 * 3600);
const EASYLIST: &str = "https://easylist.to/easylist/easylist.txt";
const PETER_LOWE: &str = "https://pgl.yoyo.org/adservers/serverlist.php?hostformat=nohtml&showintro=0&mimetype=plaintext";
/// WebKit refuses rule lists above 150 000 rules.
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
const MAX_RULES: usize = 140_000;

/// Domains that must never be blocked: blocking them breaks sign-in, players
/// or DRM licences on the services Quickwatch supports.
const NEVER_BLOCK: &[&str] = &[
    "akamaihd.net",
    "akamaized.net",
    "cloudfront.net",
    "fastly.net",
    "googleapis.com",
    "gstatic.com",
    "apple.com",
    "icloud.com",
    "microsoft.com",
    "netflix.com",
    "nflxvideo.net",
    "nflxext.com",
    "nflximg.net",
    "nflxso.net",
    "canalplus.com",
    "canal-plus.com",
    "mycanal.fr",
    "francetv.fr",
    "ftven.fr",
    "france.tv",
    "arte.tv",
    "tf1.fr",
    "tf1info.fr",
    "m6.fr",
    "6play.fr",
    "youtube.com",
    "googlevideo.com",
    "ytimg.com",
    "primevideo.com",
    "amazon.com",
    "amazon.fr",
    "media-amazon.com",
    "disneyplus.com",
    "bamgrid.com",
    "dssott.com",
    "hbomax.com",
    "max.com",
    "paramountplus.com",
    "crunchyroll.com",
];

pub struct AdBlock {
    domains: RwLock<Arc<HashSet<String>>>,
    /// Changes whenever the list changes (identifies the compiled rule list).
    version: RwLock<String>,
    cache: PathBuf,
}

pub fn parse_list(text: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with('!') || line.starts_with('[') {
            continue;
        }
        // EasyList: only pure domain rules ("||ads.example.com^", optionally
        // "$third-party"); element hiding, paths and exceptions are skipped.
        let domain = if let Some(rest) = line.strip_prefix("||") {
            let Some(end) = rest.find('^') else { continue };
            let options = &rest[end + 1..];
            if !(options.is_empty() || options == "$third-party") {
                continue;
            }
            &rest[..end]
        } else if line.contains(['/', '$', '*', '#', '@', '|', '^', ' ']) {
            continue;
        } else {
            line
        };
        let domain = domain.trim_start_matches("www.").to_ascii_lowercase();
        let valid = domain.len() <= 253
            && domain.contains('.')
            && domain.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
            && !domain.starts_with('.')
            && !domain.ends_with('.');
        if valid && !protected(&domain) {
            out.insert(domain);
        }
    }
    out
}

/// A list entry is dropped when blocking it would block a protected domain
/// (the domain itself or one of its parents). Ad subdomains of protected
/// domains (imasdk.googleapis.com, ads.ftven.fr...) stay blocked.
fn protected(domain: &str) -> bool {
    NEVER_BLOCK.iter().any(|keep| domain == *keep || keep.ends_with(&format!(".{domain}")))
}

/// Is this host (or one of its parent domains) on the list?
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub fn host_blocked(domains: &HashSet<String>, host: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    let mut rest = host.as_str();
    loop {
        if domains.contains(rest) {
            return true;
        }
        match rest.find('.') {
            Some(dot) if rest[dot + 1..].contains('.') => rest = &rest[dot + 1..],
            _ => return false,
        }
    }
}

/// Is `host` one of the service's own domains (never blocked)?
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
pub fn first_party(hosts: &[String], host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    hosts.iter().any(|h| host == *h || host.ends_with(&format!(".{h}")))
}

fn fingerprint(domains: &HashSet<String>) -> String {
    // Order-independent FNV-1a over the domains.
    let mut acc: u64 = domains.len() as u64;
    for domain in domains {
        let mut h: u64 = 0xcbf29ce484222325;
        for b in domain.bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        acc ^= h;
    }
    format!("{acc:016x}")
}

/// WebKit content rule list (JSON) for these domains.
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
pub fn webkit_rules(domains: &HashSet<String>) -> String {
    let mut sorted: Vec<&String> = domains.iter().collect();
    sorted.sort();
    let mut out = String::with_capacity(domains.len() * 90);
    out.push('[');
    for (i, domain) in sorted.into_iter().take(MAX_RULES).enumerate() {
        if i > 0 {
            out.push(',');
        }
        let escaped = domain.replace('.', "\\\\.");
        out.push_str(&format!(
            r#"{{"trigger":{{"url-filter":"^[^:]+://+([^:/]+\\.)?{escaped}[:/]","load-type":["third-party"]}},"action":{{"type":"block"}}}}"#
        ));
    }
    out.push(']');
    out
}

impl AdBlock {
    pub fn new(data_dir: PathBuf) -> Self {
        let cache = data_dir.join(CACHE_FILE);
        let text = std::fs::read_to_string(&cache).unwrap_or_else(|_| BUNDLED.to_string());
        let mut domains = parse_list(&text);
        if domains.len() < 1000 {
            domains = parse_list(BUNDLED);
        }
        domains.extend(parse_list(EXTRA));
        let version = fingerprint(&domains);
        Self { domains: RwLock::new(Arc::new(domains)), version: RwLock::new(version), cache }
    }

    pub fn domains(&self) -> Arc<HashSet<String>> {
        self.domains.read().clone()
    }

    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn version(&self) -> String {
        self.version.read().clone()
    }

    pub fn count(&self) -> usize {
        self.domains.read().len()
    }

    /// Download fresh lists once a week; the new list applies to services
    /// opened afterwards.
    pub fn spawn_refresh(self: &Arc<Self>, app: AppHandle) {
        let this = self.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_secs(60)).await;
            loop {
                let age = std::fs::metadata(&this.cache)
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| SystemTime::now().duration_since(t).ok());
                if age.map(|a| a > REFRESH_EVERY).unwrap_or(true) {
                    match this.refresh().await {
                        Ok(n) => {
                            log::info!("ad block list refreshed: {n} domains");
                            #[cfg(target_os = "macos")]
                            macos::compile(&app, &this);
                        }
                        Err(error) => log::warn!("ad block list refresh failed: {error}"),
                    }
                }
                let _ = &app;
                tokio::time::sleep(Duration::from_secs(24 * 3600)).await;
            }
        });
    }

    async fn refresh(&self) -> Result<usize, String> {
        let http = reqwest::Client::builder()
            .user_agent(concat!("Quickwatch/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(60))
            .build()
            .map_err(|e| e.to_string())?;
        let mut text = String::new();
        for url in [EASYLIST, PETER_LOWE] {
            let response = http.get(url).send().await.map_err(|e| e.to_string())?;
            if !response.status().is_success() {
                return Err(format!("{url} answered {}", response.status()));
            }
            text.push_str(&response.text().await.map_err(|e| e.to_string())?);
            text.push('\n');
        }
        let mut domains = parse_list(&text);
        if domains.len() < 5000 {
            return Err(format!("only {} domains read, keeping the previous list", domains.len()));
        }
        let mut sorted: Vec<&String> = domains.iter().collect();
        sorted.sort();
        let body = sorted.iter().map(|d| d.as_str()).collect::<Vec<_>>().join("\n");
        crate::store::write_atomic(&self.cache, body.as_bytes()).map_err(|e| e.to_string())?;
        domains.extend(parse_list(EXTRA));
        let count = domains.len();
        *self.version.write() = fingerprint(&domains);
        *self.domains.write() = Arc::new(domains);
        Ok(count)
    }
}

/// Called once per service webview, right after it is created and before
/// its first page loads.
pub fn attach(app: &AppHandle, webview: &tauri::Webview, provider_hosts: Vec<String>) {
    let adblock = app.state::<Arc<AdBlock>>().inner().clone();
    #[cfg(target_os = "macos")]
    {
        let _ = provider_hosts;
        macos::attach(app, webview, &adblock);
    }
    #[cfg(windows)]
    windows::attach(webview, adblock, provider_hosts);
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (app, webview, provider_hosts, adblock);
    }
}

#[cfg(target_os = "macos")]
pub mod macos {
    use std::cell::RefCell;
    use std::sync::Arc;

    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::MainThreadMarker;
    use objc2_foundation::{NSError, NSString};
    use objc2_web_kit::{WKContentRuleList, WKContentRuleListStore, WKWebView};
    use tauri::{AppHandle, Manager};

    use super::AdBlock;

    thread_local! {
        /// (list version, compiled list) — WebKit objects live on the main thread.
        static RULES: RefCell<Option<(String, Retained<WKContentRuleList>)>> = const { RefCell::new(None) };
        static PENDING: RefCell<Vec<Retained<WKWebView>>> = const { RefCell::new(Vec::new()) };
        static COMPILING: RefCell<Option<String>> = const { RefCell::new(None) };
    }

    fn add_to(webview: &WKWebView, list: &WKContentRuleList) {
        unsafe { webview.configuration().userContentController().addContentRuleList(list) };
    }

    pub fn attach(app: &AppHandle, webview: &tauri::Webview, adblock: &Arc<AdBlock>) {
        let version = adblock.version();
        let app2 = app.clone();
        let adblock2 = adblock.clone();
        let _ = webview.with_webview(move |platform| {
            let ptr = platform.inner() as *mut WKWebView;
            let Some(view) = (unsafe { Retained::retain(ptr) }) else { return };
            let ready = RULES.with(|r| r.borrow().as_ref().filter(|(v, _)| *v == version).map(|(_, l)| l.clone()));
            match ready {
                Some(list) => add_to(&view, &list),
                None => {
                    PENDING.with(|p| p.borrow_mut().push(view));
                    compile(&app2, &adblock2);
                }
            }
        });
    }

    /// Look the list up in WebKit's cache, or compile it (a few seconds, once).
    pub fn compile(app: &AppHandle, adblock: &Arc<AdBlock>) {
        let adblock = adblock.clone();
        let app2 = app.clone();
        let _ = app.run_on_main_thread(move || {
            let version = adblock.version();
            let busy = COMPILING.with(|c| c.borrow().as_deref() == Some(version.as_str()));
            if busy || RULES.with(|r| r.borrow().as_ref().map(|(v, _)| *v == version).unwrap_or(false)) {
                return;
            }
            COMPILING.with(|c| *c.borrow_mut() = Some(version.clone()));
            let mtm = MainThreadMarker::new().expect("main thread");
            let Some(store) = (unsafe { WKContentRuleListStore::defaultStore(mtm) }) else { return };
            let identifier = NSString::from_str(&format!("quickwatch-ads-{version}"));
            let store2 = store.clone();
            let identifier2 = identifier.clone();
            let domains = adblock.domains();
            let version2 = version.clone();
            let store3 = store.clone();
            let current = format!("quickwatch-ads-{version}");
            let done = RcBlock::new(move |list: *mut WKContentRuleList, error: *mut NSError| {
                COMPILING.with(|c| *c.borrow_mut() = None);
                if let Some(list) = unsafe { Retained::retain(list) } {
                    remove_old(&store3, &current);
                    RULES.with(|r| *r.borrow_mut() = Some((version2.clone(), list.clone())));
                    let waiting = PENDING.with(|p| std::mem::take(&mut *p.borrow_mut()));
                    for view in waiting {
                        add_to(&view, &list);
                        // The first page loaded without rules: load it again.
                        unsafe { view.reload() };
                    }
                } else if !error.is_null() {
                    let message = unsafe { (*error).localizedDescription() };
                    log::warn!("ad block rules could not be compiled: {message}");
                }
            });
            let compile_block = RcBlock::new(move |found: *mut WKContentRuleList, _error: *mut NSError| {
                if !found.is_null() {
                    done.call((found, std::ptr::null_mut()));
                    return;
                }
                let json = NSString::from_str(&super::webkit_rules(&domains));
                unsafe {
                    store2.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(
                        Some(&identifier2),
                        Some(&json),
                        Some(&done),
                    )
                };
            });
            unsafe { store.lookUpContentRuleListForIdentifier_completionHandler(Some(&identifier), Some(&compile_block)) };
            let _ = &app2;
        });
    }

    /// Delete rule lists from previous list versions (about 20 MB each).
    fn remove_old(store: &Retained<WKContentRuleListStore>, current: &str) {
        let store2 = store.clone();
        let current = current.to_string();
        let block = RcBlock::new(move |ids: *mut objc2_foundation::NSArray<NSString>| {
            let Some(ids) = (unsafe { Retained::retain(ids) }) else { return };
            for id in ids.iter() {
                let name = id.to_string();
                if name.starts_with("quickwatch-ads-") && name != current {
                    let noop = RcBlock::new(|_: *mut NSError| {});
                    unsafe { store2.removeContentRuleListForIdentifier_completionHandler(Some(&id), Some(&noop)) };
                }
            }
        });
        unsafe { store.getAvailableContentRuleListIdentifiers(Some(&block)) };
    }

    #[allow(dead_code)]
    pub fn is_ready(app: &AppHandle) -> bool {
        let _ = app.state::<Arc<AdBlock>>();
        RULES.with(|r| r.borrow().is_some())
    }
}

#[cfg(windows)]
mod windows {
    use std::sync::Arc;

    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2_22, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
    };
    use webview2_com::{take_pwstr, WebResourceRequestedEventHandler};
    use windows_core::{Interface, HSTRING, PWSTR};

    use super::{first_party, host_blocked, AdBlock};

    pub fn attach(webview: &tauri::Webview, adblock: Arc<AdBlock>, provider_hosts: Vec<String>) {
        let _ = webview.with_webview(move |platform| unsafe {
            let controller = platform.controller();
            let environment = platform.environment();
            let Ok(core) = controller.CoreWebView2() else { return };
            let filter = HSTRING::from("*");
            // Newer runtimes also report requests from iframes and workers.
            let added = core
                .cast::<ICoreWebView2_22>()
                .and_then(|core22| {
                    core22.AddWebResourceRequestedFilterWithRequestSourceKinds(
                        &filter,
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                        COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
                    )
                })
                .is_ok();
            if !added && core.AddWebResourceRequestedFilter(&filter, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL).is_err() {
                return;
            }
            let handler = WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let request = args.Request()?;
                let mut raw = PWSTR::null();
                request.Uri(&mut raw)?;
                let uri = take_pwstr(raw);
                let Ok(url) = url::Url::parse(&uri) else { return Ok(()) };
                if !matches!(url.scheme(), "http" | "https") {
                    return Ok(());
                }
                let Some(host) = url.host_str() else { return Ok(()) };
                if first_party(&provider_hosts, host) || !host_blocked(&adblock.domains(), host) {
                    return Ok(());
                }
                let response = environment.CreateWebResourceResponse(
                    None,
                    403,
                    &HSTRING::from("Blocked"),
                    &HSTRING::from("Content-Type: text/plain"),
                )?;
                args.SetResponse(&response)?;
                Ok(())
            }));
            let mut token = Default::default();
            let _ = core.add_WebResourceRequested(&handler, &mut token);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_easylist_and_hosts_formats() {
        let list = parse_list(
            "! comment\n||doubleclick.net^\n||ads.example.com^$third-party\n||x.com^$script\n||a.com/path^\n##.banner\n@@||good.com^\nadserver.example.org\n# hash comment\n||netflix.com^\n||fwmrm.net^",
        );
        assert!(list.contains("doubleclick.net"));
        assert!(list.contains("ads.example.com"));
        assert!(list.contains("adserver.example.org"));
        assert!(list.contains("fwmrm.net"));
        assert!(!list.contains("x.com"), "rules with other options are skipped");
        assert!(!list.contains("good.com"), "exceptions are not blocks");
        assert!(!list.contains("netflix.com"), "service domains are never blocked");
        let sub = parse_list("||imasdk.googleapis.com^\n||googleapis.com^\n||com^");
        assert!(sub.contains("imasdk.googleapis.com"), "ad subdomains of protected domains stay");
        assert!(!sub.contains("googleapis.com"));
    }

    #[test]
    fn matches_subdomains_only_on_label_boundaries() {
        let list: HashSet<String> = ["doubleclick.net".to_string(), "ads.ftven.fr".to_string()].into();
        assert!(host_blocked(&list, "pubads.g.doubleclick.net"));
        assert!(host_blocked(&list, "doubleclick.net"));
        assert!(!host_blocked(&list, "notdoubleclick.net"));
        assert!(!host_blocked(&list, "ftven.fr"));
        assert!(host_blocked(&list, "x.ads.ftven.fr"));
        assert!(first_party(&["france.tv".into()], "www.france.tv"));
        assert!(!first_party(&["france.tv".into()], "notfrance.tv"));
    }

    #[test]
    fn bundled_list_is_large_and_valid_webkit_json() {
        let list = parse_list(BUNDLED);
        assert!(list.len() > 30_000, "bundled list has {} domains", list.len());
        let extra = parse_list(EXTRA);
        assert!(!extra.is_empty());
        let small: HashSet<String> = ["doubleclick.net".to_string(), "fwmrm.net".to_string()].into();
        let json: serde_json::Value = serde_json::from_str(&webkit_rules(&small)).expect("valid JSON");
        let filter = json[0]["trigger"]["url-filter"].as_str().unwrap();
        assert_eq!(filter, r"^[^:]+://+([^:/]+\.)?doubleclick\.net[:/]");
        assert_eq!(json.as_array().unwrap().len(), 2);
    }
}
