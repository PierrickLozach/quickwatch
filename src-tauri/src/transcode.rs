//! On-the-fly conversion for files the web engines cannot play (AVI, MKV,
//! WMV, MPEG-2, sound in AC-3 / DTS...), with FFmpeg when it is installed.
//!
//! The player gets an HLS playlist covering the whole file, cut in 6-second
//! pieces. Each piece is converted when the player asks for it: FFmpeg runs
//! from the piece asked for, ahead of the player, and restarts at the right
//! place after a jump. Pieces always start on a keyframe at an exact multiple
//! of 6 seconds, so pieces from different runs fit together and the player
//! can jump anywhere.
//!
//! Video: H.264 with the hardware encoder (VideoToolbox on macOS) or x264,
//! Media Foundation on Windows. Sound: AAC, up to 5.1.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::Serialize;

pub const SEGMENT: f64 = 6.0;
const WAIT_FOR_SEGMENT: Duration = Duration::from_secs(60);
const IDLE: Duration = Duration::from_secs(60);
/// A jump further than this many pieces ahead of the running conversion restarts it.
const AHEAD: u32 = 3;

#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    File(PathBuf),
    Url { url: String, user_agent: String },
}

impl Input {
    fn arg(&self) -> String {
        match self {
            Input::File(path) => path.to_string_lossy().into_owned(),
            Input::Url { url, .. } => url.clone(),
        }
    }
    fn user_agent(&self) -> Option<&str> {
        match self {
            Input::Url { user_agent, .. } => Some(user_agent),
            Input::File(_) => None,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Probe {
    pub duration: f64,
    pub container: String,
    pub video: Option<String>,
    pub video_profile: Option<String>,
    pub pix_fmt: Option<String>,
    pub interlaced: bool,
    pub video_bitrate: Option<u64>,
    pub audio: Option<String>,
    pub channels: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Encoder {
    VideoToolbox,
    X264,
    MediaFoundation,
}

pub struct Tools {
    ffmpeg: PathBuf,
    ffprobe: PathBuf,
    encoder: Encoder,
}

/// Where FFmpeg usually is, on top of PATH.
fn candidates() -> Vec<PathBuf> {
    let exe = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    let mut out = Vec::new();
    if let Some(p) = std::env::var_os("QW_FFMPEG") {
        out.push(PathBuf::from(p));
    }
    // Shipped next to Quickwatch (possible later).
    if let Ok(me) = std::env::current_exe() {
        if let Some(dir) = me.parent() {
            out.push(dir.join(exe));
        }
    }
    if let Some(path) = std::env::var_os("PATH") {
        out.extend(std::env::split_paths(&path).map(|d| d.join(exe)));
    }
    #[cfg(target_os = "macos")]
    out.extend(["/opt/homebrew/bin/ffmpeg", "/usr/local/bin/ffmpeg", "/opt/local/bin/ffmpeg"].map(PathBuf::from));
    #[cfg(windows)]
    {
        for (var, rest) in [
            ("LOCALAPPDATA", "Microsoft\\WinGet\\Links\\ffmpeg.exe"),
            ("USERPROFILE", "scoop\\shims\\ffmpeg.exe"),
            ("ProgramData", "chocolatey\\bin\\ffmpeg.exe"),
            ("ProgramFiles", "ffmpeg\\bin\\ffmpeg.exe"),
        ] {
            if let Some(base) = std::env::var_os(var) {
                out.push(PathBuf::from(base).join(rest));
            }
        }
        out.push(PathBuf::from("C:\\ffmpeg\\bin\\ffmpeg.exe"));
    }
    out
}

fn quiet(command: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No console window flashing for each run.
        command.creation_flags(0x0800_0000);
    }
    command.stdin(Stdio::null())
}

fn find_tools() -> Option<Tools> {
    let ffmpeg = candidates().into_iter().find(|p| p.is_file())?;
    let probe_name = if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" };
    let ffprobe = ffmpeg.with_file_name(probe_name);
    if !ffprobe.is_file() {
        return None;
    }
    let encoders = quiet(Command::new(&ffmpeg).args(["-hide_banner", "-encoders"])).output().ok()?;
    let list = String::from_utf8_lossy(&encoders.stdout).into_owned();
    let has = |name: &str| list.lines().any(|l| l.split_whitespace().nth(1) == Some(name));
    let encoder = if cfg!(target_os = "macos") && has("h264_videotoolbox") {
        Encoder::VideoToolbox
    } else if has("libx264") {
        Encoder::X264
    } else if cfg!(windows) && has("h264_mf") {
        Encoder::MediaFoundation
    } else {
        return None;
    };
    if !has("aac") {
        return None;
    }
    Some(Tools { ffmpeg, ffprobe, encoder })
}

pub fn parse_probe(json: &serde_json::Value) -> Probe {
    let mut out = Probe::default();
    let format = &json["format"];
    out.container = format["format_name"].as_str().unwrap_or("").to_string();
    out.duration = format["duration"].as_str().and_then(|d| d.parse().ok()).unwrap_or(0.0);
    for stream in json["streams"].as_array().into_iter().flatten() {
        let codec = stream["codec_name"].as_str().map(str::to_string);
        // Cover pictures in music files are "video" streams: skip them.
        if stream["disposition"]["attached_pic"].as_i64() == Some(1) {
            continue;
        }
        match stream["codec_type"].as_str() {
            Some("video") if out.video.is_none() => {
                out.video = codec;
                out.video_profile = stream["profile"].as_str().map(str::to_string);
                out.pix_fmt = stream["pix_fmt"].as_str().map(str::to_string);
                out.interlaced = matches!(stream["field_order"].as_str(), Some("tt" | "bb" | "tb" | "bt"));
                out.video_bitrate = stream["bit_rate"].as_str().and_then(|b| b.parse().ok());
                if out.duration <= 0.0 {
                    out.duration = stream["duration"].as_str().and_then(|d| d.parse().ok()).unwrap_or(0.0);
                }
            }
            Some("audio") if out.audio.is_none() => {
                out.audio = codec;
                out.channels = stream["channels"].as_u64().unwrap_or(2) as u32;
            }
            _ => {}
        }
    }
    out
}

/// Can Safari's (macOS) or Edge's (Windows) engine play this file as it is?
pub fn plays_natively(probe: &Probe, ext: &str) -> bool {
    let ext = ext.to_ascii_lowercase();
    let mp4 = matches!(ext.as_str(), "mp4" | "m4v" | "mov");
    let webm = ext == "webm";
    if !(mp4 || webm) {
        return false;
    }
    let eight_bit = probe.pix_fmt.as_deref().map(|p| !p.contains("10") && !p.contains("12")).unwrap_or(true);
    let video_ok = match probe.video.as_deref() {
        None => true,
        Some("h264") => mp4 && eight_bit,
        // HEVC plays on Macs; on Windows only with a paid extension.
        Some("hevc") => mp4 && cfg!(target_os = "macos"),
        Some("vp9" | "vp8") => webm,
        Some("av1") => true,
        _ => false,
    };
    let audio_ok = match probe.audio.as_deref() {
        None => true,
        Some("aac" | "mp3") => mp4,
        Some("alac") => mp4 && cfg!(target_os = "macos"),
        Some("opus" | "vorbis") => webm,
        Some("flac") => true,
        _ => false,
    };
    video_ok && audio_ok
}

pub fn segment_count(duration: f64) -> u32 {
    ((duration / SEGMENT).ceil() as u32).max(1)
}

pub fn playlist(duration: f64) -> String {
    let count = segment_count(duration);
    let mut out = format!(
        "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXT-X-TARGETDURATION:{}\n#EXT-X-MEDIA-SEQUENCE:0\n",
        SEGMENT as u32
    );
    for i in 0..count {
        let length = if i + 1 == count { (duration - SEGMENT * i as f64).max(0.1) } else { SEGMENT };
        out.push_str(&format!("#EXTINF:{length:.3},\nseg{i}.ts\n"));
    }
    out.push_str("#EXT-X-ENDLIST\n");
    out
}

fn ffmpeg_args(tools: &Tools, input: &Input, probe: &Probe, start: u32, dir: &Path) -> Vec<String> {
    let at = start as f64 * SEGMENT;
    let mut a: Vec<String> = ["-hide_banner", "-loglevel", "error", "-nostdin"].map(String::from).to_vec();
    if let Some(ua) = input.user_agent() {
        a.extend(["-user_agent".into(), ua.to_string()]);
        a.extend(["-reconnect", "1", "-reconnect_on_network_error", "1"].map(String::from));
    }
    if start > 0 {
        a.extend(["-ss".into(), format!("{at:.3}")]);
    }
    a.extend(["-i".into(), input.arg()]);
    a.extend(["-map", "0:v:0?", "-map", "0:a:0?", "-sn", "-dn"].map(String::from));
    // Video.
    let mut filters = Vec::new();
    if probe.interlaced {
        filters.push("bwdif=mode=send_frame:deint=interlaced".to_string());
    }
    filters.push("format=yuv420p".to_string());
    a.extend(["-vf".into(), filters.join(",")]);
    let bitrate = probe.video_bitrate.unwrap_or(8_000_000).clamp(2_500_000, 20_000_000) * 5 / 4;
    match tools.encoder {
        Encoder::VideoToolbox => {
            a.extend(["-c:v", "h264_videotoolbox", "-profile:v", "high", "-allow_sw", "1"].map(String::from));
            a.extend(["-b:v".into(), bitrate.to_string()]);
        }
        Encoder::X264 => {
            a.extend(["-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-profile:v", "high"].map(String::from));
            a.extend(["-maxrate".into(), bitrate.to_string(), "-bufsize".into(), (bitrate * 2).to_string()]);
        }
        Encoder::MediaFoundation => {
            a.extend(["-c:v", "h264_mf"].map(String::from));
            a.extend(["-b:v".into(), bitrate.to_string()]);
        }
    }
    a.extend(["-force_key_frames".into(), format!("expr:gte(t,n_forced*{})", SEGMENT as u32)]);
    // Sound.
    let channels = probe.channels.clamp(1, 6);
    a.extend(["-c:a", "aac", "-ar", "48000"].map(String::from));
    a.extend(["-ac".into(), channels.to_string(), "-b:a".into(), if channels > 2 { "384k".into() } else { "192k".into() }]);
    // Pieces.
    a.extend(["-f", "hls", "-hls_time"].map(String::from));
    a.push((SEGMENT as u32).to_string());
    a.extend(["-hls_list_size", "0", "-hls_segment_type", "mpegts", "-hls_flags", "temp_file", "-muxdelay", "0", "-muxpreload", "0"].map(String::from));
    a.extend(["-start_number".into(), start.to_string(), "-output_ts_offset".into(), format!("{at:.3}")]);
    a.extend(["-hls_segment_filename".into(), dir.join("seg%d.ts").to_string_lossy().into_owned()]);
    a.push(dir.join("run.m3u8").to_string_lossy().into_owned());
    a
}

struct Job {
    child: Child,
    start: u32,
}

struct Session {
    input: Input,
    probe: Probe,
    dir: PathBuf,
    job: Mutex<Option<Job>>,
    used: Mutex<Instant>,
}

impl Session {
    fn segment(&self, n: u32) -> PathBuf {
        self.dir.join(format!("seg{n}.ts"))
    }

    /// Highest piece written so far by the running conversion.
    fn produced(&self, from: u32) -> Option<u32> {
        let mut n = from;
        let mut last = None;
        while self.segment(n).is_file() {
            last = Some(n);
            n += 1;
        }
        last
    }

    fn stop(&self) {
        if let Some(mut job) = self.job.lock().take() {
            let _ = job.child.kill();
            let _ = job.child.wait();
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub struct Transcoder {
    tools: Mutex<(Option<Arc<Tools>>, Option<Instant>)>,
    root: PathBuf,
    sessions: Mutex<HashMap<String, Arc<Session>>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Availability {
    pub available: bool,
    pub encoder: Option<String>,
}

fn session_id(input: &Input) -> String {
    // FNV-1a, enough to name a folder.
    let text = match input {
        Input::File(p) => format!("f:{}", p.display()),
        Input::Url { url, user_agent } => format!("u:{url}|{user_agent}"),
    };
    let mut h: u64 = 0xcbf29ce484222325;
    for b in text.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

impl Transcoder {
    pub fn new(cache: PathBuf) -> Arc<Self> {
        let root = cache.join("transcode");
        let _ = std::fs::remove_dir_all(&root);
        let this = Arc::new(Self { tools: Mutex::new((find_tools().map(Arc::new), Some(Instant::now()))), root, sessions: Mutex::default() });
        let weak = Arc::downgrade(&this);
        let _ = std::thread::Builder::new().name("transcode-reaper".into()).spawn(move || loop {
            std::thread::sleep(Duration::from_secs(10));
            let Some(this) = weak.upgrade() else { break };
            this.sessions.lock().retain(|_, s| s.used.lock().elapsed() < IDLE);
        });
        this
    }

    /// FFmpeg, looked for again (at most every 5 s) while it is missing,
    /// so installing it does not need a restart.
    fn tools(&self) -> Option<Arc<Tools>> {
        let mut state = self.tools.lock();
        if state.0.is_none() && state.1.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) {
            state.0 = find_tools().map(Arc::new);
            state.1 = Some(Instant::now());
        }
        state.0.clone()
    }

    pub fn availability(&self) -> Availability {
        let tools = self.tools();
        Availability { available: tools.is_some(), encoder: tools.map(|t| format!("{:?}", t.encoder)) }
    }

    pub fn probe(&self, input: &Input) -> Result<Probe, String> {
        let tools = self.tools().ok_or("ffmpeg missing")?;
        let mut cmd = Command::new(&tools.ffprobe);
        cmd.args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"]);
        if let Some(ua) = input.user_agent() {
            cmd.args(["-user_agent", ua]);
        }
        cmd.arg(input.arg());
        let output = quiet(&mut cmd).output().map_err(|e| e.to_string())?;
        let json: serde_json::Value = serde_json::from_slice(&output.stdout).map_err(|_| "this file cannot be read".to_string())?;
        let probe = parse_probe(&json);
        if probe.video.is_none() && probe.audio.is_none() {
            return Err("this file cannot be read".into());
        }
        Ok(probe)
    }

    fn session(&self, input: Input) -> Result<Arc<Session>, String> {
        let id = session_id(&input);
        if let Some(s) = self.sessions.lock().get(&id) {
            *s.used.lock() = Instant::now();
            return Ok(s.clone());
        }
        let probe = self.probe(&input)?;
        if probe.duration <= 0.0 {
            return Err("this stream has no fixed length and cannot be converted".into());
        }
        let dir = self.root.join(&id);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let session = Arc::new(Session { input, probe, dir, job: Mutex::new(None), used: Mutex::new(Instant::now()) });
        let mut sessions = self.sessions.lock();
        // One player at a time: stop conversions of other files.
        sessions.clear();
        sessions.insert(id, session.clone());
        Ok(session)
    }

    pub fn playlist(&self, input: Input) -> Result<String, String> {
        let session = self.session(input)?;
        Ok(playlist(session.probe.duration))
    }

    fn start(&self, session: &Session, n: u32) -> Result<(), String> {
        let tools = self.tools().ok_or("ffmpeg missing")?;
        session.stop();
        // Pieces cut short when the previous run was stopped.
        if let Ok(items) = std::fs::read_dir(&session.dir) {
            for item in items.flatten() {
                if item.path().extension().is_some_and(|e| e == "tmp") {
                    let _ = std::fs::remove_file(item.path());
                }
            }
        }
        let args = ffmpeg_args(&tools, &session.input, &session.probe, n, &session.dir);
        let stderr = std::fs::File::create(session.dir.join("ffmpeg.log")).map(Stdio::from).unwrap_or(Stdio::null());
        let child = quiet(Command::new(&tools.ffmpeg).args(&args)).stdout(Stdio::null()).stderr(stderr).spawn().map_err(|e| e.to_string())?;
        if std::env::var_os("QW_DEBUG").is_some() {
            eprintln!("[transcode] start at piece {n} ({:?})", tools.encoder);
        }
        *session.job.lock() = Some(Job { child, start: n });
        Ok(())
    }

    /// Path of piece `n`, converting it if needed (blocks until it is ready).
    pub fn segment(&self, input: Input, n: u32) -> Result<PathBuf, String> {
        let session = self.session(input)?;
        if n >= segment_count(session.probe.duration) {
            return Err("no such piece".into());
        }
        let wanted = session.segment(n);
        if wanted.is_file() {
            return Ok(wanted);
        }
        // Is the running conversion going to reach it soon?
        let restart = {
            let mut job = session.job.lock();
            match job.as_mut() {
                Some(j) => {
                    let alive = matches!(j.child.try_wait(), Ok(None));
                    let reached = session.produced(j.start).map(|p| p + 1).unwrap_or(j.start);
                    !(alive && n >= j.start && n <= reached + AHEAD)
                }
                None => true,
            }
        };
        if restart {
            self.start(&session, n)?;
        }
        let deadline = Instant::now() + WAIT_FOR_SEGMENT;
        loop {
            if wanted.is_file() {
                *session.used.lock() = Instant::now();
                return Ok(wanted);
            }
            let finished = {
                let mut job = session.job.lock();
                match job.as_mut() {
                    Some(j) => !matches!(j.child.try_wait(), Ok(None)),
                    None => true,
                }
            };
            if finished && !wanted.is_file() {
                let log = std::fs::read_to_string(session.dir.join("ffmpeg.log")).unwrap_or_default();
                let reason = log.lines().last().unwrap_or("conversion stopped").to_string();
                return Err(format!("conversion failed: {reason}"));
            }
            if Instant::now() > deadline {
                return Err("conversion too slow".into());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    pub fn stop_all(&self) {
        self.sessions.lock().clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playlist_covers_the_whole_file() {
        let text = playlist(1564.52);
        assert!(text.starts_with("#EXTM3U"));
        assert!(text.contains("#EXT-X-PLAYLIST-TYPE:VOD"));
        assert_eq!(segment_count(1564.52), 261);
        assert_eq!(text.matches("#EXTINF:").count(), 261);
        assert!(text.contains("#EXTINF:6.000,\nseg0.ts"));
        assert!(text.contains("#EXTINF:4.520,\nseg260.ts"));
        assert!(text.trim_end().ends_with("#EXT-X-ENDLIST"));
        assert_eq!(segment_count(6.0), 1);
    }

    #[test]
    fn reads_ffprobe_output() {
        let json = serde_json::json!({
            "format": {"format_name": "avi", "duration": "1564.520000"},
            "streams": [
                {"codec_type": "video", "codec_name": "mpeg4", "pix_fmt": "yuv420p", "field_order": "progressive", "bit_rate": "5412658"},
                {"codec_type": "audio", "codec_name": "mp3", "channels": 2}
            ]
        });
        let p = parse_probe(&json);
        assert_eq!(p.duration, 1564.52);
        assert_eq!(p.video.as_deref(), Some("mpeg4"));
        assert_eq!(p.audio.as_deref(), Some("mp3"));
        assert!(!p.interlaced);
        assert_eq!(p.video_bitrate, Some(5412658));
        assert!(!plays_natively(&p, "avi"));
    }

    #[test]
    fn knows_what_plays_as_is() {
        let p = |v: Option<&str>, a: Option<&str>, pix: &str| Probe {
            video: v.map(String::from),
            audio: a.map(String::from),
            pix_fmt: Some(pix.into()),
            ..Default::default()
        };
        assert!(plays_natively(&p(Some("h264"), Some("aac"), "yuv420p"), "mp4"));
        assert!(plays_natively(&p(Some("h264"), Some("mp3"), "yuv420p"), "MOV"));
        // Sound the engines cannot decode: the picture would play silently.
        assert!(!plays_natively(&p(Some("h264"), Some("ac3"), "yuv420p"), "mp4"));
        assert!(!plays_natively(&p(Some("h264"), Some("pcm_s16le"), "yuv420p"), "mov"));
        // 10-bit H.264 is not decoded by hardware players.
        assert!(!plays_natively(&p(Some("h264"), Some("aac"), "yuv420p10le"), "mp4"));
        // Any MKV goes through conversion.
        assert!(!plays_natively(&p(Some("h264"), Some("aac"), "yuv420p"), "mkv"));
        assert!(plays_natively(&p(Some("vp9"), Some("opus"), "yuv420p"), "webm"));
        assert_eq!(plays_natively(&p(Some("hevc"), Some("aac"), "yuv420p10le"), "mp4"), cfg!(target_os = "macos"));
    }

    /// Converts the first two pieces and a piece after a jump of a real file.
    /// QW_TRANSCODE_FILE=/path/video.avi cargo test transcode_live -- --ignored --nocapture
    #[test]
    #[ignore]
    fn transcode_live() {
        let file = PathBuf::from(std::env::var("QW_TRANSCODE_FILE").unwrap());
        let dir = std::env::temp_dir().join(format!("qw-tc-{}", std::process::id()));
        let t = Transcoder::new(dir.clone());
        println!("{:?}", t.availability().encoder);
        let input = Input::File(file);
        let list = t.playlist(input.clone()).unwrap();
        println!("{} pieces", list.matches("#EXTINF").count());
        for n in [0, 1, 100, 101] {
            let started = Instant::now();
            let seg = t.segment(input.clone(), n).unwrap();
            println!("piece {n}: {} bytes in {:?}", std::fs::metadata(&seg).unwrap().len(), started.elapsed());
        }
        t.stop_all();
        let _ = std::fs::remove_dir_all(dir);
    }
}
