//! Streaming videos (HLS, `.m3u8`): the video comes as a list of small pieces.
//! The best quality is picked, the pieces are fetched over several connections
//! and written in order into one file (.ts, or .mp4 for fragmented MP4).
//! Encrypted (protected) streams are refused.

use crate::engine::{finish, free_name, http_error, request, ConnInfo, EngineCfg, Job, Limiter};
use crate::model::{name_from_url, Category, Download, Status};
use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub url: String,
    /// (offset, length) when the playlist names a byte range.
    pub range: Option<(u64, u64)>,
}

#[derive(Debug, Default)]
pub struct Media {
    pub pieces: Vec<Piece>,
    pub init: Option<Piece>,
    pub encrypted: bool,
    pub finished: bool,
}

/// Resolves a link found in a playlist against the playlist's own address.
pub fn resolve(base: &str, rel: &str) -> String {
    let rel = rel.trim();
    if rel.starts_with("http://") || rel.starts_with("https://") {
        return rel.to_string();
    }
    let scheme_end = base.find("://").map(|i| i + 3).unwrap_or(0);
    if let Some(r) = rel.strip_prefix("//") {
        return format!("{}{}", &base[..scheme_end], r);
    }
    let path_start = base[scheme_end..].find('/').map(|i| i + scheme_end).unwrap_or(base.len());
    if rel.starts_with('/') {
        return format!("{}{}", &base[..path_start], rel);
    }
    let no_query = base.split(['?', '#']).next().unwrap_or(base);
    let dir_end = no_query.rfind('/').filter(|&i| i >= path_start).map(|i| i + 1);
    match dir_end {
        Some(e) => format!("{}{}", &no_query[..e], rel),
        None => format!("{}/{}", no_query, rel),
    }
}

fn attr(line: &str, key: &str) -> Option<String> {
    let at = line.find(&format!("{key}="))? + key.len() + 1;
    let rest = &line[at..];
    if let Some(r) = rest.strip_prefix('"') {
        r.split('"').next().map(str::to_string)
    } else {
        rest.split(',').next().map(|s| s.trim().to_string())
    }
}

/// The variant with the highest bandwidth in a master playlist.
pub fn best_variant(base: &str, text: &str) -> Option<String> {
    let mut best: Option<(u64, String)> = None;
    let mut lines = text.lines().map(str::trim).peekable();
    while let Some(l) = lines.next() {
        if l.starts_with("#EXT-X-STREAM-INF") {
            let bw = attr(l, "BANDWIDTH").and_then(|b| b.parse().ok()).unwrap_or(0);
            while let Some(next) = lines.peek() {
                if next.is_empty() || next.starts_with('#') {
                    lines.next();
                } else {
                    break;
                }
            }
            if let Some(u) = lines.next() {
                if best.as_ref().map_or(true, |b| bw > b.0) {
                    best = Some((bw, resolve(base, u)));
                }
            }
        }
    }
    best.map(|b| b.1)
}

fn byterange(v: &str, next_offset: u64) -> (u64, u64) {
    let mut it = v.trim().split('@');
    let len = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
    let off = it.next().and_then(|x| x.parse().ok()).unwrap_or(next_offset);
    (off, len)
}

pub fn parse_media(base: &str, text: &str) -> Media {
    let mut m = Media::default();
    let mut pending_range: Option<(u64, u64)> = None;
    let mut next_offset = 0u64;
    for l in text.lines().map(str::trim) {
        if l.is_empty() {
            continue;
        }
        if let Some(v) = l.strip_prefix("#EXT-X-KEY:") {
            let method = attr(v, "METHOD").unwrap_or_default();
            if !method.eq_ignore_ascii_case("NONE") {
                m.encrypted = true;
            }
        } else if let Some(v) = l.strip_prefix("#EXT-X-MAP:") {
            if let Some(u) = attr(v, "URI") {
                let range = attr(v, "BYTERANGE").map(|r| byterange(&r, 0));
                m.init = Some(Piece { url: resolve(base, &u), range });
            }
        } else if let Some(v) = l.strip_prefix("#EXT-X-BYTERANGE:") {
            let r = byterange(v, next_offset);
            next_offset = r.0 + r.1;
            pending_range = Some(r);
        } else if l.starts_with("#EXT-X-ENDLIST") {
            m.finished = true;
        } else if !l.starts_with('#') {
            m.pieces.push(Piece { url: resolve(base, l), range: pending_range.take() });
        }
    }
    m
}

/// Fetches one piece; `conn` is the connection shown in the details (its bytes are counted as they arrive).
fn fetch(agent: &ureq::Agent, p: &Piece, referer: &str, retries: u32, job: &Job, conn: Option<usize>) -> Result<Vec<u8>, String> {
    let mut tries = 0;
    loop {
        if job.stop.load(Ordering::Relaxed) {
            return Err(String::new());
        }
        let mut req = request(agent, &p.url, referer);
        if let Some((off, len)) = p.range {
            req = req.set("Range", &format!("bytes={}-{}", off, off + len.max(1) - 1));
        }
        let mut counted = 0u64;
        let res = req.call().map_err(|e| http_error(&e)).and_then(|r| {
            let mut v = Vec::new();
            let mut reader = r.into_reader().take(512 * 1024 * 1024);
            let mut buf = vec![0u8; 64 * 1024];
            loop {
                if job.stop.load(Ordering::Relaxed) {
                    return Err(String::new());
                }
                match reader.read(&mut buf) {
                    Ok(0) => return Ok(v),
                    Ok(n) => {
                        v.extend_from_slice(&buf[..n]);
                        job.add_streamed(n as u64);
                        counted += n as u64;
                        if let Some(w) = conn {
                            if let Some(c) = job.conns.lock().unwrap().get_mut(w) {
                                c.received += n as u64;
                            }
                        }
                    }
                    Err(e) => return Err(crate::i18n::msg("err.interrupted", &[&e.to_string()])),
                }
            }
        });
        if res.is_err() {
            job.streamed.fetch_sub(counted.min(job.streamed.load(Ordering::Relaxed)), Ordering::Relaxed);
        }
        match res {
            Ok(v) => return Ok(v),
            Err(e) => {
                tries += 1;
                if tries > retries {
                    return Err(e);
                }
                std::thread::sleep(Duration::from_secs(2));
            }
        }
    }
}

fn fetch_text(agent: &ureq::Agent, url: &str, referer: &str, retries: u32, job: &Job) -> Result<String, String> {
    let bytes = fetch(agent, &Piece { url: url.to_string(), range: None }, referer, retries, job, None)?;
    // The playlist itself isn't part of the video.
    job.streamed.fetch_sub((bytes.len() as u64).min(job.streamed.load(Ordering::Relaxed)), Ordering::Relaxed);
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn with_ext(name: &str, ext: &str) -> String {
    let stem = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && e.len() <= 5 => s,
        _ => name,
    };
    format!("{stem}.{ext}")
}

pub fn run(
    job: &Arc<Job>,
    agent: &ureq::Agent,
    d: &Download,
    cfg: &EngineCfg,
    limiter: &Arc<Limiter>,
    playlist_url: &str,
    text: &str,
) {
    // 1. Pick the best quality when the list offers several.
    let (mut url, mut text) = (playlist_url.to_string(), text.to_string());
    if text.contains("#EXT-X-STREAM-INF") {
        let Some(best) = best_variant(&url, &text) else {
            job.fail(crate::i18n::msg("err.playlist_no_variants", &[]));
            return;
        };
        match fetch_text(agent, &best, &d.referer, cfg.retries, job) {
            Ok(t) => {
                url = best;
                text = t;
            }
            Err(e) => {
                if !e.is_empty() {
                    job.fail(e);
                }
                return;
            }
        }
    }
    if !text.trim_start().starts_with("#EXTM3U") {
        job.fail(crate::i18n::msg("err.playlist_invalid", &[]));
        return;
    }
    let media = parse_media(&url, &text);
    if media.encrypted {
        job.fail(crate::i18n::msg("err.encrypted", &[]));
        return;
    }
    if media.pieces.is_empty() {
        job.fail(crate::i18n::msg("err.playlist_empty", &[]));
        return;
    }

    // 2. Name and folder.
    let mut name = if d.name_fixed || (!d.file_name.is_empty() && !d.file_name.to_ascii_lowercase().ends_with(".m3u8")) {
        d.file_name.clone()
    } else {
        name_from_url(playlist_url)
    };
    name = with_ext(&name, if media.init.is_some() { "mp4" } else { "ts" });
    let category = if d.auto_dir { Category::Video } else { d.category };
    let save_dir = if d.auto_dir { (cfg.base_dir_for)(category) } else { d.save_dir.clone() };
    if let Err(e) = std::fs::create_dir_all(&save_dir) {
        job.fail(crate::i18n::msg("err.create_folder", &[&e.to_string()]));
        return;
    }
    let _ = std::fs::remove_file(Path::new(&save_dir).join(format!("{name}.part")));
    name = free_name(Path::new(&save_dir), &name);
    let part = Path::new(&save_dir).join(format!("{name}.part"));
    let final_path = Path::new(&save_dir).join(&name);
    let workers = (d.connections.max(1) as usize).min(6).min(media.pieces.len());
    {
        let mut info = job.info.lock().unwrap();
        info.file_name = name.clone();
        info.save_dir = save_dir.clone();
        info.category = category;
        info.size = None;
        info.resumable = Some(false);
        info.status = Status::Downloading;
    }
    *job.conns.lock().unwrap() = vec![ConnInfo::default(); workers];

    let mut file = match OpenOptions::new().create(true).write(true).truncate(true).open(&part) {
        Ok(f) => f,
        Err(e) => {
            job.fail(crate::i18n::msg("err.write_file", &[&e.to_string()]));
            return;
        }
    };
    let mut written = 0u64;
    if let Some(init) = &media.init {
        match fetch(agent, init, &d.referer, cfg.retries, job, None) {
            Ok(b) => {
                if let Err(e) = file.write_all(&b) {
                    job.fail(crate::i18n::msg("err.disk_write", &[&e.to_string()]));
                    return;
                }
                written += b.len() as u64;
            }
            Err(e) => {
                if !e.is_empty() {
                    job.fail(e);
                }
                return;
            }
        }
    }

    // 3. Fetch the pieces in parallel, write them in order.
    let total = media.pieces.len();
    let pieces = Arc::new(media.pieces);
    let next = Arc::new(AtomicUsize::new(0));
    let done_upto = Arc::new(AtomicUsize::new(0));
    let ready: Arc<Mutex<BTreeMap<usize, Vec<u8>>>> = Arc::new(Mutex::new(BTreeMap::new()));
    let handles: Vec<_> = (0..workers)
        .map(|w| {
            let (job, agent, pieces, next, done_upto, ready, lim) =
                (job.clone(), agent.clone(), pieces.clone(), next.clone(), done_upto.clone(), ready.clone(), limiter.clone());
            let referer = d.referer.clone();
            let retries = cfg.retries;
            let ahead = workers * 4;
            std::thread::spawn(move || loop {
                if job.stop.load(Ordering::Relaxed) {
                    job.conn(w, &crate::i18n::msg("conn.stopped", &[]));
                    return;
                }
                let i = next.fetch_add(1, Ordering::SeqCst);
                if i >= pieces.len() {
                    job.conn(w, &crate::i18n::msg("conn.done", &[]));
                    return;
                }
                while i > done_upto.load(Ordering::SeqCst) + ahead && !job.stop.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(20));
                }
                job.conn(w, &crate::i18n::msg("conn.piece", &[&(i + 1).to_string(), &pieces.len().to_string()]));
                match fetch(&agent, &pieces[i], &referer, retries, &job, Some(w)) {
                    Ok(b) => {
                        lim.consume(b.len() as u64);
                        ready.lock().unwrap().insert(i, b);
                    }
                    Err(e) => {
                        if !e.is_empty() {
                            job.fail(e);
                        }
                        return;
                    }
                }
            })
        })
        .collect();

    let mut i = 0;
    while i < total {
        if job.stop.load(Ordering::Relaxed) {
            break;
        }
        let chunk = ready.lock().unwrap().remove(&i);
        match chunk {
            Some(b) => {
                if let Err(e) = file.write_all(&b) {
                    job.fail(crate::i18n::msg("err.disk_write", &[&e.to_string()]));
                    break;
                }
                written += b.len() as u64;
                i += 1;
                done_upto.store(i, Ordering::SeqCst);
                // Estimated size from the average piece so far.
                job.info.lock().unwrap().size = Some(written / i as u64 * total as u64);
            }
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    }
    for h in handles {
        let _ = h.join();
    }
    drop(file);
    if !job.stop.load(Ordering::Relaxed) {
        job.info.lock().unwrap().size = Some(written);
    }
    finish(job, &part, &final_path, Some(written));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_links() {
        let b = "https://cdn.x.org/v/master.m3u8?tok=1";
        assert_eq!(resolve(b, "720/index.m3u8"), "https://cdn.x.org/v/720/index.m3u8");
        assert_eq!(resolve(b, "/a/seg1.ts"), "https://cdn.x.org/a/seg1.ts");
        assert_eq!(resolve(b, "//other.org/s.ts"), "https://other.org/s.ts");
        assert_eq!(resolve(b, "https://y.org/s.ts"), "https://y.org/s.ts");
    }

    #[test]
    fn picks_best_and_parses() {
        let master = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=800000,RESOLUTION=640x360\nlow.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=2500000,CODECS=\"avc1,mp4a\"\nhigh.m3u8\n";
        assert_eq!(best_variant("https://x.org/m.m3u8", master).as_deref(), Some("https://x.org/high.m3u8"));
        let media = "#EXTM3U\n#EXT-X-MAP:URI=\"init.mp4\"\n#EXTINF:4,\na.m4s\n#EXT-X-BYTERANGE:100@0\n#EXTINF:4,\nb.mp4\n#EXT-X-BYTERANGE:50\n#EXTINF:4,\nb.mp4\n#EXT-X-ENDLIST\n";
        let m = parse_media("https://x.org/p/i.m3u8", media);
        assert_eq!(m.pieces.len(), 3);
        assert_eq!(m.pieces[1].range, Some((0, 100)));
        assert_eq!(m.pieces[2].range, Some((100, 50)));
        assert!(m.init.is_some() && m.finished && !m.encrypted);
        let enc = parse_media("https://x.org/i.m3u8", "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"k\"\na.ts\n");
        assert!(enc.encrypted);
    }
}
