//! SMB network shares (NAS, another computer).
//!
//! - macOS: mounted with NetFS (the framework Finder uses), without any
//!   window, under /Volumes; an already mounted share is reused.
//! - Windows: connected with WNetAddConnection2 (like "net use"), then read
//!   through its \\server\share path.
//!
//! Browsing only lists folders and playable files, and never leaves the
//! share's root folder.

use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Share {
    /// Host name or IP address, e.g. "nas.local" or "192.168.1.20".
    pub server: String,
    /// Share name, e.g. "Video".
    pub share: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub name: String,
    /// Path relative to the share root, with "/" separators.
    pub path: String,
    pub dir: bool,
    pub size: u64,
    pub modified: u64,
}

pub const VIDEO_EXTENSIONS: &[&str] =
    &["mp4", "m4v", "mov", "mkv", "webm", "avi", "ts", "m2ts", "mts", "wmv", "mpg", "mpeg", "flv", "ogv", "iso"];

fn valid_name(value: &str, what: &str) -> Result<(), String> {
    let ok = !value.is_empty()
        && value.len() <= 255
        && !value.chars().any(|c| matches!(c, '/' | '\\' | '\0' | '\n' | '\r') || c.is_control());
    if ok {
        Ok(())
    } else {
        Err(format!("invalid {what}"))
    }
}

impl Share {
    fn validate(&self) -> Result<(), String> {
        valid_name(&self.server, "server")?;
        valid_name(&self.share, "share name")?;
        if self.server.contains(char::is_whitespace) {
            return Err("invalid server".into());
        }
        Ok(())
    }
}

/// Join a relative path to the root without ever leaving it.
pub fn inside(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let mut out = root.to_path_buf();
    for part in Path::new(relative.trim_start_matches(['/', '\\'])).components() {
        match part {
            Component::Normal(name) => out.push(name),
            Component::CurDir => {}
            _ => return Err("invalid path".into()),
        }
    }
    Ok(out)
}

pub fn list(root: &Path, relative: &str) -> Result<Vec<Entry>, String> {
    let dir = inside(root, relative)?;
    let mut entries = Vec::new();
    for item in std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let Ok(item) = item else { continue };
        let name = item.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name.starts_with('$') || name == "@eaDir" || name == "#recycle" {
            continue;
        }
        let Ok(meta) = item.metadata() else { continue };
        let is_dir = meta.is_dir();
        let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
        if !is_dir && !VIDEO_EXTENSIONS.contains(&ext.as_str()) {
            continue;
        }
        let rel = if relative.trim_matches(['/', '\\']).is_empty() {
            name.clone()
        } else {
            format!("{}/{}", relative.trim_matches(['/', '\\']).replace('\\', "/"), name)
        };
        let modified = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        entries.push(Entry { name, path: rel, dir: is_dir, size: if is_dir { 0 } else { meta.len() }, modified });
    }
    entries.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| natural_key(&a.name).cmp(&natural_key(&b.name))));
    Ok(entries)
}

/// "Episode 2" before "Episode 10".
fn natural_key(name: &str) -> Vec<(u8, u64, String)> {
    let mut out = Vec::new();
    let mut digits = String::new();
    let mut text = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_digit() {
            if !text.is_empty() {
                out.push((1, 0, std::mem::take(&mut text)));
            }
            digits.push(c);
        } else {
            if !digits.is_empty() {
                out.push((0, digits.parse().unwrap_or(u64::MAX), String::new()));
                digits.clear();
            }
            text.push(c);
        }
    }
    if !digits.is_empty() {
        out.push((0, digits.parse().unwrap_or(u64::MAX), String::new()));
    }
    if !text.is_empty() {
        out.push((1, 0, text));
    }
    out
}

#[cfg(target_os = "macos")]
mod platform {
    use std::ffi::c_void;
    use std::path::PathBuf;

    use core_foundation::array::{CFArray, CFArrayRef};
    use core_foundation::base::{CFType, TCFType};
    use core_foundation::dictionary::CFMutableDictionary;
    use core_foundation::string::CFString;
    use core_foundation::url::{CFURLCreateWithString, CFURLRef, CFURL};

    use super::Share;

    #[link(name = "NetFS", kind = "framework")]
    extern "C" {
        fn NetFSMountURLSync(
            url: CFURLRef,
            mountpath: CFURLRef,
            user: *const c_void,
            passwd: *const c_void,
            open_options: *const c_void,
            mount_options: *const c_void,
            mountpoints: *mut CFArrayRef,
        ) -> i32;
    }

    /// Mounted shares, from the system mount table: (server, share, mount point).
    fn mounted() -> Vec<(String, String, PathBuf)> {
        let Ok(output) = std::process::Command::new("/sbin/mount").output() else { return Vec::new() };
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter(|line| line.contains("(smbfs"))
            .filter_map(|line| {
                // //user@server/share on /Volumes/share (smbfs, ...)
                let (source, rest) = line.split_once(" on ")?;
                let (mount_point, _) = rest.rsplit_once(" (")?;
                let source = source.trim_start_matches("//");
                let source = source.rsplit_once('@').map(|(_, s)| s).unwrap_or(source);
                let (server, share) = source.split_once('/')?;
                let share = percent_encoding::percent_decode_str(share).decode_utf8_lossy().to_string();
                Some((server.to_ascii_lowercase(), share, PathBuf::from(mount_point)))
            })
            .collect()
    }

    /// "BestNAS", "bestnas.local" and "BestNAS._smb._tcp.local" are the same machine.
    pub(super) fn same_server(a: &str, b: &str) -> bool {
        let first = |s: &str| s.split('.').next().unwrap_or("").to_ascii_lowercase();
        let is_ip = |s: &str| s.parse::<std::net::IpAddr>().is_ok();
        if is_ip(a) || is_ip(b) {
            return a.eq_ignore_ascii_case(b);
        }
        first(a) == first(b)
    }

    fn find_mounted(share: &Share) -> Option<PathBuf> {
        mounted()
            .into_iter()
            .find(|(server, name, _)| same_server(server, &share.server) && name.eq_ignore_ascii_case(&share.share))
            .map(|(_, _, point)| point)
    }

    pub fn connect(share: &Share) -> Result<PathBuf, String> {
        if let Some(point) = find_mounted(share) {
            return Ok(point);
        }
        // Build the URL by hand: CFURL::from_path would treat it as a file path.
        let encoded = percent_encoding::utf8_percent_encode(&share.share, percent_encoding::NON_ALPHANUMERIC).to_string();
        let text = format!("smb://{}/{}", share.server, encoded);
        url::Url::parse(&text).map_err(|_| "invalid server or share name".to_string())?;
        let cf_text = CFString::new(&text);
        let raw = unsafe { CFURLCreateWithString(std::ptr::null(), cf_text.as_concrete_TypeRef(), std::ptr::null()) };
        if raw.is_null() {
            return Err("invalid share address".into());
        }
        let url = unsafe { CFURL::wrap_under_create_rule(raw) };

        // Never show a login window: wrong credentials come back as an error.
        let mut open: CFMutableDictionary<CFString, CFType> = CFMutableDictionary::new();
        open.set(CFString::new("UIOption"), CFString::new("NoUI").as_CFType());
        let guest = share.username.trim().is_empty();
        if guest {
            open.set(CFString::new("Guest"), core_foundation::boolean::CFBoolean::true_value().as_CFType());
        }
        let user = CFString::new(share.username.trim());
        let pass = CFString::new(&share.password);
        let mut points: CFArrayRef = std::ptr::null();
        let status = unsafe {
            NetFSMountURLSync(
                url.as_concrete_TypeRef(),
                std::ptr::null(),
                if guest { std::ptr::null() } else { user.as_concrete_TypeRef() as *const c_void },
                if guest { std::ptr::null() } else { pass.as_concrete_TypeRef() as *const c_void },
                open.as_concrete_TypeRef() as *const c_void,
                std::ptr::null(),
                &mut points,
            )
        };
        if status == 0 && !points.is_null() {
            let array: CFArray<CFString> = unsafe { CFArray::wrap_under_create_rule(points) };
            if let Some(first) = array.iter().next() {
                return Ok(PathBuf::from(first.to_string()));
            }
        }
        // 17 = already mounted (EEXIST): look it up again.
        if let Some(point) = find_mounted(share) {
            return Ok(point);
        }
        Err(match status {
            2 | 64 | 65 => format!("{} cannot be reached", share.server),
            13 | 80 | -6003 | -5045 => "the user name or password was refused".into(),
            other => format!("the share could not be opened (error {other})"),
        })
    }

    pub fn disconnect(mount_point: &std::path::Path) {
        let _ = std::process::Command::new("/sbin/umount").arg(mount_point).status();
    }
}

#[cfg(windows)]
mod platform {
    use std::path::{Path, PathBuf};

    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::NetworkManagement::WNet::{
        WNetAddConnection2W, WNetCancelConnection2W, CONNECT_TEMPORARY, NETRESOURCEW, RESOURCETYPE_DISK,
    };

    use super::Share;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn connect(share: &Share) -> Result<PathBuf, String> {
        let remote = format!("\\\\{}\\{}", share.server, share.share);
        let path = PathBuf::from(&remote);
        // Already reachable (open session or same credentials): use it.
        if std::fs::read_dir(&path).is_ok() {
            return Ok(path);
        }
        let mut remote_w = wide(&remote);
        let resource = NETRESOURCEW {
            dwType: RESOURCETYPE_DISK,
            lpRemoteName: PWSTR(remote_w.as_mut_ptr()),
            ..Default::default()
        };
        let user = wide(share.username.trim());
        let pass = wide(&share.password);
        let guest = share.username.trim().is_empty();
        let code = unsafe {
            WNetAddConnection2W(
                &resource,
                if guest { PCWSTR::null() } else { PCWSTR(pass.as_ptr()) },
                if guest { PCWSTR::null() } else { PCWSTR(user.as_ptr()) },
                CONNECT_TEMPORARY,
            )
        };
        match code.0 {
            0 | 85 | 1202 => Ok(path),
            53 | 67 | 1222 => Err(format!("{} cannot be reached", share.server)),
            86 | 1326 => Err("the user name or password was refused".into()),
            1219 => Err("Windows is already connected to this server with another user name; disconnect it first (net use) or use the same account".into()),
            other => Err(format!("the share could not be opened (error {other})")),
        }
    }

    pub fn disconnect(path: &Path) {
        let name = wide(&path.to_string_lossy());
        unsafe {
            let _ = WNetCancelConnection2W(PCWSTR(name.as_ptr()), Default::default(), false);
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    use std::path::{Path, PathBuf};

    use super::Share;

    pub fn connect(_share: &Share) -> Result<PathBuf, String> {
        Err("network shares are available on macOS and Windows".into())
    }

    pub fn disconnect(_path: &Path) {}
}

pub fn connect(share: &Share) -> Result<PathBuf, String> {
    share.validate()?;
    platform::connect(share)
}

pub fn disconnect(path: &Path) {
    platform::disconnect(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_never_leave_the_share() {
        let root = Path::new("/Volumes/Video");
        assert_eq!(inside(root, "Films/Dune.mkv").unwrap(), Path::new("/Volumes/Video/Films/Dune.mkv"));
        assert_eq!(inside(root, "/Films").unwrap(), Path::new("/Volumes/Video/Films"));
        assert!(inside(root, "../etc/passwd").is_err());
        assert!(inside(root, "Films/../../etc").is_err());
    }

    #[test]
    fn lists_folders_and_videos_in_natural_order() {
        let dir = std::env::temp_dir().join(format!("qw-smb-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Series")).unwrap();
        for name in ["Episode 10.mkv", "Episode 2.mkv", "notes.txt", ".hidden.mp4", "Film.MP4"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        let names: Vec<String> = list(&dir, "").unwrap().into_iter().map(|e| e.name).collect();
        assert_eq!(names, vec!["Series", "Episode 2.mkv", "Episode 10.mkv", "Film.MP4"]);
        assert!(list(&dir, "..").is_err());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn server_names_match_like_finder() {
        use super::platform::same_server;
        assert!(same_server("bestnas._smb._tcp.local", "BestNAS"));
        assert!(same_server("bestnas._smb._tcp.local", "BestNAS.local"));
        assert!(!same_server("bestnas.local", "otherbox.local"));
        assert!(same_server("192.168.1.20", "192.168.1.20"));
        assert!(!same_server("192.168.1.20", "192.168.1.21"));
    }

    /// QW_SMB_SERVER=BestNAS QW_SMB_SHARE=Videos cargo test smb_live -- --ignored
    #[test]
    #[ignore]
    fn smb_live() {
        let share = Share {
            server: std::env::var("QW_SMB_SERVER").unwrap(),
            share: std::env::var("QW_SMB_SHARE").unwrap(),
            username: std::env::var("QW_SMB_USER").unwrap_or_default(),
            password: std::env::var("QW_SMB_PASSWORD").unwrap_or_default(),
        };
        let root = connect(&share).unwrap();
        let entries = list(&root, "").unwrap();
        println!("root {} -> {} entries", root.display(), entries.len());
        for e in entries.iter().take(8) {
            println!("  {} {} {}", if e.dir { "D" } else { "F" }, e.path, e.size);
        }
    }

    #[test]
    fn rejects_bad_names() {
        let bad = Share { server: "nas.local".into(), share: "a/b".into(), username: String::new(), password: String::new() };
        assert!(connect(&bad).is_err());
        let bad = Share { server: "nas local".into(), share: "Video".into(), username: String::new(), password: String::new() };
        assert!(connect(&bad).is_err());
    }
}
