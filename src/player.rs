//! The engine of the built-in player: FFmpeg decodes, cpal plays the sound.
//!
//! Two FFmpeg processes read the file from the chosen moment: one writes the
//! picture as raw RGBA frames at a fixed rate (scaled to at most 1280 x 720),
//! the other the sound as 32-bit float samples at the speaker's own rate and
//! channel count. The sound card's clock (samples played) says where playback
//! is, and the picture follows it; without sound a wall clock does. Jumping to
//! another moment stops both processes and starts them again from there.

use std::collections::VecDeque;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// What FFmpeg says about the file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Probe {
    pub duration: Option<f64>,
    /// Size of the picture (None for sound only; a cover picture doesn't count).
    pub video: Option<(u32, u32)>,
    pub fps: Option<f64>,
    pub audio: bool,
}

fn ffmpeg(exe: &Path) -> Command {
    let mut c = Command::new(exe);
    c.arg("-hide_banner").arg("-nostdin");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // no console window
    }
    c
}

/// Reads "ffmpeg -i file" (it prints the streams and then fails: no output).
pub fn probe(exe: &Path, file: &Path) -> Result<Probe, String> {
    let out = ffmpeg(exe).arg("-i").arg(file).stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&out.stderr);
    let p = parse_probe(&text);
    if p.video.is_none() && !p.audio {
        let line = text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim().to_string();
        return Err(line);
    }
    Ok(p)
}

pub fn parse_probe(text: &str) -> Probe {
    let mut p = Probe::default();
    for line in text.lines() {
        let l = line.trim();
        if let Some(rest) = l.strip_prefix("Duration:") {
            let d = rest.split(',').next().unwrap_or("").trim();
            let parts: Vec<f64> = d.split(':').filter_map(|x| x.parse().ok()).collect();
            if parts.len() == 3 {
                p.duration = Some(parts[0] * 3600.0 + parts[1] * 60.0 + parts[2]);
            }
        } else if l.starts_with("Stream #") {
            if let Some(i) = l.find("Video:") {
                if l.contains("(attached pic)") || p.video.is_some() {
                    continue;
                }
                let desc = &l[i + 6..];
                for tok in desc.split([',', ' ']) {
                    if let Some((w, h)) = tok.split_once('x') {
                        if let (Ok(w), Ok(h)) = (w.parse::<u32>(), h.parse::<u32>()) {
                            if w > 0 && h > 0 {
                                p.video = Some((w, h));
                                break;
                            }
                        }
                    }
                }
                let words: Vec<&str> = desc.split([',', ' ']).filter(|w| !w.is_empty()).collect();
                for pair in words.windows(2) {
                    if pair[1] == "fps" {
                        p.fps = pair[0].parse().ok();
                    }
                }
            } else if l.contains("Audio:") {
                p.audio = true;
            }
        }
    }
    p
}

/// The picture size the player decodes to: the video's size, made to fit in
/// 1280 x 720, with even sides.
pub fn decode_size((w, h): (u32, u32)) -> (u32, u32) {
    let s = (1280.0 / w as f64).min(720.0 / h as f64).min(1.0);
    let even = |v: f64| ((v.round() as u32) / 2 * 2).max(2);
    (even(w as f64 * s), even(h as f64 * s))
}

// ---------------------------------------------------------------- sound

struct Sound {
    queue: VecDeque<f32>,
    /// Frames (one sample per channel) played since the last start.
    played: u64,
    paused: bool,
    volume: f32,
    /// The reader has nothing more to give.
    ended: bool,
}

struct Output {
    _stream: cpal::Stream,
    rate: u32,
    channels: u16,
}

fn open_output(sound: Arc<Mutex<Sound>>) -> Result<Output, String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let host = cpal::default_host();
    let dev = host.default_output_device().ok_or("no sound device")?;
    let cfg = dev.default_output_config().map_err(|e| e.to_string())?;
    let rate = cfg.sample_rate().0;
    let channels = cfg.channels();
    let format = cfg.sample_format();
    let config: cpal::StreamConfig = cfg.into();
    let err = |e| eprintln!("sound: {e}");
    fn fill<T: Copy>(sound: &Mutex<Sound>, data: &mut [T], channels: usize, conv: impl Fn(f32) -> T, zero: T) {
        let mut s = sound.lock().unwrap();
        if s.paused {
            data.fill(zero);
            return;
        }
        let vol = s.volume;
        let mut taken = 0usize;
        for out in data.iter_mut() {
            match s.queue.pop_front() {
                Some(v) => {
                    *out = conv((v * vol).clamp(-1.0, 1.0));
                    taken += 1;
                }
                None => *out = zero,
            }
        }
        s.played += (taken / channels.max(1)) as u64;
    }
    let ch = channels as usize;
    let stream = match format {
        cpal::SampleFormat::F32 => {
            let s = sound.clone();
            dev.build_output_stream(&config, move |d: &mut [f32], _| fill(&s, d, ch, |v| v, 0.0), err, None)
        }
        cpal::SampleFormat::I16 => {
            let s = sound.clone();
            dev.build_output_stream(&config, move |d: &mut [i16], _| fill(&s, d, ch, |v| (v * i16::MAX as f32) as i16, 0), err, None)
        }
        cpal::SampleFormat::U16 => {
            let s = sound.clone();
            dev.build_output_stream(&config, move |d: &mut [u16], _| fill(&s, d, ch, |v| ((v + 1.0) * 0.5 * u16::MAX as f32) as u16, u16::MAX / 2), err, None)
        }
        other => return Err(format!("sample format {other:?}")),
    }
    .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok(Output { _stream: stream, rate, channels })
}

// ---------------------------------------------------------------- player

pub struct Frame {
    pub index: u64,
    pub size: (u32, u32),
    pub rgba: Vec<u8>,
}

pub struct Player {
    exe: PathBuf,
    file: PathBuf,
    pub info: Probe,
    size: (u32, u32),
    fps: f64,
    sound: Arc<Mutex<Sound>>,
    output: Option<Output>,
    pub sound_error: Option<String>,
    children: Vec<Child>,
    stop: Arc<AtomicBool>,
    frames: Option<Receiver<Frame>>,
    pending: Option<Frame>,
    video_done: bool,
    /// Where the current run started, and the wall clock for files without sound.
    start: f64,
    wall: Option<Instant>,
    wall_base: f64,
    paused: bool,
    ended: bool,
    /// After a jump while paused, one frame is still shown.
    need_still: bool,
}

impl Player {
    pub fn open(exe: PathBuf, file: PathBuf, info: Probe, volume: f32) -> Player {
        let size = info.video.map(decode_size).unwrap_or((0, 0));
        let fps = info.fps.filter(|f| *f > 1.0).unwrap_or(30.0).min(30.0);
        let sound = Arc::new(Mutex::new(Sound { queue: VecDeque::new(), played: 0, paused: false, volume, ended: !info.audio }));
        let (output, sound_error) = if info.audio {
            match open_output(sound.clone()) {
                Ok(o) => (Some(o), None),
                Err(e) => (None, Some(e)),
            }
        } else {
            (None, None)
        };
        let mut p = Player {
            exe,
            file,
            info,
            size,
            fps,
            sound,
            output,
            sound_error,
            children: Vec::new(),
            stop: Arc::new(AtomicBool::new(false)),
            frames: None,
            pending: None,
            video_done: true,
            start: 0.0,
            wall: None,
            wall_base: 0.0,
            paused: false,
            ended: false,
            need_still: false,
        };
        p.run_from(0.0);
        p
    }

    fn kill(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for mut c in self.children.drain(..) {
            let _ = c.kill();
            let _ = c.wait();
        }
        self.frames = None;
        self.pending = None;
    }

    fn run_from(&mut self, t: f64) {
        self.kill();
        let stop = Arc::new(AtomicBool::new(false));
        self.stop = stop.clone();
        self.start = t;
        self.ended = false;
        self.need_still = true;
        self.wall_base = t;
        self.wall = if self.paused { None } else { Some(Instant::now()) };
        {
            let mut s = self.sound.lock().unwrap();
            s.queue.clear();
            s.played = 0;
            s.ended = self.output.is_none();
            s.paused = self.paused;
        }
        let at = format!("{t:.3}");
        if let Some((w, h)) = self.info.video.map(|_| self.size) {
            let child = ffmpeg(&self.exe)
                .args(["-loglevel", "error", "-ss", &at])
                .arg("-i")
                .arg(&self.file)
                .args(["-map", "0:v:0", "-an", "-sn", "-vf"])
                .arg(format!("fps={},scale={w}:{h}:flags=bilinear", self.fps))
                .args(["-f", "rawvideo", "-pix_fmt", "rgba", "-"])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn();
            if let Ok(mut child) = child {
                let mut out = child.stdout.take().unwrap();
                let (tx, rx) = sync_channel::<Frame>(6);
                let stop = stop.clone();
                std::thread::spawn(move || {
                    let len = (w * h * 4) as usize;
                    for index in 0.. {
                        let mut buf = vec![0u8; len];
                        if stop.load(Ordering::Relaxed) || out.read_exact(&mut buf).is_err() {
                            break;
                        }
                        if tx.send(Frame { index, size: (w, h), rgba: buf }).is_err() {
                            break;
                        }
                    }
                });
                self.frames = Some(rx);
                self.video_done = false;
                self.children.push(child);
            }
        } else {
            self.video_done = true;
        }
        if let Some(o) = &self.output {
            let child = ffmpeg(&self.exe)
                .args(["-loglevel", "error", "-ss", &at])
                .arg("-i")
                .arg(&self.file)
                .args(["-map", "0:a:0", "-vn", "-sn", "-f", "f32le"])
                .args(["-ac", &o.channels.to_string(), "-ar", &o.rate.to_string(), "-"])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn();
            match child {
                Ok(mut child) => {
                    let mut out = child.stdout.take().unwrap();
                    let sound = self.sound.clone();
                    // About a second of sound waits in the queue.
                    let cap = (o.rate as usize) * (o.channels as usize);
                    std::thread::spawn(move || {
                        let mut buf = vec![0u8; 16 * 1024];
                        let mut carry: Vec<u8> = Vec::new();
                        loop {
                            if stop.load(Ordering::Relaxed) {
                                return;
                            }
                            if sound.lock().unwrap().queue.len() > cap {
                                std::thread::sleep(std::time::Duration::from_millis(15));
                                continue;
                            }
                            match out.read(&mut buf) {
                                Ok(0) | Err(_) => break,
                                Ok(n) => {
                                    carry.extend_from_slice(&buf[..n]);
                                    let whole = carry.len() / 4 * 4;
                                    let mut s = sound.lock().unwrap();
                                    for c in carry[..whole].chunks_exact(4) {
                                        s.queue.push_back(f32::from_le_bytes([c[0], c[1], c[2], c[3]]));
                                    }
                                    drop(s);
                                    carry.drain(..whole);
                                }
                            }
                        }
                        if !stop.load(Ordering::Relaxed) {
                            sound.lock().unwrap().ended = true;
                        }
                    });
                    self.children.push(child);
                }
                Err(_) => self.sound.lock().unwrap().ended = true,
            }
        }
    }

    /// Where playback is, in seconds.
    pub fn position(&self) -> f64 {
        let pos = if let Some(o) = &self.output {
            self.start + self.sound.lock().unwrap().played as f64 / o.rate as f64
        } else {
            self.wall_base + self.wall.map(|w| w.elapsed().as_secs_f64()).unwrap_or(0.0)
        };
        match self.info.duration {
            Some(d) => pos.min(d),
            None => pos,
        }
    }

    pub fn paused(&self) -> bool {
        self.paused || self.ended
    }

    pub fn set_paused(&mut self, paused: bool) {
        if self.ended && !paused {
            // Play again from the start.
            self.paused = false;
            self.run_from(0.0);
            return;
        }
        if paused == self.paused {
            return;
        }
        if paused {
            self.wall_base = self.position();
            self.wall = None;
        } else {
            self.wall = Some(Instant::now());
        }
        self.paused = paused;
        self.sound.lock().unwrap().paused = paused;
    }

    pub fn seek(&mut self, t: f64) {
        let t = match self.info.duration {
            Some(d) => t.clamp(0.0, (d - 0.05).max(0.0)),
            None => t.max(0.0),
        };
        self.run_from(t);
    }

    pub fn set_volume(&mut self, v: f32) {
        self.sound.lock().unwrap().volume = v.clamp(0.0, 1.0);
    }

    /// The frame to show now, if it changed. Also notices the end.
    pub fn next_frame(&mut self) -> Option<Frame> {
        let pos = self.position();
        let mut show = None;
        if !self.video_done && !self.paused {
            loop {
                if self.pending.is_none() {
                    match self.frames.as_ref().map(|r| r.try_recv()) {
                        Some(Ok(f)) => self.pending = Some(f),
                        Some(Err(TryRecvError::Disconnected)) | None => {
                            self.video_done = true;
                            break;
                        }
                        Some(Err(TryRecvError::Empty)) => break,
                    }
                }
                let due = self.start + self.pending.as_ref().unwrap().index as f64 / self.fps;
                if due <= pos + 0.5 / self.fps {
                    show = self.pending.take();
                } else {
                    break;
                }
            }
        } else if !self.video_done && self.paused && self.need_still {
            // Right after a jump while paused: show the first frame (and keep
            // the count right for when playback goes on).
            if let Some(Ok(f)) = self.frames.as_ref().map(|r| r.try_recv()) {
                self.need_still = false;
                show = Some(f);
            }
        }
        if show.is_some() {
            self.need_still = false;
        }
        let sound_done = {
            let s = self.sound.lock().unwrap();
            s.ended && s.queue.is_empty()
        };
        let past_end = self.info.duration.is_some_and(|d| pos >= d - 0.05);
        if !self.paused && ((self.video_done && sound_done) || past_end) {
            if !self.ended {
                self.ended = true;
                self.wall_base = self.position();
                self.wall = None;
            }
        }
        show
    }

    pub fn frame_interval(&self) -> f64 {
        1.0 / self.fps
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.kill();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_ffmpeg_says() {
        let text = "Input #0, mov,mp4,m4a,3gp,3g2,mj2, from 'a.mp4':\n  Duration: 00:11:05.27, start: 0.000000, bitrate: 261 kb/s\n  Stream #0:0[0x1](und): Video: h264 (Main) (avc1 / 0x31637661), yuv420p(tv, bt709, progressive), 1920x1080 [SAR 1:1 DAR 16:9], 41 kb/s, 23.98 fps, 23.98 tbr, 24k tbn (default)\n  Stream #0:1[0x2](und): Audio: aac (LC) (mp4a / 0x6134706D), 44100 Hz, stereo, fltp, 127 kb/s (default)\nAt least one output file must be specified";
        let p = parse_probe(text);
        assert_eq!(p.video, Some((1920, 1080)));
        assert_eq!(p.fps, Some(23.98));
        assert!(p.audio);
        assert!((p.duration.unwrap() - 665.27).abs() < 0.001);
        // A song with its cover picture: sound only.
        let mp3 = "  Duration: 00:03:00.00, start: 0.0\n  Stream #0:0: Audio: mp3, 44100 Hz, stereo, fltp, 320 kb/s\n  Stream #0:1: Video: mjpeg (Baseline), yuvj420p(pc), 600x600 [SAR 1:1 DAR 1:1], 90k tbr, 90k tbn (attached pic)";
        let p = parse_probe(mp3);
        assert_eq!(p.video, None);
        assert!(p.audio);
        assert_eq!(decode_size((1920, 1080)), (1280, 720));
        assert_eq!(decode_size((854, 480)), (854, 480));
        assert_eq!(decode_size((1080, 1920)), (404, 720));
    }
}
