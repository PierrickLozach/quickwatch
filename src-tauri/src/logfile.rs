//! A small log file, so problems on a machine without a console (a Windows
//! app has none) leave a trace: <app log dir>/quickwatch.log, kept under
//! 1 MB (the previous file is kept as quickwatch.old.log).
//! With QW_DEBUG set, debug messages are written too.

use std::io::Write;
use std::path::{Path, PathBuf};

use parking_lot::Mutex;

const MAX: u64 = 1024 * 1024;

struct FileLog {
    path: PathBuf,
    file: Mutex<Option<std::fs::File>>,
    level: log::LevelFilter,
}

fn open(path: &Path) -> Option<std::fs::File> {
    if std::fs::metadata(path).map(|m| m.len() > MAX).unwrap_or(false) {
        let _ = std::fs::rename(path, path.with_file_name("quickwatch.old.log"));
    }
    std::fs::OpenOptions::new().create(true).append(true).open(path).ok()
}

fn now() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    // UTC, enough to line events up.
    let (days, rest) = (secs / 86_400, secs % 86_400);
    let (y, m, d) = civil(days as i64);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}Z", rest / 3600, rest % 3600 / 60, rest % 60)
}

/// Days since 1970-01-01 to a calendar date (Howard Hinnant's algorithm).
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

impl log::Log for FileLog {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= self.level && (metadata.target().starts_with("quickwatch") || metadata.level() <= log::Level::Warn)
    }

    fn log(&self, record: &log::Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = format!("{} {:5} {}: {}\n", now(), record.level(), record.target(), record.args());
        if std::env::var_os("QW_DEBUG").is_some() {
            eprint!("{line}");
        }
        let mut file = self.file.lock();
        if file.is_none() {
            *file = open(&self.path);
        }
        if let Some(f) = file.as_mut() {
            let _ = f.write_all(line.as_bytes());
        }
    }

    fn flush(&self) {
        if let Some(f) = self.file.lock().as_mut() {
            let _ = f.flush();
        }
    }
}

/// Start logging to `dir/quickwatch.log`, and log panics there too.
pub fn init(dir: &Path) {
    let _ = std::fs::create_dir_all(dir);
    let path = dir.join("quickwatch.log");
    let level = if std::env::var_os("QW_DEBUG").is_some() { log::LevelFilter::Debug } else { log::LevelFilter::Info };
    let logger = FileLog { file: Mutex::new(open(&path)), path, level };
    if log::set_boxed_logger(Box::new(logger)).is_ok() {
        log::set_max_level(level);
    }
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log::error!(target: "quickwatch", "panic: {info}");
        log::logger().flush();
        previous(info);
    }));
    log::info!(
        target: "quickwatch",
        "Quickwatch {} started ({} {})",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    );
}

#[cfg(test)]
mod tests {
    #[test]
    fn calendar_dates() {
        assert_eq!(super::civil(0), (1970, 1, 1));
        assert_eq!(super::civil(20_454), (2026, 1, 1));
        assert_eq!(super::civil(20_813), (2026, 12, 26));
    }
}
