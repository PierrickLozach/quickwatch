//! WebCrypto master key without the keychain (macOS).
//!
//! WebKit encrypts the keys that sites store with WebCrypto (Netflix does)
//! with a "master key". By default it keeps that key in the login keychain,
//! and macOS ties keychain access for apps without an Apple Team ID to the
//! exact build: after every update macOS asks for the password again.
//!
//! WebKit lets the app supply the key instead (navigation delegate method
//! `_webCryptoMasterKeyForWebView:`). Quickwatch keeps it in a file that only
//! the user can read, in its own data folder. The first time, the existing
//! keychain key is copied over if macOS hands it out without asking, so
//! nothing stored by the services is lost.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const KEY_FILE: &str = "webcrypto-master.key";
const KEY_SIZE: usize = 16;

static MASTER_KEY: OnceLock<Vec<u8>> = OnceLock::new();

fn random_key() -> Vec<u8> {
    let mut key = vec![0u8; KEY_SIZE];
    let mut file = std::fs::File::open("/dev/urandom").expect("/dev/urandom");
    std::io::Read::read_exact(&mut file, &mut key).expect("random bytes");
    key
}

fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let tmp = path.with_extension("tmp");
    {
        let mut file = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    std::fs::rename(&tmp, path)
}

pub fn load_or_create(dir: &Path, bundle_id: &str) -> Vec<u8> {
    let path: PathBuf = dir.join(KEY_FILE);
    if let Ok(bytes) = std::fs::read(&path) {
        if bytes.len() == KEY_SIZE {
            return bytes;
        }
    }
    let key = keychain::existing_key_without_prompt(bundle_id).unwrap_or_else(random_key);
    if let Err(error) = write_private(&path, &key) {
        log::warn!("could not save the WebCrypto key: {error}");
    }
    key
}

/// Load the key once at startup.
pub fn load(dir: &Path, bundle_id: &str) {
    let key = load_or_create(dir, bundle_id);
    let _ = MASTER_KEY.set(key);
}

static METHOD_ADDED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Teach WebKit's navigation delegate class to hand out Quickwatch's key.
/// Must run before a service webview is created (WebKit checks the delegate's
/// methods when the delegate is set). wry registers the class with the first
/// webview, so this is called before each service webview; it only acts once.
pub fn ensure_installed() {
    if METHOD_ADDED.load(std::sync::atomic::Ordering::SeqCst) || MASTER_KEY.get().is_none() {
        return;
    }
    if add_delegate_method() {
        METHOD_ADDED.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

fn add_delegate_method() -> bool {
    use objc2::runtime::{AnyClass, AnyObject, Sel};
    use objc2::sel;

    unsafe extern "C-unwind" fn master_key(_this: *mut AnyObject, _cmd: Sel, _webview: *mut AnyObject) -> *mut AnyObject {
        let Some(key) = MASTER_KEY.get() else { return std::ptr::null_mut() };
        if std::env::var_os("QW_DEBUG").is_some() {
            eprintln!("[qw] WebCrypto master key served by Quickwatch (keychain not used)");
        }
        let data = objc2_foundation::NSData::with_bytes(key);
        objc2::rc::Retained::autorelease_return(data).cast()
    }

    // objc2 names the class "<module path>::WryNavigationDelegate<version>".
    let found = AnyClass::classes().iter().copied().find(|class| {
        class.name().to_str().map(|name| name.contains("::WryNavigationDelegate") || name == "WryNavigationDelegate").unwrap_or(false)
    });
    let Some(class) = found else {
        eprintln!("[qw] WebKit delegate class not registered yet; WebCrypto key not installed");
        return false;
    };
    let selector = sel!(_webCryptoMasterKeyForWebView:);
    if class.responds_to(selector) {
        return true;
    }
    let imp: unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> *mut AnyObject = master_key;
    let added = unsafe {
        objc2::ffi::class_addMethod(
            class as *const AnyClass as *mut AnyClass,
            selector,
            std::mem::transmute::<_, objc2::runtime::Imp>(imp),
            c"@@:@".as_ptr(),
        )
    };
    if std::env::var_os("QW_DEBUG").is_some() {
        eprintln!("[qw] WebCrypto key method added to WryNavigationDelegate: {}", added.as_bool());
    }
    added.as_bool()
}

mod keychain {
    //! Read the key WebKit stored before, but only if macOS allows it
    //! without showing a password window.
    use std::ffi::c_void;

    #[link(name = "Security", kind = "framework")]
    extern "C" {
        fn SecKeychainSetUserInteractionAllowed(allowed: u8) -> i32;
        fn SecKeychainFindGenericPassword(
            keychain_or_array: *const c_void,
            service_length: u32,
            service: *const u8,
            account_length: u32,
            account: *const u8,
            password_length: *mut u32,
            password_data: *mut *mut c_void,
            item: *mut *mut c_void,
        ) -> i32;
        fn SecKeychainItemFreeContent(attr_list: *mut c_void, data: *mut c_void) -> i32;
    }

    pub fn existing_key_without_prompt(bundle_id: &str) -> Option<Vec<u8>> {
        let account = format!("com.apple.WebKit.WebCrypto.master+{bundle_id}");
        unsafe {
            SecKeychainSetUserInteractionAllowed(0);
            let mut len: u32 = 0;
            let mut data: *mut c_void = std::ptr::null_mut();
            let status = SecKeychainFindGenericPassword(
                std::ptr::null(),
                0,
                std::ptr::null(),
                account.len() as u32,
                account.as_ptr(),
                &mut len,
                &mut data,
                std::ptr::null_mut(),
            );
            SecKeychainSetUserInteractionAllowed(1);
            if status != 0 || data.is_null() {
                log::info!("previous WebCrypto key not readable without a prompt (status {status}); starting a new one");
                return None;
            }
            let stored = std::slice::from_raw_parts(data as *const u8, len as usize).to_vec();
            SecKeychainItemFreeContent(std::ptr::null_mut(), data);
            // WebKit stores the key base64-encoded.
            let text = String::from_utf8(stored).ok()?;
            let key = base64_decode(text.trim())?;
            (key.len() == super::KEY_SIZE).then_some(key)
        }
    }

    fn base64_decode(text: &str) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        let mut buffer = 0u32;
        let mut bits = 0;
        for c in text.bytes() {
            let value = match c {
                b'A'..=b'Z' => c - b'A',
                b'a'..=b'z' => c - b'a' + 26,
                b'0'..=b'9' => c - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                b'=' => break,
                _ => return None,
            } as u32;
            buffer = (buffer << 6) | value;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push((buffer >> bits) as u8);
                buffer &= (1 << bits) - 1;
            }
        }
        Some(out)
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn decodes_base64() {
            assert_eq!(super::base64_decode("AAECAwQFBgcICQoLDA0ODw==").unwrap(), (0u8..16).collect::<Vec<_>>());
            assert!(super::base64_decode("not*base64").is_none());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_file_is_private_and_stable() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("qw-wck-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // A bundle id that has no keychain item: a fresh key is made.
        let first = load_or_create(&dir, "ch.quickwat.test-does-not-exist");
        assert_eq!(first.len(), KEY_SIZE);
        let mode = std::fs::metadata(dir.join(KEY_FILE)).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        assert_eq!(load_or_create(&dir, "ch.quickwat.test-does-not-exist"), first);
    }
}
