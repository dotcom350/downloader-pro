//! YouTube (and similar sites) through the free helper yt-dlp.
//! YouTube sends picture and sound separately and in pieces, so a plain
//! download can't get them; yt-dlp finds the real streams and FFmpeg joins
//! picture and sound into one .mp4. yt-dlp also needs a JavaScript runtime
//! (Deno, Node or Bun) to unlock YouTube's formats; without one YouTube
//! answers "403 Forbidden" for the best qualities.
//!
//! The app uses its own copy of yt-dlp (in the helpers folder), keeps it up
//! to date by itself, and downloads whatever is missing with one click, so
//! nothing has to be installed by hand.

use crate::engine::{ConnInfo, EngineCfg, Job};
use crate::model::{data_dir, sanitize, Category, Download, Status};
use serde::Deserialize;
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[cfg(target_os = "windows")]
const YTDLP_FILE: &str = "yt-dlp.exe";
#[cfg(not(target_os = "windows"))]
const YTDLP_FILE: &str = "yt-dlp";
#[cfg(target_os = "windows")]
const FFMPEG_FILE: &str = "ffmpeg.exe";
#[cfg(not(target_os = "windows"))]
const FFMPEG_FILE: &str = "ffmpeg";

#[cfg(target_os = "windows")]
const YTDLP_URL: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe";
#[cfg(target_os = "macos")]
const YTDLP_URL: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_macos";
#[cfg(all(unix, not(target_os = "macos")))]
const YTDLP_URL: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_linux";
#[cfg(target_os = "windows")]
const DENO_FILE: &str = "deno.exe";
#[cfg(not(target_os = "windows"))]
const DENO_FILE: &str = "deno";
/// Deno's official release (a .zip with the single deno executable).
#[cfg(target_os = "windows")]
const DENO_ZIP_URL: &str = "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-pc-windows-msvc.zip";
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const DENO_ZIP_URL: &str = "https://github.com/denoland/deno/releases/latest/download/deno-aarch64-apple-darwin.zip";
#[cfg(all(target_os = "macos", not(target_arch = "aarch64")))]
const DENO_ZIP_URL: &str = "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-apple-darwin.zip";
#[cfg(all(unix, not(target_os = "macos")))]
const DENO_ZIP_URL: &str = "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-unknown-linux-gnu.zip";
/// How often the app's yt-dlp checks for a new version (YouTube changes often).
const UPDATE_EVERY: Duration = Duration::from_secs(20 * 3600);

/// FFmpeg built by the yt-dlp project for use with it (Windows only).
const FFMPEG_ZIP_URL: &str =
    "https://github.com/yt-dlp/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip";

pub fn is_youtube(url: &str) -> bool {
    let host = url
        .split("://")
        .nth(1)
        .unwrap_or("")
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let host = host.split(':').next().unwrap_or("");
    host == "youtu.be"
        || host == "youtube.com"
        || host.ends_with(".youtube.com")
        || host == "youtube-nocookie.com"
        || host.ends_with(".youtube-nocookie.com")
}

pub fn helpers_dir() -> PathBuf {
    data_dir().join("ayudantes")
}

fn on_path(file: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(file)).find(|p| p.is_file())
}

/// The app's own yt-dlp. A copy installed elsewhere on the computer is not
/// used: it is often out of date, and an old yt-dlp is the usual cause of
/// YouTube's "403 Forbidden".
pub fn ytdlp_path() -> Option<PathBuf> {
    let own = helpers_dir().join(YTDLP_FILE);
    own.is_file().then_some(own)
}

fn exe_name(name: &str) -> String {
    if cfg!(target_os = "windows") {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

/// The JavaScript runtime for yt-dlp, as a `--js-runtimes` value: the app's
/// own Deno, or Deno, Node or Bun if the computer already has one.
pub fn js_runtime() -> Option<String> {
    let own = helpers_dir().join(DENO_FILE);
    if own.is_file() {
        return Some(format!("deno:{}", own.display()));
    }
    ["deno", "node", "bun"]
        .into_iter()
        .find_map(|name| on_path(&exe_name(name)).map(|p| format!("{name}:{}", p.display())))
}

/// What YouTube still needs. FFmpeg is optional (without it only
/// single-file qualities are offered); yt-dlp and a JavaScript runtime aren't.
#[derive(Clone, Copy, Debug)]
pub struct Missing {
    pub ytdlp: bool,
    pub ffmpeg: bool,
    pub runtime: bool,
}

impl Missing {
    pub fn blocks_youtube(&self) -> bool {
        self.ytdlp || self.runtime
    }
    pub fn any(&self) -> bool {
        self.ytdlp || self.ffmpeg || self.runtime
    }
}

pub fn missing() -> Missing {
    Missing {
        ytdlp: ytdlp_path().is_none(),
        ffmpeg: ffmpeg_path().is_none() && cfg!(target_os = "windows"),
        runtime: js_runtime().is_none(),
    }
}

pub fn ready() -> bool {
    !missing().blocks_youtube()
}

/// What every yt-dlp command gets: the JavaScript runtime, and more patience
/// with connections to YouTube that drop or stall.
fn with_runtime(cmd: &mut Command) {
    if let Some(rt) = js_runtime() {
        cmd.args(["--js-runtimes", &rt]);
    }
    cmd.args(["--extractor-retries", "5", "--socket-timeout", "30", "--no-update"]);
    // Through a pipe on Windows yt-dlp would otherwise write in the system's
    // code page (titles with accents aren't valid UTF-8 then).
    cmd.args(["--encoding", "utf-8"]);
    // Its cache stays in the app's folder (deleted with the app's data),
    // not in the user's profile.
    cmd.arg("--cache-dir").arg(helpers_dir().join("cache"));
}

/// Hands over every line of a pipe until it closes, whatever bytes it holds.
/// Reading must never stop early: a closed pipe makes yt-dlp fail with
/// "[Errno 22] Invalid argument" in the middle of a download.
fn pump_lines(r: impl std::io::Read, mut each: impl FnMut(String)) {
    use std::io::BufRead as _;
    let mut reader = BufReader::new(r);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.read_until(b'\n', &mut buf) {
            Ok(0) => break,
            Ok(_) => {
                let line = String::from_utf8_lossy(&buf);
                each(line.trim_end_matches(['\r', '\n']).to_string());
            }
            // Interrupted and the like: keep draining.
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
}

fn update_marker() -> PathBuf {
    helpers_dir().join("yt-dlp.updated")
}

/// Lets yt-dlp update itself (from its official releases, which it checks)
/// at most every UPDATE_EVERY, or right away after YouTube refused a download.
fn keep_updated(exe: &Path) {
    static LOCK: Mutex<()> = Mutex::new(());
    let _one_at_a_time = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let marker = update_marker();
    let fresh = std::fs::metadata(&marker)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age < UPDATE_EVERY);
    if fresh {
        return;
    }
    let _ = command(exe).arg("-U").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    let _ = std::fs::write(&marker, b"");
}

/// After a refusal, check for a new yt-dlp before the next attempt.
fn update_soon() {
    let _ = std::fs::remove_file(update_marker());
}

pub fn ffmpeg_path() -> Option<PathBuf> {
    let own = helpers_dir().join(FFMPEG_FILE);
    if own.is_file() {
        return Some(own);
    }
    on_path(FFMPEG_FILE)
}

fn command(program: &Path) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(program);
    // Deno (run by yt-dlp) keeps its cache in the app's folder too.
    c.env("DENO_DIR", helpers_dir().join("deno-cache"));
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // no console window
    }
    c
}

// ---------------------------------------------------------------- video information

#[derive(Deserialize, Debug, Clone)]
struct RawFormat {
    #[serde(default)]
    height: Option<u32>,
    #[serde(default)]
    vcodec: Option<String>,
    #[serde(default)]
    acodec: Option<String>,
    #[serde(default)]
    filesize: Option<f64>,
    #[serde(default)]
    filesize_approx: Option<f64>,
}

#[derive(Deserialize, Debug)]
struct RawInfo {
    #[serde(default)]
    title: String,
    #[serde(default)]
    duration: Option<f64>,
    #[serde(default)]
    formats: Vec<RawFormat>,
}

#[derive(Clone, Debug)]
pub struct Quality {
    pub label: String,
    /// What yt-dlp is asked for ("-f").
    pub selector: String,
    pub audio_only: bool,
}

#[derive(Clone, Debug)]
pub struct VideoInfo {
    pub title: String,
    pub duration: Option<u64>,
    pub qualities: Vec<Quality>,
}

fn has(codec: &Option<String>) -> bool {
    codec.as_deref().is_some_and(|c| c != "none")
}

/// The choices shown to the person, best first.
fn qualities(formats: &[RawFormat], joiner: bool) -> Vec<Quality> {
    let size = |f: &RawFormat| f.filesize.or(f.filesize_approx).unwrap_or(0.0);
    let audio_size = formats
        .iter()
        .filter(|f| has(&f.acodec) && !has(&f.vcodec))
        .map(size)
        .fold(0.0, f64::max);
    let mut heights: Vec<u32> = formats
        .iter()
        .filter(|f| has(&f.vcodec) && (joiner || has(&f.acodec)))
        .filter_map(|f| f.height)
        .collect();
    heights.sort_unstable_by(|a, b| b.cmp(a));
    heights.dedup();
    let mut out = Vec::new();
    for h in heights {
        let approx = formats
            .iter()
            .filter(|f| f.height == Some(h) && has(&f.vcodec) && (joiner || has(&f.acodec)))
            .map(size)
            .fold(0.0, f64::max)
            + if joiner { audio_size } else { 0.0 };
        let size_txt = if approx > 0.0 { format!(" · ~{}", crate::model::fmt_size(approx as u64)) } else { String::new() };
        let name = match h {
            2160.. => format!("{h}p (4K)"),
            1440..=2159 => format!("{h}p (2K)"),
            720..=1439 => format!("{h}p (HD)"),
            _ => format!("{h}p"),
        };
        let selector = if joiner {
            joined_selector(Some(h))
        } else {
            format!("b[height<={h}]/b")
        };
        out.push(Quality { label: format!("{}{size_txt}", crate::i18n::tf!("yt.video_quality", quality = name)), selector, audio_only: false });
    }
    if out.is_empty() {
        out.push(Quality { label: crate::i18n::t("yt.best").into(), selector: if joiner { joined_selector(None) } else { "b".into() }, audio_only: false });
    }
    let a = if audio_size > 0.0 { format!(" · ~{}", crate::model::fmt_size(audio_size as u64)) } else { String::new() };
    out.push(Quality { label: format!("{}{a}", crate::i18n::t("yt.audio_only")), selector: "ba[ext=m4a]/ba/b".into(), audio_only: true });
    out
}

/// Asks yt-dlp what the video offers (takes a few seconds).
pub fn info(url: &str) -> Result<VideoInfo, String> {
    let exe = ytdlp_path().ok_or_else(|| crate::i18n::msg("err.ytdlp_missing", &[]))?;
    keep_updated(&exe);
    let mut cmd = command(&exe);
    cmd.args(["-J", "--no-playlist", "--no-warnings"]);
    with_runtime(&mut cmd);
    let out = cmd
        .args(["--", url])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| crate::i18n::msg("err.ytdlp_run", &[&e.to_string()]))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let line = err.lines().rev().find(|l| l.contains("ERROR")).unwrap_or("").trim().to_string();
        return Err(if line.is_empty() { crate::i18n::msg("err.ytdlp_read", &[]) } else { friendly(&line) });
    }
    let raw: RawInfo = serde_json::from_slice(&out.stdout).map_err(|e| crate::i18n::msg("err.ytdlp_json", &[&e.to_string()]))?;
    Ok(VideoInfo {
        title: raw.title,
        duration: raw.duration.map(|d| d as u64),
        qualities: qualities(&raw.formats, ffmpeg_path().is_some()),
    })
}

fn friendly(err: &str) -> String {
    let e = err.trim_start_matches("ERROR:").trim();
    if e.contains("Sign in to confirm your age") {
        crate::i18n::msg("err.yt_age", &[])
    } else if e.contains("Private video") {
        crate::i18n::msg("err.yt_private", &[])
    } else if e.contains("not available") || e.contains("unavailable") {
        crate::i18n::msg("err.yt_unavailable", &[])
    } else if e.contains("Sign in to confirm you") {
        crate::i18n::msg("err.yt_bot", &[])
    } else if e.contains("HTTP Error 403") {
        update_soon();
        crate::i18n::msg("err.yt_403", &[])
    } else {
        crate::i18n::msg("err.ytdlp_raw", &[e])
    }
}

// ---------------------------------------------------------------- downloading with yt-dlp

fn num(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

/// A name whose finished file doesn't exist yet: "Title", "Title (1)"...
///
/// yt-dlp doesn't download again when the finished file is already there
/// ("has already been downloaded"): downloading the same video a second time
/// kept the old file, picture format included. Pieces of an unfinished
/// download (".part") don't count, so pausing and resuming keeps the name.
fn free_stem(dir: &Path, stem: &str, ext: &str) -> String {
    if !dir.join(format!("{stem}.{ext}")).exists() {
        return stem.to_string();
    }
    (1..).map(|i| format!("{stem} ({i})")).find(|s| !dir.join(format!("{s}.{ext}")).exists()).unwrap()
}

/// Picture and sound joined by FFmpeg, up to `height` (or the best).
///
/// YouTube also sends AV1 pictures inside .mp4 files, and Windows can't show
/// AV1 without an extra codec (the video plays with sound only). So H.264
/// ("avc1") comes first, then VP9, and AV1 only when nothing else exists.
/// Sound is AAC (m4a), which every player knows.
fn joined_selector(height: Option<u32>) -> String {
    let (exact, upto, single) = match height {
        Some(h) => (format!("[height={h}]"), format!("[height<={h}]"), format!("b[height<={h}]/b")),
        None => (String::new(), String::new(), "b".to_string()),
    };
    let mut out = Vec::new();
    if height.is_some() {
        out.push(format!("bv*{exact}[vcodec^=avc1]+ba[ext=m4a]"));
        out.push(format!("bv*{exact}[vcodec^=vp]+ba[ext=m4a]"));
    }
    out.push(format!("bv*{upto}[vcodec^=avc1]+ba[ext=m4a]"));
    out.push(format!("bv*{upto}[vcodec^=vp]+ba[ext=m4a]"));
    out.push(format!("bv*{upto}[vcodec!^=av01]+ba"));
    out.push(format!("bv*{upto}+ba"));
    out.push(single);
    out.join("/")
}

/// Choices saved by older versions picked any .mp4 picture, AV1 included.
fn upgrade_selector(sel: &str) -> String {
    if sel == "bv*[ext=mp4]+ba[ext=m4a]/bv*+ba/b" || sel == "bv*+ba/b" {
        return joined_selector(None);
    }
    if let Some(rest) = sel.strip_prefix("bv*[height<=") {
        if let Some((h, tail)) = rest.split_once(']') {
            if tail.starts_with("[ext=mp4]+ba[ext=m4a]/") {
                if let Ok(h) = h.parse::<u32>() {
                    return joined_selector(Some(h));
                }
            }
        }
    }
    sel.to_string()
}

/// Best quality available: joined picture and sound with FFmpeg, one file without it.
pub fn default_selector() -> String {
    if ffmpeg_path().is_some() {
        joined_selector(None)
    } else {
        "b".into()
    }
}

pub fn run(job: &Arc<Job>, d: &Download, cfg: &EngineCfg) {
    let Some(exe) = ytdlp_path() else {
        job.fail(crate::i18n::msg("err.ytdlp_missing", &[]));
        return;
    };
    let selector = d.yt_format.as_deref().map(upgrade_selector).unwrap_or_else(default_selector);
    let audio_only = selector.starts_with("ba");
    let category = if d.auto_dir { if audio_only { Category::Music } else { Category::Video } } else { d.category };
    let save_dir = if d.auto_dir { (cfg.base_dir_for)(category) } else { d.save_dir.clone() };
    if let Err(e) = std::fs::create_dir_all(&save_dir) {
        job.fail(crate::i18n::msg("err.create_folder", &[&e.to_string()]));
        return;
    }
    let ext = if audio_only { "m4a" } else { "mp4" };
    let plain = {
        let n = d.file_name.clone();
        let s = match n.rsplit_once('.') {
            Some((s, e)) if !s.is_empty() && e.len() <= 5 => s.to_string(),
            _ => n,
        };
        if s == "%(title)s" {
            s
        } else {
            let s = sanitize(&s);
            let s = if s.is_empty() { "video".to_string() } else { s };
            free_stem(Path::new(&save_dir), &s, ext)
        }
    };
    // "%" means something to yt-dlp's file name pattern: keep it literal.
    let stem = if plain == "%(title)s" { plain.clone() } else { plain.replace('%', "%%") };
    {
        let mut info = job.info.lock().unwrap();
        if plain != "%(title)s" {
            info.file_name = format!("{plain}.{ext}");
        }
        info.save_dir = save_dir.clone();
        info.category = category;
        info.resumable = Some(true);
        info.status = Status::Downloading;
        info.size = None;
    }
    *job.conns.lock().unwrap() = vec![ConnInfo { received: 0, state: crate::i18n::msg("conn.yt_preparing", &[]) }];

    let template = Path::new(&save_dir).join(format!("{stem}.%(ext)s"));
    keep_updated(&exe);
    let mut cmd = command(&exe);
    with_runtime(&mut cmd);
    cmd.args(["--no-playlist", "--newline", "--progress", "--no-warnings", "--no-mtime", "--continue"])
        .args(["-f", &selector])
        .args(["--progress-template", "download:PROG %(progress.downloaded_bytes)s %(progress.total_bytes)s %(progress.total_bytes_estimate)s %(info.format_id)s"])
        .args(["--print", "before_dl:NAME %(title)s"])
        // Size of each part (picture, sound) up front, for a real percentage.
        .args(["--print", "before_dl:SIZES %(requested_formats.0.format_id)s %(requested_formats.0.filesize,requested_formats.0.filesize_approx)s %(requested_formats.1.format_id)s %(requested_formats.1.filesize,requested_formats.1.filesize_approx)s %(format_id)s %(filesize,filesize_approx)s"])
        .args(["--print", "after_move:FINAL %(filepath)s"])
        .args(["--concurrent-fragments", &d.connections.clamp(1, 16).to_string()])
        .arg("-o")
        .arg(&template);
    if let Some(ff) = ffmpeg_path() {
        cmd.arg("--ffmpeg-location").arg(ff);
        if !audio_only {
            cmd.args(["--merge-output-format", "mp4"]);
        }
    }
    if cfg.limit_kbps > 0 {
        cmd.args(["--limit-rate", &format!("{}K", cfg.limit_kbps)]);
    }
    cmd.arg("--").arg(&d.url);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).stdin(Stdio::null());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            job.fail(crate::i18n::msg("err.ytdlp_open", &[&e.to_string()]));
            return;
        }
    };
    let (tx, rx) = std::sync::mpsc::channel::<(bool, String)>();
    let out = child.stdout.take();
    let err = child.stderr.take();
    let t1 = tx.clone();
    std::thread::spawn(move || {
        if let Some(o) = out {
            pump_lines(o, |l| {
                let _ = t1.send((false, l));
            });
        }
    });
    std::thread::spawn(move || {
        if let Some(e) = err {
            pump_lines(e, |l| {
                let _ = tx.send((true, l));
            });
        }
    });

    // Picture and sound come one after the other: the percentage counts both
    // from the start, using the sizes yt-dlp announces before downloading.
    let mut expected: Vec<(String, Option<u64>)> = Vec::new();
    let mut streams: Vec<(String, u64, Option<u64>)> = Vec::new(); // (format, downloaded, total)
    let mut final_path: Option<PathBuf> = None;
    let mut last_error = String::new();
    let status = loop {
        if job.stop.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            let mut info = job.info.lock().unwrap();
            if !matches!(info.status, Status::Error(_)) {
                info.status = Status::Paused;
            }
            return;
        }
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok((false, line)) => {
                if let Some(rest) = line.strip_prefix("PROG ") {
                    let p: Vec<&str> = rest.split_whitespace().collect();
                    let got = p.first().and_then(|s| num(s)).unwrap_or(0.0) as u64;
                    let id = p.get(3).unwrap_or(&"").to_string();
                    let (downloaded, size) = progress_of(&mut streams, &expected, &id, got, p.get(1).and_then(|s| num(s)), p.get(2).and_then(|s| num(s)));
                    job.streamed.store(downloaded, Ordering::Relaxed);
                    job.mark_streaming();
                    if size > 0 {
                        job.info.lock().unwrap().size = Some(size);
                    }
                    if let Some(c) = job.conns.lock().unwrap().get_mut(0) {
                        c.received = downloaded;
                        c.state = if streams.len() > 1 { crate::i18n::msg("conn.yt_audio", &[]) } else { crate::i18n::msg("conn.yt_downloading", &[]) };
                    }
                } else if let Some(rest) = line.strip_prefix("SIZES ") {
                    expected = expected_sizes(rest);
                } else if let Some(p) = line.strip_prefix("FINAL ") {
                    final_path = Some(PathBuf::from(p.trim()));
                } else if let Some(t) = line.strip_prefix("NAME ") {
                    if stem == "%(title)s" {
                        let t: String = sanitize(t).chars().take(120).collect();
                        job.info.lock().unwrap().file_name = format!("{t}.{ext}");
                    }
                } else if line.contains("[Merger]") || line.contains("Merging") {
                    if let Some(c) = job.conns.lock().unwrap().get_mut(0) {
                        c.state = crate::i18n::msg("conn.yt_merging", &[]);
                    }
                }
            }
            Ok((true, line)) => {
                if line.contains("ERROR") {
                    last_error = friendly(&line);
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if let Ok(Some(st)) = child.try_wait() {
                    // drain what's left
                    std::thread::sleep(Duration::from_millis(100));
                    while let Ok((is_err, line)) = rx.try_recv() {
                        if !is_err {
                            if let Some(p) = line.strip_prefix("FINAL ") {
                                final_path = Some(PathBuf::from(p.trim()));
                            }
                        } else if line.contains("ERROR") {
                            last_error = friendly(&line);
                        }
                    }
                    break st;
                }
            }
            Err(_) => match child.wait() {
                Ok(st) => break st,
                Err(e) => {
                    job.fail(crate::i18n::msg("err.ytdlp_closed", &[&e.to_string()]));
                    return;
                }
            },
        }
    };
    if !status.success() {
        job.fail(if last_error.is_empty() { crate::i18n::msg("err.ytdlp_failed", &[]) } else { last_error });
        return;
    }
    let mut info = job.info.lock().unwrap();
    if let Some(p) = final_path {
        if let Some(n) = p.file_name().and_then(|n| n.to_str()) {
            info.file_name = n.to_string();
        }
        if let Some(dir) = p.parent() {
            info.save_dir = dir.to_string_lossy().into_owned();
        }
        if let Ok(m) = std::fs::metadata(&p) {
            info.size = Some(m.len());
            job.streamed.store(m.len(), Ordering::Relaxed);
        }
    }
    if let Some(c) = job.conns.lock().unwrap().get_mut(0) {
        c.state = crate::i18n::msg("conn.done", &[]);
    }
    info.status = Status::Complete;
}

/// Reads "SIZES <id> <size> <id> <size> <id> <size>": the two parts of a
/// joined download, or the single format (missing values are "NA").
fn expected_sizes(rest: &str) -> Vec<(String, Option<u64>)> {
    let t: Vec<&str> = rest.split_whitespace().collect();
    let get = |i: usize| t.get(i).copied().filter(|v| *v != "NA" && !v.is_empty());
    let size = |i: usize| get(i).and_then(num).map(|v| v as u64);
    let mut out = Vec::new();
    if get(0).is_some() {
        for i in [0, 2] {
            if let Some(id) = get(i) {
                out.push((id.to_string(), size(i + 1)));
            }
        }
    } else if let Some(id) = get(4) {
        out.push((id.to_string(), size(5)));
    }
    out
}

/// Updates the part `id` and returns (downloaded, total) for the whole video.
/// A part's size is, in order: the exact size yt-dlp reports while
/// downloading, the size announced up front, or yt-dlp's running estimate.
fn progress_of(
    streams: &mut Vec<(String, u64, Option<u64>)>,
    expected: &[(String, Option<u64>)],
    id: &str,
    got: u64,
    exact: Option<f64>,
    estimate: Option<f64>,
) -> (u64, u64) {
    let announced = expected.iter().find(|e| e.0 == id).and_then(|e| e.1);
    let total = exact.map(|v| v as u64).filter(|v| *v > 0).or(announced).or(estimate.map(|v| v as u64).filter(|v| *v > 0));
    match streams.iter_mut().find(|s| s.0 == id) {
        Some(s) => {
            s.1 = got;
            if total.is_some() {
                s.2 = total;
            }
        }
        None => streams.push((id.to_string(), got, total)),
    }
    let downloaded: u64 = streams.iter().map(|s| s.1).sum();
    let mut size: u64 = streams.iter().map(|s| s.2.unwrap_or(0).max(s.1)).sum();
    size += expected.iter().filter(|e| !streams.iter().any(|s| s.0 == e.0)).filter_map(|e| e.1).sum::<u64>();
    (downloaded, size)
}

// ---------------------------------------------------------------- installing the helpers

#[derive(Default, Clone)]
pub struct HelperState {
    pub what: String,
    pub got: u64,
    pub total: Option<u64>,
    pub done: bool,
    pub error: Option<String>,
}

fn fetch_to(url: &str, dest: &Path, state: &Arc<Mutex<HelperState>>) -> Result<(), String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(30))
        .timeout_read(Duration::from_secs(60))
        .redirects(10)
        .build();
    let r = agent.get(url).call().map_err(|e| crate::engine::http_error(&e))?;
    state.lock().unwrap().total = r.header("Content-Length").and_then(|v| v.parse().ok());
    let tmp = dest.with_extension("descargando");
    let mut f = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
    let mut reader = r.into_reader();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buf).map_err(|e| crate::i18n::msg("err.interrupted", &[&e.to_string()]))?;
        if n == 0 {
            break;
        }
        f.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        state.lock().unwrap().got += n as u64;
    }
    drop(f);
    let _ = std::fs::remove_file(dest);
    std::fs::rename(&tmp, dest).map_err(|e| e.to_string())
}

/// Downloads what YouTube needs into the helpers folder: yt-dlp, FFmpeg
/// (Windows) and the Deno JavaScript runtime, each only when asked for.
pub fn install(m: Missing) -> Arc<Mutex<HelperState>> {
    let (with_ytdlp, with_ffmpeg, with_deno) = (m.ytdlp, m.ffmpeg, m.runtime);
    let state = Arc::new(Mutex::new(HelperState::default()));
    let st = state.clone();
    std::thread::spawn(move || {
        let dir = helpers_dir();
        let res = (|| -> Result<(), String> {
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            if with_ytdlp {
                *st.lock().unwrap() = HelperState { what: "yt-dlp".into(), ..Default::default() };
                let dest = dir.join(YTDLP_FILE);
                fetch_to(YTDLP_URL, &dest, &st)?;
                // Just downloaded: the latest version.
                let _ = std::fs::write(update_marker(), b"");
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o755));
                }
            }
            if with_ffmpeg && cfg!(target_os = "windows") {
                *st.lock().unwrap() = HelperState { what: "FFmpeg".into(), ..Default::default() };
                let zip_path = dir.join("ffmpeg.zip");
                fetch_to(FFMPEG_ZIP_URL, &zip_path, &st)?;
                st.lock().unwrap().what = crate::i18n::msg("helper.ffmpeg_unpacking", &[]);
                let f = std::fs::File::open(&zip_path).map_err(|e| e.to_string())?;
                let mut z = zip::ZipArchive::new(f).map_err(|e| e.to_string())?;
                for i in 0..z.len() {
                    let mut entry = z.by_index(i).map_err(|e| e.to_string())?;
                    let name = entry.name().replace('\\', "/");
                    let file = name.rsplit('/').next().unwrap_or("").to_string();
                    if name.contains("/bin/") && (file == "ffmpeg.exe" || file == "ffprobe.exe") {
                        let mut out = std::fs::File::create(dir.join(&file)).map_err(|e| e.to_string())?;
                        std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
                    }
                }
                let _ = std::fs::remove_file(&zip_path);
                if !dir.join(FFMPEG_FILE).is_file() {
                    return Err(crate::i18n::msg("err.ffmpeg_package", &[]));
                }
            }
            if with_deno {
                *st.lock().unwrap() = HelperState { what: "Deno".into(), ..Default::default() };
                let zip_path = dir.join("deno.zip");
                fetch_to(DENO_ZIP_URL, &zip_path, &st)?;
                st.lock().unwrap().what = crate::i18n::msg("helper.deno_unpacking", &[]);
                let f = std::fs::File::open(&zip_path).map_err(|e| e.to_string())?;
                let mut z = zip::ZipArchive::new(f).map_err(|e| e.to_string())?;
                let mut entry = z.by_name(DENO_FILE).map_err(|_| crate::i18n::msg("err.deno_package", &[]))?;
                let dest = dir.join(DENO_FILE);
                let tmp = dest.with_extension("descomprimiendo");
                {
                    let mut out = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
                    std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
                }
                drop(entry);
                drop(z);
                let _ = std::fs::remove_file(&dest);
                std::fs::rename(&tmp, &dest).map_err(|e| e.to_string())?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o755));
                }
                let _ = std::fs::remove_file(&zip_path);
            }
            Ok(())
        })();
        let mut s = st.lock().unwrap();
        s.done = true;
        s.error = res.err();
    });
    state
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_youtube() {
        assert!(is_youtube("https://www.youtube.com/watch?v=abc"));
        assert!(is_youtube("https://youtu.be/abc"));
        assert!(is_youtube("https://m.youtube.com/shorts/abc"));
        assert!(is_youtube("https://music.youtube.com/watch?v=x"));
        assert!(!is_youtube("https://notyoutube.com/watch"));
        assert!(!is_youtube("https://ejemplo.com/youtube.com/x.mp4"));
    }

    #[test]
    fn a_second_download_of_the_same_video_gets_its_own_name() {
        let dir = std::env::temp_dir().join(format!("dp-ytname-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(free_stem(&dir, "Clip", "mp4"), "Clip");
        // Only pieces: a paused download keeps its name.
        std::fs::write(dir.join("Clip.f137.mp4.part"), b"x").unwrap();
        assert_eq!(free_stem(&dir, "Clip", "mp4"), "Clip");
        std::fs::write(dir.join("Clip.mp4"), b"x").unwrap();
        assert_eq!(free_stem(&dir, "Clip", "mp4"), "Clip (1)");
        std::fs::write(dir.join("Clip (1).mp4"), b"x").unwrap();
        assert_eq!(free_stem(&dir, "Clip", "mp4"), "Clip (2)");
        assert_eq!(free_stem(&dir, "Clip", "m4a"), "Clip");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn windows_friendly_pictures_come_first() {
        let s = joined_selector(Some(720));
        assert!(s.starts_with("bv*[height=720][vcodec^=avc1]+ba[ext=m4a]/"), "{s}");
        assert!(s.find("vcodec^=vp").unwrap() < s.find("vcodec!^=av01").unwrap());
        assert!(s.ends_with("/b[height<=720]/b"));
        assert!(joined_selector(None).starts_with("bv*[vcodec^=avc1]+ba[ext=m4a]/"));
        // Choices saved by 1.4.0 and earlier get the new order.
        assert_eq!(upgrade_selector("bv*[height<=480][ext=mp4]+ba[ext=m4a]/bv*[height<=480]+ba/b[height<=480]/b"), joined_selector(Some(480)));
        assert_eq!(upgrade_selector("bv*[ext=mp4]+ba[ext=m4a]/bv*+ba/b"), joined_selector(None));
        assert_eq!(upgrade_selector("ba[ext=m4a]/ba/b"), "ba[ext=m4a]/ba/b");
    }

    #[test]
    fn percentage_counts_picture_and_sound_from_the_start() {
        let expected = expected_sizes("137 80000000 140 20000000 137+140 NA");
        assert_eq!(expected, vec![("137".to_string(), Some(80_000_000)), ("140".to_string(), Some(20_000_000))]);
        let mut st = Vec::new();
        // Half the picture: 40 % of the whole, not 50 %.
        assert_eq!(progress_of(&mut st, &expected, "137", 40_000_000, None, Some(79_000_000.0)), (40_000_000, 100_000_000));
        assert_eq!(progress_of(&mut st, &expected, "137", 80_000_000, Some(80_000_000.0), None), (80_000_000, 100_000_000));
        // The sound starts: the total doesn't jump and the count goes on.
        assert_eq!(progress_of(&mut st, &expected, "140", 10_000_000, Some(20_000_000.0), None), (90_000_000, 100_000_000));
        // A single file.
        assert_eq!(expected_sizes("NA NA NA NA 18 5000"), vec![("18".to_string(), Some(5000))]);
    }

    #[test]
    fn quality_choices() {
        let f = |h: Option<u32>, v: &str, a: &str, s: f64| RawFormat {
            height: h,
            vcodec: Some(v.into()),
            acodec: Some(a.into()),
            filesize: Some(s),
            filesize_approx: None,
        };
        let formats = vec![
            f(None, "none", "mp4a", 3e6),
            f(Some(360), "avc1", "mp4a", 10e6),
            f(Some(1080), "avc1", "none", 80e6),
            f(Some(720), "avc1", "none", 40e6),
        ];
        let with = qualities(&formats, true);
        assert_eq!(with.len(), 4); // 1080, 720, 360, sound
        assert!(with[0].label.contains("1080p"));
        assert!(with.last().unwrap().audio_only);
        let without = qualities(&formats, false);
        assert_eq!(without.len(), 2); // only 360 has both, plus sound
        assert!(without[0].selector.starts_with("b[height<=360]"));
    }
}
