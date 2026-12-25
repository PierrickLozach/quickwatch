//! Small JSON document store in the app data folder.
//!
//! The UI owns the shape of each document (settings, library, providers);
//! Rust only validates the name and writes atomically, so a crash or power
//! cut never leaves a half-written file behind.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use parking_lot::Mutex;

pub const DOCUMENTS: &[&str] = &["settings", "library", "providers", "social-cache", "display-log", "sources"];
const MAX_DOCUMENT_BYTES: usize = 8 * 1024 * 1024;

pub struct Store {
    dir: PathBuf,
    lock: Mutex<()>,
}

impl Store {
    pub fn new(dir: PathBuf) -> std::io::Result<Self> {
        fs::create_dir_all(&dir)?;
        Ok(Self { dir, lock: Mutex::new(()) })
    }

    fn path(&self, name: &str) -> Result<PathBuf, String> {
        if !DOCUMENTS.contains(&name) {
            return Err(format!("unknown document {name}"));
        }
        Ok(self.dir.join(format!("{name}.json")))
    }

    pub fn load(&self, name: &str) -> Result<Option<serde_json::Value>, String> {
        let path = self.path(name)?;
        let _guard = self.lock.lock();
        read_json(&path)
    }

    pub fn save(&self, name: &str, value: &serde_json::Value) -> Result<(), String> {
        let path = self.path(name)?;
        let bytes = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
        if bytes.len() > MAX_DOCUMENT_BYTES {
            return Err(format!("{name} is too large ({} bytes)", bytes.len()));
        }
        let _guard = self.lock.lock();
        write_atomic(&path, &bytes).map_err(|e| e.to_string())
    }
}

fn read_json(path: &Path) -> Result<Option<serde_json::Value>, String> {
    match fs::read(path) {
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(value) => Ok(Some(value)),
            Err(error) => {
                // Keep the damaged file for inspection and start fresh.
                let backup = path.with_extension("json.damaged");
                let _ = fs::rename(path, &backup);
                log::warn!("{} was not valid JSON ({error}); moved to {}", path.display(), backup.display());
                Ok(None)
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    {
        // Only the user can read the documents (sources hold passwords).
        #[cfg(unix)]
        let mut file = {
            use std::os::unix::fs::OpenOptionsExt;
            fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?
        };
        #[cfg(not(unix))]
        let mut file = fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("qw-store-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn round_trip_and_unknown_names() {
        let store = Store::new(temp_dir("rt")).unwrap();
        assert_eq!(store.load("settings").unwrap(), None);
        let value = serde_json::json!({"language": "fr", "n": 3});
        store.save("settings", &value).unwrap();
        assert_eq!(store.load("settings").unwrap(), Some(value));
        assert!(store.save("../etc/passwd", &serde_json::json!({})).is_err());
        assert!(store.load("nope").is_err());
    }

    #[test]
    fn damaged_file_is_set_aside() {
        let dir = temp_dir("dmg");
        let store = Store::new(dir.clone()).unwrap();
        fs::write(dir.join("library.json"), b"{not json").unwrap();
        assert_eq!(store.load("library").unwrap(), None);
        assert!(dir.join("library.json.damaged").exists());
    }
}
