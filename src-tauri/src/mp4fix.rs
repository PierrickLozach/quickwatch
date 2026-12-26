//! Small repairs of MP4 / MOV files, applied on the fly while they are
//! served to the built-in player (the file on disk is never changed).
//!
//! Some cameras and editors write an empty "sync sample" table (stss with no
//! entry) in the sound track. The MP4 standard reads that as "no sample of
//! this track can start decoding", so after a jump WebKit and Edge's engine
//! go back through the whole file looking for sound, and the video plays
//! silently meanwhile (VLC ignores the table). Renaming that box to "free",
//! the standard type players skip, makes every sound sample a sync sample,
//! which is what such tables mean to say. The box keeps its size, so no
//! offset in the file moves.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use parking_lot::Mutex;

/// Bytes to replace: (absolute offset in the file, new bytes).
pub type Patches = Vec<(u64, [u8; 4])>;

const MAX_MOOV: u64 = 64 * 1024 * 1024;
const CONTAINERS: &[&[u8; 4]] = &[b"moov", b"trak", b"mdia", b"minf", b"stbl", b"edts"];

fn read_header(file: &mut (impl Read + Seek), at: u64, end: u64) -> Option<(u64, [u8; 4], u64)> {
    if at + 8 > end {
        return None;
    }
    file.seek(SeekFrom::Start(at)).ok()?;
    let mut head = [0u8; 16];
    file.read_exact(&mut head[..8]).ok()?;
    let mut size = u32::from_be_bytes(head[..4].try_into().unwrap()) as u64;
    let kind: [u8; 4] = head[4..8].try_into().unwrap();
    let mut header = 8;
    if size == 1 {
        file.read_exact(&mut head[8..16]).ok()?;
        size = u64::from_be_bytes(head[8..16].try_into().unwrap());
        header = 16;
    } else if size == 0 {
        size = end - at;
    }
    if size < header || at + size > end {
        return None;
    }
    Some((size, kind, header))
}

/// Empty stss boxes of every track, as patches to "free".
pub fn find_patches(file: &mut (impl Read + Seek), len: u64) -> Patches {
    let mut patches = Vec::new();
    // Top level: find moov (at the start or the end of the file).
    let mut at = 0;
    let mut moov = None;
    while let Some((size, kind, header)) = read_header(file, at, len) {
        if &kind == b"moov" {
            moov = Some((at + header, at + size));
            break;
        }
        at += size;
    }
    let Some((start, end)) = moov else { return patches };
    if end - start > MAX_MOOV {
        return patches;
    }
    fn walk(file: &mut (impl Read + Seek), start: u64, end: u64, depth: u8, patches: &mut Patches) {
        let mut at = start;
        while let Some((size, kind, header)) = read_header(file, at, end) {
            if &kind == b"stss" && size >= header + 8 {
                // Full box: version/flags (4 bytes) then entry count (4 bytes).
                let mut count = [0u8; 4];
                if file.seek(SeekFrom::Start(at + header + 4)).is_ok() && file.read_exact(&mut count).is_ok() && u32::from_be_bytes(count) == 0 {
                    patches.push((at + 4, *b"free"));
                }
            } else if depth < 8 && CONTAINERS.iter().any(|c| **c == kind) {
                walk(file, at + header, at + size, depth + 1, patches);
            }
            at += size;
        }
    }
    walk(file, start, end, 0, &mut patches);
    patches
}

pub fn is_mp4_family(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref(),
        Some("mp4" | "m4v" | "mov" | "m4a" | "3gp")
    )
}

/// Patches per file, computed once per file version.
#[derive(Default)]
pub struct PatchCache {
    entries: Mutex<HashMap<PathBuf, (u64, Option<SystemTime>, std::sync::Arc<Patches>)>>,
}

impl PatchCache {
    pub fn get(&self, path: &Path, file: &mut std::fs::File) -> std::sync::Arc<Patches> {
        let meta = file.metadata().ok();
        let len = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        let modified = meta.and_then(|m| m.modified().ok());
        if let Some((l, m, p)) = self.entries.lock().get(path) {
            if *l == len && *m == modified {
                return p.clone();
            }
        }
        let patches = std::sync::Arc::new(if is_mp4_family(path) { find_patches(file, len) } else { Vec::new() });
        if std::env::var_os("QW_DEBUG").is_some() && !patches.is_empty() {
            eprintln!("[media] {} empty sync table(s) hidden in {}", patches.len(), path.display());
        }
        self.entries.lock().insert(path.to_path_buf(), (len, modified, patches.clone()));
        patches
    }
}

/// A reader over [pos, pos+limit) of a file that applies the patches.
pub struct Patched<R> {
    inner: R,
    pos: u64,
    patches: std::sync::Arc<Patches>,
}

impl<R: Read> Patched<R> {
    pub fn new(inner: R, pos: u64, patches: std::sync::Arc<Patches>) -> Self {
        Self { inner, pos, patches }
    }
}

impl<R: Read> Read for Patched<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        let (from, to) = (self.pos, self.pos + n as u64);
        for (offset, bytes) in self.patches.iter() {
            for (i, b) in bytes.iter().enumerate() {
                let at = offset + i as u64;
                if at >= from && at < to {
                    buf[(at - from) as usize] = *b;
                }
            }
        }
        self.pos = to;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn boxed(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = ((body.len() + 8) as u32).to_be_bytes().to_vec();
        out.extend_from_slice(kind);
        out.extend_from_slice(body);
        out
    }

    fn stss(entries: &[u32]) -> Vec<u8> {
        let mut body = vec![0, 0, 0, 0];
        body.extend_from_slice(&(entries.len() as u32).to_be_bytes());
        for e in entries {
            body.extend_from_slice(&e.to_be_bytes());
        }
        boxed(b"stss", &body)
    }

    fn track(handler: &[u8; 4], sync: Vec<u8>) -> Vec<u8> {
        let mut hdlr = vec![0u8; 8];
        hdlr.extend_from_slice(handler);
        hdlr.extend_from_slice(&[0u8; 12]);
        let stbl = boxed(b"stbl", &[boxed(b"stsz", &[0u8; 12]), sync].concat());
        let minf = boxed(b"minf", &stbl);
        let mdia = boxed(b"mdia", &[boxed(b"hdlr", &hdlr), minf].concat());
        boxed(b"trak", &mdia)
    }

    /// ftyp, mdat, then moov at the end, like the camera file.
    fn file(video_sync: Vec<u8>, audio_sync: Vec<u8>) -> Vec<u8> {
        let moov = boxed(b"moov", &[track(b"vide", video_sync), track(b"soun", audio_sync)].concat());
        [boxed(b"ftyp", b"mp42\0\0\0\0mp41isom"), boxed(b"mdat", &[7u8; 64]), moov].concat()
    }

    #[test]
    fn hides_only_empty_sync_tables() {
        let data = file(stss(&[1, 31, 61]), stss(&[]));
        let patches = find_patches(&mut Cursor::new(&data), data.len() as u64);
        assert_eq!(patches.len(), 1);
        let (offset, bytes) = patches[0];
        assert_eq!(&data[offset as usize..offset as usize + 4], b"stss");
        assert_eq!(&bytes, b"free");
        // The video track's real table is kept.
        let video = data.windows(4).position(|w| w == b"stss").unwrap() as u64;
        assert_ne!(video, offset);
        // A normal file needs nothing.
        let good = file(stss(&[1, 31]), Vec::new());
        assert!(find_patches(&mut Cursor::new(&good), good.len() as u64).is_empty());
    }

    #[test]
    fn patched_reader_rewrites_inside_any_range() {
        let data = file(stss(&[1]), stss(&[]));
        let patches = std::sync::Arc::new(find_patches(&mut Cursor::new(&data), data.len() as u64));
        let offset = patches[0].0 as usize;
        let mut expected = data.clone();
        expected[offset..offset + 4].copy_from_slice(b"free");
        // Whole file, read in small chunks.
        let mut out = Vec::new();
        let mut reader = Patched::new(Cursor::new(data.clone()), 0, patches.clone());
        let mut chunk = [0u8; 3];
        loop {
            let n = reader.read(&mut chunk).unwrap();
            if n == 0 {
                break;
            }
            out.extend_from_slice(&chunk[..n]);
        }
        assert_eq!(out, expected);
        // A range that starts in the middle of the patched word.
        let from = offset + 2;
        let mut part = Vec::new();
        Patched::new(Cursor::new(data[from..].to_vec()), from as u64, patches).read_to_end(&mut part).unwrap();
        assert_eq!(&part[..2], b"ee");
    }
}

#[cfg(test)]
mod live {
    /// QW_SCAN=/Volumes/Videos cargo test mp4fix_scan -- --ignored --nocapture
    #[test]
    #[ignore]
    fn mp4fix_scan() {
        let root = std::path::PathBuf::from(std::env::var("QW_SCAN").unwrap());
        let (mut total, mut fixed) = (0, 0);
        let mut stack = vec![root];
        while let Some(dir) = stack.pop() {
            let Ok(items) = std::fs::read_dir(&dir) else { continue };
            for item in items.flatten() {
                let path = item.path();
                if path.is_dir() {
                    if !path.file_name().unwrap().to_string_lossy().starts_with(['.', '#', '@']) {
                        stack.push(path);
                    }
                } else if super::is_mp4_family(&path) {
                    let Ok(mut f) = std::fs::File::open(&path) else { continue };
                    total += 1;
                    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
                    let p = super::find_patches(&mut f, len);
                    if !p.is_empty() {
                        fixed += 1;
                        println!("needs fix: {}", path.display());
                    }
                }
            }
        }
        println!("{fixed} of {total} MP4/MOV files have an empty sync table");
    }
}
