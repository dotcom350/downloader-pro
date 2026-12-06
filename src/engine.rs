//! The download engine: one thread per download, several connections per file.
//!
//! The file is split into equal parts, one per connection. When a connection
//! finishes its part it takes over half of the biggest part still left, so all
//! connections stay busy until the end (see MECHANICS.md).

use crate::i18n::msg;
use crate::model::{name_from_url, percent_decode, sanitize, Category, Download, Segment, Status};
use std::fs::OpenOptions;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A part smaller than twice this is not split again.
pub const MIN_SPLIT: u64 = 256 * 1024;
const BUF: usize = 64 * 1024;
const USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Safari/537.36";

// ---------------------------------------------------------------- speed limiter

pub struct Limiter {
    pub enabled: AtomicBool,
    /// Bytes per second.
    pub rate: AtomicU64,
    state: Mutex<(Instant, u64)>,
}

impl Limiter {
    pub fn new() -> Self {
        Limiter {
            enabled: AtomicBool::new(false),
            rate: AtomicU64::new(1024 * 1024),
            state: Mutex::new((Instant::now(), 0)),
        }
    }

    pub fn set(&self, on: bool, kbps: u32) {
        self.enabled.store(on, Ordering::Relaxed);
        self.rate.store((kbps.max(1) as u64) * 1024, Ordering::Relaxed);
    }

    /// Called after receiving `n` bytes; sleeps when downloads run ahead of the limit.
    pub fn consume(&self, n: u64) {
        if !self.enabled.load(Ordering::Relaxed) || n == 0 {
            return;
        }
        let rate = self.rate.load(Ordering::Relaxed).max(1) as f64;
        let wait = {
            let mut st = self.state.lock().unwrap();
            let elapsed = st.0.elapsed().as_secs_f64();
            if elapsed > 2.0 && (st.1 as f64 / rate) < elapsed {
                *st = (Instant::now(), 0);
            }
            st.1 += n;
            let expected = st.1 as f64 / rate;
            let elapsed = st.0.elapsed().as_secs_f64();
            expected - elapsed
        };
        if wait > 0.0 {
            std::thread::sleep(Duration::from_secs_f64(wait.min(5.0)));
        }
    }
}

// ---------------------------------------------------------------- shared job state

#[derive(Clone, Debug, Default)]
pub struct ConnInfo {
    pub received: u64,
    pub state: String,
}

#[derive(Default)]
struct SegTable {
    segs: Vec<Segment>,
    owner: Vec<Option<usize>>,
}

#[derive(Clone, Debug)]
pub struct JobInfo {
    pub status: Status,
    pub file_name: String,
    pub save_dir: String,
    pub category: Category,
    pub size: Option<u64>,
    pub resumable: Option<bool>,
}

pub struct Job {
    pub stop: AtomicBool,
    pub finished: AtomicBool,
    table: Mutex<SegTable>,
    pub conns: Mutex<Vec<ConnInfo>>,
    pub info: Mutex<JobInfo>,
    pub(crate) streamed: AtomicU64,
    streaming: AtomicBool,
}

impl Job {
    pub fn segments(&self) -> Vec<Segment> {
        self.table.lock().unwrap().segs.clone()
    }

    pub fn downloaded(&self) -> u64 {
        if self.streaming.load(Ordering::Relaxed) {
            self.streamed.load(Ordering::Relaxed)
        } else {
            self.table
                .lock()
                .unwrap()
                .segs
                .iter()
                .map(|s| s.pos - s.start)
                .sum()
        }
    }

    pub(crate) fn set_status(&self, st: Status) {
        self.info.lock().unwrap().status = st;
    }

    /// For streams: bytes written so far (shown as "downloaded").
    pub(crate) fn mark_streaming(&self) {
        self.streaming.store(true, Ordering::Relaxed);
    }

    pub(crate) fn add_streamed(&self, n: u64) {
        self.streaming.store(true, Ordering::Relaxed);
        self.streamed.fetch_add(n, Ordering::Relaxed);
    }

    pub(crate) fn fail(&self, msg: String) {
        let mut info = self.info.lock().unwrap();
        if !matches!(info.status, Status::Error(_)) {
            info.status = Status::Error(msg);
        }
        self.stop.store(true, Ordering::Relaxed);
    }

    pub(crate) fn conn(&self, wid: usize, state: &str) {
        if let Some(c) = self.conns.lock().unwrap().get_mut(wid) {
            c.state = state.to_string();
        }
    }
}

pub struct EngineCfg {
    pub base_dir_for: Box<dyn Fn(Category) -> String + Send>,
    pub retries: u32,
    pub timeout: Duration,
    /// Speed limit for helpers that run outside this engine (0 = none).
    pub limit_kbps: u32,
}

/// Starts a download in the background and returns its live state.
pub fn start(d: &Download, cfg: EngineCfg, limiter: Arc<Limiter>) -> Arc<Job> {
    let job = Arc::new(Job {
        stop: AtomicBool::new(false),
        finished: AtomicBool::new(false),
        table: Mutex::new(SegTable::default()),
        conns: Mutex::new(Vec::new()),
        info: Mutex::new(JobInfo {
            status: Status::Connecting,
            file_name: d.file_name.clone(),
            save_dir: d.save_dir.clone(),
            category: d.category,
            size: d.size,
            resumable: d.resumable,
        }),
        streamed: AtomicU64::new(0),
        streaming: AtomicBool::new(false),
    });
    let d = d.clone();
    let j = job.clone();
    std::thread::spawn(move || {
        if d.yt_format.is_some() || crate::ytdlp::is_youtube(&d.url) {
            crate::ytdlp::run(&j, &d, &cfg);
        } else {
            run(&j, d, cfg, limiter);
        }
        j.finished.store(true, Ordering::Release);
    });
    job
}

/// A GET request that tells the server which page the link came from, when known.
pub fn request(agent: &ureq::Agent, url: &str, referer: &str) -> ureq::Request {
    let r = agent.get(url);
    if referer.starts_with("http") {
        r.set("Referer", referer)
    } else {
        r
    }
}

/// The path part of a web address, without `?query` or `#fragment`.
pub fn url_path(url: &str) -> &str {
    url.split(['?', '#']).next().unwrap_or(url)
}

fn agent(timeout: Duration) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(timeout)
        .timeout_read(timeout)
        .redirects(10)
        .user_agent(USER_AGENT)
        .build()
}

pub(crate) fn http_error(e: &ureq::Error) -> String {
    match e {
        ureq::Error::Status(code, _) => msg("err.http_status", &[&code.to_string()]),
        ureq::Error::Transport(t) => msg("err.connection", &[&t.to_string()]),
    }
}

fn header_u64(r: &ureq::Response, name: &str) -> Option<u64> {
    r.header(name).and_then(|v| v.trim().parse().ok())
}

/// Total size from "Content-Range: bytes 0-99/1234".
fn range_total(r: &ureq::Response) -> Option<u64> {
    r.header("Content-Range")
        .and_then(|v| v.rsplit('/').next())
        .and_then(|t| t.trim().parse().ok())
}

fn disposition_name(r: &ureq::Response) -> Option<String> {
    let v = r.header("Content-Disposition")?;
    // filename*=UTF-8''name has priority over filename="name"
    for part in v.split(';') {
        let p = part.trim();
        if let Some(rest) = p.strip_prefix("filename*=") {
            let raw = rest.rsplit("''").next().unwrap_or(rest);
            let n = sanitize(&percent_decode(raw.trim_matches('"')));
            if !n.is_empty() {
                return Some(n);
            }
        }
    }
    for part in v.split(';') {
        let p = part.trim();
        if let Some(rest) = p.strip_prefix("filename=") {
            let n = sanitize(rest.trim_matches('"'));
            if !n.is_empty() {
                return Some(n);
            }
        }
    }
    None
}

/// "name.ext" → "name (1).ext" until the name is free.
pub(crate) fn free_name(dir: &Path, name: &str) -> String {
    let taken = |n: &str| dir.join(n).exists() || dir.join(format!("{n}.part")).exists();
    if !taken(name) {
        return name.to_string();
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.to_string(), String::new()),
    };
    for i in 1.. {
        let n = format!("{stem} ({i}){ext}");
        if !taken(&n) {
            return n;
        }
    }
    unreachable!()
}

fn run(job: &Arc<Job>, d: Download, cfg: EngineCfg, limiter: Arc<Limiter>) {
    let agent = agent(cfg.timeout);

    // 1. Ask the server about the file (size, name, whether it can send parts).
    let mut tries = 0;
    let probe = loop {
        if job.stop.load(Ordering::Relaxed) {
            return;
        }
        let res = match request(&agent, &d.url, &d.referer).set("Range", "bytes=0-").call() {
            Err(ureq::Error::Status(416, _)) => request(&agent, &d.url, &d.referer).call(),
            other => other,
        };
        match res {
            Ok(r) => break r,
            Err(e) => {
                tries += 1;
                let permanent = matches!(e, ureq::Error::Status(c, _) if (400..500).contains(&c) && c != 408 && c != 429);
                if permanent || tries > cfg.retries {
                    job.fail(http_error(&e));
                    return;
                }
                job.set_status(Status::Connecting);
                std::thread::sleep(Duration::from_secs(2));
            }
        }
    };

    // A video playlist (HLS): many small pieces that are joined into one file.
    let ctype = probe.header("Content-Type").unwrap_or("").to_ascii_lowercase();
    let is_hls = ctype.contains("mpegurl") || url_path(&d.url).to_ascii_lowercase().ends_with(".m3u8");
    if is_hls {
        let playlist_url = probe.get_url().to_string();
        let text = match probe.into_string() {
            Ok(t) => t,
            Err(e) => {
                job.fail(msg("err.playlist_read", &[&e.to_string()]));
                return;
            }
        };
        crate::hls::run(job, &agent, &d, &cfg, &limiter, &playlist_url, &text);
        return;
    }

    let resumable = probe.status() == 206;
    let size = if resumable {
        range_total(&probe)
    } else {
        header_u64(&probe, "Content-Length")
    };

    // 2. Name, category and folder.
    let fresh = d.segments.is_empty() || d.size != size || !d.part_path().exists() || !resumable;
    let mut name = d.file_name.clone();
    if !d.name_fixed && d.downloaded == 0 {
        name = disposition_name(&probe).unwrap_or_else(|| name_from_url(probe.get_url()));
    }
    let category = if d.auto_dir { Category::for_file(&name) } else { d.category };
    let save_dir = if d.auto_dir && d.downloaded == 0 {
        (cfg.base_dir_for)(category)
    } else {
        d.save_dir.clone()
    };
    if let Err(e) = std::fs::create_dir_all(&save_dir) {
        job.fail(msg("err.create_folder", &[&e.to_string()]));
        return;
    }
    if fresh && d.downloaded == 0 {
        let _ = std::fs::remove_file(d.part_path());
        name = free_name(Path::new(&save_dir), &name);
    }
    {
        let mut info = job.info.lock().unwrap();
        info.file_name = name.clone();
        info.save_dir = save_dir.clone();
        info.category = category;
        info.size = size;
        info.resumable = Some(resumable);
        info.status = Status::Downloading;
    }
    let part = Path::new(&save_dir).join(format!("{name}.part"));
    let final_path = Path::new(&save_dir).join(&name);

    // 3a. Server can't send parts (or the size is unknown): one connection, from the start.
    let size = match (resumable, size) {
        (true, Some(s)) if s > 0 => s,
        _ => {
            job.streaming.store(true, Ordering::Relaxed);
            *job.conns.lock().unwrap() = vec![ConnInfo { received: 0, state: msg("conn.receiving", &[]) }];
            stream_whole(job, probe, &part, size, &limiter);
            finish(job, &part, &final_path, size);
            return;
        }
    };
    drop(probe);

    // 3b. Split the file into parts and download them in parallel.
    let mut segs: Vec<Segment> = if fresh {
        let wanted = d.connections.max(1) as u64;
        let n = (size / MIN_SPLIT).clamp(1, wanted);
        let step = size / n;
        (0..n)
            .map(|i| {
                let start = i * step;
                let end = if i == n - 1 { size } else { (i + 1) * step };
                Segment { start, pos: start, end }
            })
            .collect()
    } else {
        d.segments.clone()
    };
    segs.retain(|s| s.end > s.start);

    let file_ok = if fresh {
        OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&part)
            .and_then(|f| f.set_len(size))
    } else {
        OpenOptions::new().write(true).open(&part).map(|_| ())
    };
    if let Err(e) = file_ok {
        job.fail(msg("err.write_file", &[&e.to_string()]));
        return;
    }

    let unfinished: Vec<usize> = (0..segs.len()).filter(|&i| segs[i].remaining() > 0).collect();
    let workers = (d.connections.max(1) as usize).min(unfinished.len().max(1));
    {
        let mut t = job.table.lock().unwrap();
        t.owner = vec![None; segs.len()];
        for (w, &i) in unfinished.iter().take(workers).enumerate() {
            t.owner[i] = Some(w);
        }
        t.segs = segs;
    }
    *job.conns.lock().unwrap() = vec![ConnInfo::default(); workers];

    let handles: Vec<_> = (0..workers)
        .map(|w| {
            let job = job.clone();
            let agent = agent.clone();
            let url = d.url.clone();
            let referer = d.referer.clone();
            let part = part.clone();
            let lim = limiter.clone();
            let first = unfinished.get(w).copied();
            let retries = cfg.retries;
            std::thread::spawn(move || worker(&job, &agent, &url, &referer, &part, w, first, retries, &lim))
        })
        .collect();
    for h in handles {
        let _ = h.join();
    }
    finish(job, &part, &final_path, Some(size));
}

/// Picks the next part for a free connection: an unowned unfinished part, or half of the biggest one.
fn next_part(job: &Job, wid: usize) -> Option<usize> {
    let mut t = job.table.lock().unwrap();
    if let Some(i) = (0..t.segs.len()).find(|&i| t.owner[i].is_none() && t.segs[i].remaining() > 0) {
        t.owner[i] = Some(wid);
        return Some(i);
    }
    let (i, rem) = t
        .segs
        .iter()
        .enumerate()
        .map(|(i, s)| (i, s.remaining()))
        .max_by_key(|x| x.1)?;
    if rem < 2 * MIN_SPLIT {
        return None;
    }
    let mid = t.segs[i].pos + rem / 2;
    let end = t.segs[i].end;
    t.segs[i].end = mid;
    t.segs.push(Segment { start: mid, pos: mid, end });
    t.owner.push(Some(wid));
    Some(t.segs.len() - 1)
}

#[allow(clippy::too_many_arguments)]
fn worker(
    job: &Job,
    agent: &ureq::Agent,
    url: &str,
    referer: &str,
    part: &PathBuf,
    wid: usize,
    first: Option<usize>,
    retries: u32,
    limiter: &Limiter,
) {
    let mut file = match OpenOptions::new().write(true).open(part) {
        Ok(f) => f,
        Err(e) => {
            job.fail(msg("err.write_file", &[&e.to_string()]));
            return;
        }
    };
    let mut current = first;
    let mut failures = 0u32;
    let mut buf = vec![0u8; BUF];
    loop {
        if job.stop.load(Ordering::Relaxed) {
            job.conn(wid, &msg("conn.stopped", &[]));
            return;
        }
        let idx = match current {
            Some(i) if job.table.lock().unwrap().segs[i].remaining() > 0 => i,
            Some(i) => {
                job.table.lock().unwrap().owner[i] = None;
                current = None;
                continue;
            }
            None => match next_part(job, wid) {
                Some(i) => {
                    current = Some(i);
                    i
                }
                None => {
                    job.conn(wid, &msg("conn.done", &[]));
                    return;
                }
            },
        };
        let (pos, end) = {
            let t = job.table.lock().unwrap();
            (t.segs[idx].pos, t.segs[idx].end)
        };
        job.conn(wid, &msg("conn.connecting", &[]));
        let res = request(agent, url, referer)
            .set("Range", &format!("bytes={}-{}", pos, end - 1))
            .call();
        let problem = match res {
            Err(e) => Some(http_error(&e)),
            Ok(r) if r.status() != 206 => Some(msg("err.no_more_ranges", &[])),
            Ok(r) => {
                job.conn(wid, &msg("conn.receiving", &[]));
                let mut reader = r.into_reader();
                let mut err = None;
                loop {
                    if job.stop.load(Ordering::Relaxed) {
                        break;
                    }
                    let n = match reader.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => n,
                        Err(e) => {
                            err = Some(msg("err.interrupted", &[&e.to_string()]));
                            break;
                        }
                    };
                    let (wpos, allowed) = {
                        let t = job.table.lock().unwrap();
                        let s = t.segs[idx];
                        (s.pos, (n as u64).min(s.remaining()) as usize)
                    };
                    if allowed > 0 {
                        let w = file
                            .seek(SeekFrom::Start(wpos))
                            .and_then(|_| file.write_all(&buf[..allowed]));
                        if let Err(e) = w {
                            job.fail(msg("err.disk_write", &[&e.to_string()]));
                            return;
                        }
                        job.table.lock().unwrap().segs[idx].pos += allowed as u64;
                        if let Some(c) = job.conns.lock().unwrap().get_mut(wid) {
                            c.received += allowed as u64;
                        }
                        failures = 0;
                        limiter.consume(allowed as u64);
                    }
                    if allowed < n || job.table.lock().unwrap().segs[idx].remaining() == 0 {
                        break;
                    }
                }
                err
            }
        };
        if let Some(problem) = problem {
            failures += 1;
            if failures > retries {
                job.fail(problem);
                return;
            }
            job.conn(wid, &msg("conn.restarting", &[]));
            std::thread::sleep(Duration::from_secs(2));
        }
    }
}

fn stream_whole(job: &Job, probe: ureq::Response, part: &Path, size: Option<u64>, limiter: &Limiter) {
    let mut file = match OpenOptions::new().create(true).write(true).truncate(true).open(part) {
        Ok(f) => f,
        Err(e) => {
            job.fail(msg("err.write_file", &[&e.to_string()]));
            return;
        }
    };
    let mut reader = probe.into_reader();
    let mut buf = vec![0u8; BUF];
    loop {
        if job.stop.load(Ordering::Relaxed) {
            return;
        }
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if let Err(e) = file.write_all(&buf[..n]) {
                    job.fail(msg("err.disk_write", &[&e.to_string()]));
                    return;
                }
                job.streamed.fetch_add(n as u64, Ordering::Relaxed);
                if let Some(c) = job.conns.lock().unwrap().get_mut(0) {
                    c.received += n as u64;
                }
                limiter.consume(n as u64);
            }
            Err(e) => {
                job.fail(msg("err.interrupted_no_resume", &[&e.to_string()]));
                return;
            }
        }
    }
    let got = job.streamed.load(Ordering::Relaxed);
    if let Some(s) = size {
        if got < s {
            job.fail(msg("err.closed_early", &[]));
        }
    }
    job.conn(0, &msg("conn.done", &[]));
}

pub(crate) fn finish(job: &Job, part: &Path, final_path: &Path, size: Option<u64>) {
    if job.stop.load(Ordering::Relaxed) {
        let mut info = job.info.lock().unwrap();
        if !matches!(info.status, Status::Error(_)) {
            info.status = Status::Paused;
        }
        return;
    }
    if !job.streaming.load(Ordering::Relaxed) {
        let left: u64 = job.segments().iter().map(|s| s.remaining()).sum();
        if left > 0 {
            job.fail(msg("err.incomplete", &[]));
            return;
        }
    }
    let mut target = final_path.to_path_buf();
    if target.exists() {
        let dir = target.parent().unwrap_or(Path::new(".")).to_path_buf();
        let name = target.file_name().and_then(|n| n.to_str()).unwrap_or("descarga").to_string();
        target = dir.join(free_name(&dir, &name));
    }
    if let Err(e) = std::fs::rename(part, &target) {
        job.fail(msg("err.finish_file", &[&e.to_string()]));
        return;
    }
    let mut info = job.info.lock().unwrap();
    if let Some(n) = target.file_name().and_then(|n| n.to_str()) {
        info.file_name = n.to_string();
    }
    if info.size.is_none() {
        info.size = size.or(Some(job.streamed.load(Ordering::Relaxed)));
    }
    info.status = Status::Complete;
}
