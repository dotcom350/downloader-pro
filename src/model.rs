//! Data kept between runs: downloads, settings and the category rules.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Connection counts offered in the menus.
pub const CONNECTION_CHOICES: [u32; 7] = [1, 2, 4, 8, 16, 24, 32];
/// Default number of connections for one download (original: 8).
pub const DEFAULT_CONNECTIONS: u32 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Hash)]
pub enum Category {
    General,
    Compressed,
    Documents,
    Music,
    Programs,
    Video,
}

impl Category {
    pub const ALL: [Category; 6] = [
        Category::General,
        Category::Compressed,
        Category::Documents,
        Category::Music,
        Category::Programs,
        Category::Video,
    ];

    /// Name shown in the window.
    pub fn label(self) -> &'static str {
        use crate::i18n::t;
        match self {
            Category::General => t("cat.general"),
            Category::Compressed => t("cat.compressed"),
            Category::Documents => t("cat.documents"),
            Category::Music => t("cat.music"),
            Category::Programs => t("cat.programs"),
            Category::Video => t("cat.video"),
        }
    }

    /// Outline icon for the sidebar.
    pub fn nav_icon(self) -> &'static str {
        match self {
            Category::General => "settings",
            Category::Compressed => "layers",
            Category::Documents => "document-text",
            Category::Music => "music-note",
            Category::Programs => "grid",
            Category::Video => "video-square",
        }
    }

    /// Icon drawn in white on the file-type tile.
    pub fn icon_name(self) -> &'static str {
        match self {
            Category::General => "file",
            Category::Compressed => "file-zip",
            Category::Documents => "document-text",
            Category::Music => "music-note",
            Category::Programs => "package",
            Category::Video => "play-filled",
        }
    }

    /// Colour of the file-type tile.
    pub fn color(self) -> eframe::egui::Color32 {
        use eframe::egui::Color32;
        match self {
            Category::General => Color32::from_rgb(100, 112, 140),
            Category::Compressed => Color32::from_rgb(232, 146, 20),
            Category::Documents => Color32::from_rgb(52, 120, 246),
            Category::Music => Color32::from_rgb(226, 72, 150),
            Category::Programs => Color32::from_rgb(18, 170, 120),
            Category::Video => Color32::from_rgb(151, 92, 255),
        }
    }

    /// Subfolder of the download folder this category saves into.
    pub fn folder(self) -> Option<&'static str> {
        match self {
            Category::General => None,
            Category::Compressed => Some("Comprimidos"),
            Category::Documents => Some("Documentos"),
            Category::Music => Some("Música"),
            Category::Programs => Some("Programas"),
            Category::Video => Some("Vídeo"),
        }
    }

    /// Extension masks, the same lists the original uses.
    pub fn masks(self) -> &'static str {
        match self {
            Category::General => "",
            Category::Compressed => "zip rar r0* r1* arj gz sit sitx sea ace bz2 7z",
            Category::Documents => "doc pdf ppt pps docx pptx",
            Category::Music => "mp3 wav wma mpa ram ra aac aif m4a tsa",
            Category::Programs => "exe msi",
            Category::Video => {
                "avi mpg mpe mpeg asf wmv mov qt rm mp4 flv m4v webm ogv ogg mkv ts tsv"
            }
        }
    }

    pub fn for_file(name: &str) -> Category {
        let ext = match name.rsplit_once('.') {
            Some((_, e)) => e.to_ascii_lowercase(),
            None => return Category::General,
        };
        for cat in Category::ALL {
            if cat.masks().split_whitespace().any(|m| mask_matches(m, &ext)) {
                return cat;
            }
        }
        Category::General
    }
}

/// Matches an extension against a mask where `*` means "anything".
fn mask_matches(mask: &str, ext: &str) -> bool {
    match mask.find('*') {
        None => mask == ext,
        Some(i) => {
            let (pre, post) = (&mask[..i], &mask[i + 1..]);
            ext.len() >= pre.len() + post.len() && ext.starts_with(pre) && ext.ends_with(post)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Status {
    Queued,
    Connecting,
    Downloading,
    Paused,
    Complete,
    Error(String),
}

impl Status {
    pub fn is_active(&self) -> bool {
        matches!(self, Status::Connecting | Status::Downloading)
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Segment {
    pub start: u64,
    pub pos: u64,
    pub end: u64,
}

impl Segment {
    pub fn remaining(&self) -> u64 {
        self.end.saturating_sub(self.pos)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Download {
    pub id: u64,
    pub url: String,
    pub file_name: String,
    /// The person typed a name: the server's name doesn't replace it.
    #[serde(default)]
    pub name_fixed: bool,
    pub save_dir: String,
    /// The folder follows the category (it wasn't chosen by hand).
    #[serde(default = "yes")]
    pub auto_dir: bool,
    pub category: Category,
    pub size: Option<u64>,
    pub downloaded: u64,
    pub status: Status,
    pub resumable: Option<bool>,
    pub segments: Vec<Segment>,
    pub connections: u32,
    pub in_queue: bool,
    pub added: String,
    pub last_try: String,
    pub description: String,
    /// The web page the link came from (some servers only answer with it).
    #[serde(default)]
    pub referer: String,
    /// YouTube and similar: the quality asked of the yt-dlp helper.
    #[serde(default)]
    pub yt_format: Option<String>,
}

fn player_volume() -> f32 {
    0.8
}

fn yes() -> bool {
    true
}

fn ten() -> u32 {
    10
}

impl Download {
    pub fn part_path(&self) -> PathBuf {
        Path::new(&self.save_dir).join(format!("{}.part", self.file_name))
    }
    pub fn final_path(&self) -> PathBuf {
        Path::new(&self.save_dir).join(&self.file_name)
    }
    /// Files an unfinished download left behind: its own `.part`, and the
    /// pieces the YouTube helper writes next to it (`name.f137.mp4.part`,
    /// `name.mp4.ytdl`, `name.temp.mp4`...). Never a finished file.
    pub fn leftovers(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        if self.status == Status::Complete {
            return out;
        }
        let part = self.part_path();
        if part.is_file() {
            out.push(part);
        }
        let stem = match self.file_name.rsplit_once('.') {
            Some((s, e)) if !s.is_empty() && e.len() <= 5 => s,
            _ => self.file_name.as_str(),
        };
        if self.yt_format.is_some() && !stem.contains("%(") && !stem.trim().is_empty() {
            let prefix = format!("{}.", sanitize(stem));
            if let Ok(entries) = std::fs::read_dir(&self.save_dir) {
                for e in entries.flatten() {
                    let name = e.file_name().to_string_lossy().into_owned();
                    let temp = name.ends_with(".part") || name.contains(".part-Frag") || name.ends_with(".ytdl") || name.contains(".temp.");
                    if temp && name.starts_with(&prefix) && e.path().is_file() {
                        out.push(e.path());
                    }
                }
            }
        }
        out.sort();
        out.dedup();
        out
    }
    pub fn progress(&self) -> Option<f32> {
        match self.size {
            Some(s) if s > 0 => Some((self.downloaded as f64 / s as f64).min(1.0) as f32),
            _ => None,
        }
    }
}

/// Corner of the screen where the floating activity window appears.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Corner {
    #[default]
    BottomRight,
    BottomLeft,
    TopRight,
    TopLeft,
}

impl Corner {
    pub const ALL: [Corner; 4] = [Corner::BottomRight, Corner::BottomLeft, Corner::TopRight, Corner::TopLeft];
    pub fn label(self) -> &'static str {
        use crate::i18n::t;
        match self {
            Corner::BottomRight => t("corner.bottom_right"),
            Corner::BottomLeft => t("corner.bottom_left"),
            Corner::TopRight => t("corner.top_right"),
            Corner::TopLeft => t("corner.top_left"),
        }
    }
}

/// How long the "finished" notice stays, in seconds (0: until it's closed).
pub const CLOSE_CHOICES: [u32; 4] = [5, 10, 30, 0];

/// Extra list columns the person can show (the list always has File, Size,
/// Status, Last attempt and Actions).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Columns {
    pub remaining: bool,
    pub speed: bool,
    pub description: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub download_dir: String,
    pub connections: u32,
    pub limiter_on: bool,
    pub limit_kbps: u32,
    pub queue_parallel: u32,
    pub retries: u32,
    pub timeout_secs: u64,
    pub sched_on: bool,
    pub sched_start: String,
    pub sched_stop_on: bool,
    pub sched_stop: String,
    #[serde(default)]
    pub dark: bool,
    /// Offer to download links the person copies.
    #[serde(default = "yes")]
    pub watch_clipboard: bool,
    /// Light, dark or like the system.
    #[serde(default)]
    pub theme: crate::theme::ThemeMode,
    /// The person's language. Empty until chosen (in the installer or in
    /// Settings); then the system's language is used.
    #[serde(default)]
    pub language: Option<crate::i18n::Lang>,
    #[serde(default)]
    pub columns: Columns,
    /// A folder the person chose for every download ("remember this
    /// folder"); instead of the category folders inside `download_dir`.
    #[serde(default)]
    pub fixed_dir: Option<String>,
    /// Closing the window keeps the app running in the background (with its
    /// icon in the notification area), so it keeps receiving the browser's links.
    #[serde(default = "yes")]
    pub run_in_background: bool,
    /// Look for new versions (GitHub releases) and download them in the background.
    #[serde(default = "yes")]
    pub auto_update: bool,
    /// The notice about running in the background was already shown once.
    #[serde(default)]
    pub background_hint_shown: bool,
    /// A small floating window shows the downloads in progress while the
    /// main window isn't in front.
    #[serde(default = "yes")]
    pub progress_popup: bool,
    /// Blur what's behind dialogs (otherwise it is only darkened).
    #[serde(default = "yes")]
    pub blur_dialogs: bool,
    /// "Open" shows videos, music, pictures, PDF, text and Word files in the
    /// app's own viewer (otherwise in their Windows program).
    #[serde(default = "yes")]
    pub use_viewer: bool,
    /// Volume of the built-in player (0 to 1).
    #[serde(default = "player_volume")]
    pub player_volume: f32,
    /// The same window says when a download finishes, with buttons to open
    /// the file or its folder.
    #[serde(default = "yes")]
    pub finished_popup: bool,
    #[serde(default)]
    pub popup_corner: Corner,
    /// Seconds the "finished" notice stays (0: until it's closed).
    #[serde(default = "ten")]
    pub popup_close_secs: u32,
    /// Also a Windows notification when a download finishes.
    #[serde(default)]
    pub windows_notice: bool,
    /// Starting with Windows (kept in the Windows registry, not in this file;
    /// only carried here while Settings is being edited).
    #[serde(skip)]
    pub autostart: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            download_dir: default_download_dir().to_string_lossy().into_owned(),
            connections: DEFAULT_CONNECTIONS,
            limiter_on: false,
            limit_kbps: 1024,
            queue_parallel: 1,
            retries: 10,
            timeout_secs: 30,
            sched_on: false,
            sched_start: "02:00".into(),
            sched_stop_on: false,
            sched_stop: "07:00".into(),
            dark: true,
            watch_clipboard: true,
            theme: crate::theme::ThemeMode::System,
            language: None,
            columns: Columns::default(),
            fixed_dir: None,
            run_in_background: true,
            auto_update: true,
            background_hint_shown: false,
            progress_popup: true,
            blur_dialogs: true,
            use_viewer: true,
            player_volume: player_volume(),
            finished_popup: true,
            popup_corner: Corner::BottomRight,
            popup_close_secs: 10,
            windows_notice: false,
            autostart: false,
        }
    }
}

impl Settings {
    pub fn dir_for(&self, cat: Category) -> String {
        if let Some(d) = self.fixed_dir.as_deref().filter(|d| !d.trim().is_empty()) {
            return d.to_string();
        }
        let base = PathBuf::from(&self.download_dir);
        match cat.folder() {
            Some(f) => base.join(f).to_string_lossy().into_owned(),
            None => base.to_string_lossy().into_owned(),
        }
    }
}

fn default_download_dir() -> PathBuf {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join("Downloads").join("Downloader Pro")
}

pub fn data_dir() -> PathBuf {
    // Lets tests and the installer's checks use a separate folder.
    if let Some(d) = std::env::var_os("DESCARGADOR_DATA_DIR").filter(|d| !d.is_empty()) {
        return PathBuf::from(d);
    }
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("DescargadorModerno")
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub settings: Settings,
    pub downloads: Vec<Download>,
    pub next_id: u64,
}

pub fn load() -> Saved {
    let path = data_dir().join("datos.json");
    let mut saved: Saved = std::fs::read_to_string(&path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    for d in &mut saved.downloads {
        if d.status.is_active() {
            d.status = Status::Paused;
        }
        if d.id >= saved.next_id {
            saved.next_id = d.id + 1;
        }
    }
    saved
}

pub fn store(saved: &Saved) {
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(text) = serde_json::to_string_pretty(saved) {
        let tmp = dir.join("datos.json.tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, dir.join("datos.json"));
        }
    }
}

// ---------- formatting ----------

pub fn fmt_size(b: u64) -> String {
    use crate::i18n::fmt_num;
    let b = b as f64;
    if b < 1024.0 {
        format!("{} B", fmt_num(b, 0))
    } else if b < 1024.0 * 1024.0 {
        format!("{} KB", fmt_num(b / 1024.0, 2))
    } else if b < 1024.0 * 1024.0 * 1024.0 {
        format!("{} MB", fmt_num(b / 1024.0 / 1024.0, 2))
    } else {
        format!("{} GB", fmt_num(b / 1024.0 / 1024.0 / 1024.0, 2))
    }
}

pub fn fmt_rate(bps: f64) -> String {
    use crate::i18n::fmt_num;
    if bps <= 0.0 {
        return String::new();
    }
    if bps < 1024.0 * 1024.0 {
        format!("{} KB/s", fmt_num(bps / 1024.0, 1))
    } else {
        format!("{} MB/s", fmt_num(bps / 1024.0 / 1024.0, 2))
    }
}

/// Same shape as the original's "%d min %d sec" / "%d sec" (units are the
/// same in English and Spanish).
pub fn fmt_left(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, (secs / 60) % 60, secs % 60);
    if h > 0 {
        format!("{} h {} min", h, m)
    } else if m > 0 {
        format!("{} min {} s", m, s)
    } else {
        format!("{} s", s)
    }
}

pub fn now_text() -> String {
    chrono::Local::now().format("%d/%m/%Y %H:%M").to_string()
}

/// File name from the last part of a web address, decoded and made safe.
pub fn name_from_url(url: &str) -> String {
    let no_query = url.split(['?', '#']).next().unwrap_or(url);
    let after_scheme = no_query.split_once("://").map(|x| x.1).unwrap_or(no_query);
    let last = after_scheme
        .split_once('/')
        .map(|(_, p)| p.rsplit('/').next().unwrap_or(""))
        .unwrap_or("");
    let decoded = percent_decode(last);
    let clean = sanitize(&decoded);
    if clean.is_empty() {
        let host = after_scheme.split('/').next().unwrap_or("descarga");
        format!("{}.html", sanitize(host))
    } else {
        clean
    }
}

/// A copied text that is a link to a file worth offering to download.
pub fn looks_downloadable(text: &str) -> Option<String> {
    let t = text.trim();
    if t.contains(char::is_whitespace) || !(t.starts_with("http://") || t.starts_with("https://")) {
        return None;
    }
    let name = name_from_url(t);
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    const EXTRA: [&str; 10] = ["iso", "img", "dmg", "apk", "deb", "rpm", "bin", "xz", "tar", "torrent"];
    if Category::for_file(&name) != Category::General || EXTRA.contains(&ext.as_str()) {
        Some(t.to_string())
    } else {
        None
    }
}

pub fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("zz");
            if let Ok(v) = u8::from_str_radix(hex, 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn sanitize(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    s.trim().trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn categories() {
        assert_eq!(Category::for_file("a.ZIP"), Category::Compressed);
        assert_eq!(Category::for_file("a.r01"), Category::Compressed);
        assert_eq!(Category::for_file("a.mkv"), Category::Video);
        assert_eq!(Category::for_file("a.txt"), Category::General);
    }
    #[test]
    fn names() {
        assert_eq!(name_from_url("https://x.org/a/b%20c.zip?x=1"), "b c.zip");
        assert_eq!(name_from_url("https://x.org/"), "x.org.html");
    }
    #[test]
    fn older_and_partial_files_still_load() {
        // A file from before language/columns existed.
        let old = r#"{"settings":{"download_dir":"C:/D","connections":8,"limiter_on":false,"limit_kbps":1024,
            "queue_parallel":1,"retries":10,"timeout_secs":30,"sched_on":false,"sched_start":"02:00",
            "sched_stop_on":false,"sched_stop":"07:00","dark":true,"watch_clipboard":true,"theme":"Dark"},
            "downloads":[],"next_id":3}"#;
        let s: Saved = serde_json::from_str(old).unwrap();
        assert_eq!(s.settings.language, None);
        assert_eq!(s.settings.theme, crate::theme::ThemeMode::Dark);
        assert_eq!(s.next_id, 3);
        // What the installer writes on a fresh install.
        let fresh: Saved = serde_json::from_str(r#"{"settings":{"language":"es"}}"#).unwrap();
        assert_eq!(fresh.settings.language, Some(crate::i18n::Lang::Es));
        assert_eq!(fresh.settings.connections, DEFAULT_CONNECTIONS);
        assert!(fresh.downloads.is_empty());
        // Older files run in the background by default and keep category folders.
        assert!(s.settings.run_in_background && s.settings.fixed_dir.is_none());
        // ...and get the floating progress window and "finished" notice.
        assert!(s.settings.progress_popup && s.settings.finished_popup && !s.settings.windows_notice);
        assert!(s.settings.blur_dialogs && s.settings.use_viewer);
        assert_eq!((s.settings.popup_corner, s.settings.popup_close_secs), (Corner::BottomRight, 10));
    }

    #[test]
    fn leftovers_of_unfinished_downloads_never_include_finished_files() {
        let dir = std::env::temp_dir().join(format!("dp-leftovers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for f in ["Clip.mp4", "Clip.f137.mp4.part", "Clip.f140.m4a.part-Frag3", "Clip.mp4.ytdl", "Clip.temp.mp4", "Other.mp4.part", "a.zip.part", "a.zip"] {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        let base = Download {
            id: 1, url: "https://x.org/a.zip".into(), file_name: "a.zip".into(), name_fixed: false,
            save_dir: dir.to_string_lossy().into_owned(), auto_dir: true, category: Category::General,
            size: None, downloaded: 0, status: Status::Paused, resumable: None, segments: vec![],
            connections: 8, in_queue: false, added: String::new(), last_try: String::new(),
            description: String::new(), referer: String::new(), yt_format: None,
        };
        let names = |d: &Download| -> Vec<String> {
            d.leftovers().iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect()
        };
        assert_eq!(names(&base), ["a.zip.part"]);
        let yt = Download { file_name: "Clip.mp4".into(), yt_format: Some("bv*+ba".into()), ..base.clone() };
        assert_eq!(names(&yt), ["Clip.f137.mp4.part", "Clip.f140.m4a.part-Frag3", "Clip.mp4.ytdl", "Clip.temp.mp4"]);
        // A finished download leaves nothing to clean up.
        assert!(Download { status: Status::Complete, ..yt }.leftovers().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_remembered_folder_is_used_for_every_category() {
        let mut s = Settings { download_dir: "C:/D".into(), ..Settings::default() };
        assert_ne!(s.dir_for(Category::Video), s.dir_for(Category::Music));
        s.fixed_dir = Some("E:/Mis videos".into());
        assert_eq!(s.dir_for(Category::Video), "E:/Mis videos");
        assert_eq!(s.dir_for(Category::General), "E:/Mis videos");
        // The edit-only autostart flag is never written to the file.
        s.autostart = true;
        assert!(!serde_json::to_string(&s).unwrap().contains("autostart"));
    }

    #[test]
    fn clipboard_links() {
        assert!(looks_downloadable("https://x.org/a.zip").is_some());
        assert!(looks_downloadable(" https://x.org/v.mp4?x=1 ").is_some());
        assert!(looks_downloadable("https://x.org/page.html").is_none());
        assert!(looks_downloadable("hola https://x.org/a.zip").is_none());
    }
}
