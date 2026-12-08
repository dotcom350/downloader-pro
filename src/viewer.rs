//! The built-in viewer: plays video and audio, and shows pictures, PDF files,
//! text and Word documents, in a window of its own.
//!
//! - Video and audio: `player.rs` (FFmpeg + the sound card).
//! - Pictures: the `image` crate (PNG, JPEG, GIF, WebP, BMP, ICO, TIFF).
//! - PDF: the PDF reader built into Windows (Windows.Data.Pdf), page by page
//!   as they come into view.
//! - Text: shown as it is (UTF-8, UTF-16 or Windows-1252), up to 2 MB.
//! - Word (.docx): its text, paragraph by paragraph.

use crate::i18n::{self, t, tf};
use crate::player::{self, Player};
use crate::theme::{self, button, icon_button, ButtonKind, Palette};
use eframe::egui::{self, pos2, vec2, Color32, ColorImage, Rect, RichText, Sense, Stroke, TextureHandle, TextureOptions, Vec2};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Video,
    Audio,
    Image,
    Pdf,
    Text,
    Word,
}

const VIDEO: &[&str] = &["mp4", "m4v", "mkv", "webm", "mov", "avi", "wmv", "flv", "ts", "m2ts", "mts", "3gp", "mpg", "mpeg", "ogv", "vob"];
const AUDIO: &[&str] = &["mp3", "m4a", "aac", "wav", "flac", "ogg", "oga", "opus", "wma", "aiff", "aif", "ac3", "mka", "amr"];
const IMAGE: &[&str] = &["png", "jpg", "jpeg", "jfif", "gif", "webp", "bmp", "ico", "tif", "tiff"];
const TEXT: &[&str] = &[
    "txt", "md", "markdown", "log", "json", "csv", "tsv", "xml", "html", "htm", "css", "js", "mjs", "ini", "cfg", "conf", "toml", "yaml", "yml",
    "srt", "vtt", "ass", "rs", "py", "java", "c", "h", "cpp", "hpp", "cs", "go", "rb", "php", "sh", "bat", "cmd", "ps1", "sql", "nfo", "m3u", "m3u8",
];

/// What the viewer does with this file (None: it opens in its own program).
pub fn kind_of(path: &Path) -> Option<Kind> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    let e = ext.as_str();
    if VIDEO.contains(&e) {
        Some(Kind::Video)
    } else if AUDIO.contains(&e) {
        Some(Kind::Audio)
    } else if IMAGE.contains(&e) {
        Some(Kind::Image)
    } else if e == "pdf" {
        cfg!(windows).then_some(Kind::Pdf)
    } else if e == "docx" {
        Some(Kind::Word)
    } else if TEXT.contains(&e) {
        Some(Kind::Text)
    } else {
        None
    }
}

const TEXT_LIMIT: usize = 2 * 1024 * 1024;

/// Text in any of the encodings Windows files usually have. `cut`: the
/// bytes are the start of a longer file (the last character may be split).
pub fn decode_text(bytes: &[u8], cut: bool) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    let utf16 = |rest: &[u8], le: bool| {
        let units: Vec<u16> = rest.chunks_exact(2).map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) }).collect();
        String::from_utf16_lossy(&units)
    };
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return utf16(rest, true);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return utf16(rest, false);
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        // Cut in the middle of a character (the 2 MB limit): keep what's whole.
        Err(e) if cut && e.error_len().is_none() => String::from_utf8_lossy(&bytes[..e.valid_up_to()]).into_owned(),
        // Windows-1252 (Latin-1 plus a few signs).
        Err(_) => bytes.iter().map(|&b| cp1252(b)).collect(),
    }
}

fn cp1252(b: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8D}', 'Ž', '\u{8F}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š',
        '›', 'œ', '\u{9D}', 'ž', 'Ÿ',
    ];
    if (0x80..0xA0).contains(&b) {
        HIGH[(b - 0x80) as usize]
    } else {
        b as char
    }
}

/// The text of a Word document: one line per paragraph.
pub fn word_text(path: &Path) -> Result<String, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    let mut xml = String::new();
    {
        use std::io::Read;
        let mut doc = zip.by_name("word/document.xml").map_err(|e| e.to_string())?;
        doc.read_to_string(&mut xml).map_err(|e| e.to_string())?;
    }
    Ok(word_xml_text(&xml))
}

pub fn word_xml_text(xml: &str) -> String {
    let mut out = String::new();
    let mut rest = xml;
    let mut in_text = false;
    while let Some(i) = rest.find('<') {
        if in_text {
            out.push_str(&unescape(&rest[..i]));
        }
        let Some(j) = rest[i..].find('>') else { break };
        let tag = &rest[i + 1..i + j];
        let name = tag.trim_start_matches('/').split([' ', '/']).next().unwrap_or("");
        match name {
            "w:t" => in_text = !tag.starts_with('/') && !tag.ends_with('/'),
            "w:tab" => out.push('\t'),
            "w:br" | "w:cr" => out.push('\n'),
            "w:p" if tag.starts_with('/') || tag.ends_with('/') => out.push('\n'),
            _ => {}
        }
        rest = &rest[i + j + 1..];
    }
    out.trim_end().to_string()
}

fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let Some(j) = rest[i..].find(';') else {
            out.push_str(&rest[i..]);
            return out;
        };
        let ent = &rest[i + 1..i + j];
        let ch = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => ent
                .strip_prefix("#x")
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match ch {
            Some(c) => out.push(c),
            None => out.push_str(&rest[i..i + j + 1]),
        }
        rest = &rest[i + j + 1..];
    }
    out.push_str(rest);
    out
}

/// "4:07", "1:05:03".
pub fn fmt_time(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

// ---------------------------------------------------------------- PDF (Windows)

#[cfg(windows)]
mod pdf {
    use eframe::egui::ColorImage;
    use std::path::PathBuf;
    use std::sync::mpsc::{channel, Receiver, Sender};
    use windows::core::HSTRING;
    use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
    use windows::Storage::StorageFile;
    use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};

    pub struct Doc {
        /// Page sizes in points.
        pub sizes: Vec<(f32, f32)>,
        pub ask: Sender<(usize, u32)>,
        pub pages: Receiver<(usize, u32, ColorImage)>,
    }

    fn render(doc: &PdfDocument, index: usize, width: u32) -> windows::core::Result<Vec<u8>> {
        let page = doc.GetPage(index as u32)?;
        let opts = PdfPageRenderOptions::new()?;
        opts.SetDestinationWidth(width)?;
        let stream = InMemoryRandomAccessStream::new()?;
        page.RenderWithOptionsToStreamAsync(&stream, &opts)?.get()?;
        let size = stream.Size()? as u32;
        let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
        reader.LoadAsync(size)?.get()?;
        let mut bytes = vec![0u8; size as usize];
        reader.ReadBytes(&mut bytes)?;
        Ok(bytes)
    }

    /// Opens the file on a thread of its own, which then draws the pages asked for.
    pub fn open(path: PathBuf) -> Receiver<Result<Doc, String>> {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            }
            let opened = (|| -> windows::core::Result<(PdfDocument, Vec<(f32, f32)>)> {
                let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.get()?;
                let doc = PdfDocument::LoadFromFileAsync(&file)?.get()?;
                let mut sizes = Vec::new();
                for i in 0..doc.PageCount()? {
                    let s = doc.GetPage(i)?.Size()?;
                    sizes.push((s.Width, s.Height));
                }
                Ok((doc, sizes))
            })();
            let (doc, sizes) = match opened {
                Ok(v) => v,
                Err(e) => {
                    let _ = tx.send(Err(e.message().to_string()));
                    return;
                }
            };
            let (ask, asked) = channel::<(usize, u32)>();
            let (give, pages) = channel();
            if tx.send(Ok(Doc { sizes, ask, pages })).is_err() {
                return;
            }
            while let Ok(first) = asked.recv() {
                // The newest requests first: they are what is on screen now.
                let mut batch = vec![first];
                while let Ok(r) = asked.try_recv() {
                    batch.push(r);
                }
                for (i, w) in batch.into_iter().rev() {
                    let img = render(&doc, i, w).ok().and_then(|b| image::load_from_memory(&b).ok()).map(|im| {
                        let im = im.to_rgba8();
                        ColorImage::from_rgba_unmultiplied([im.width() as usize, im.height() as usize], im.as_raw())
                    });
                    if let Some(img) = img {
                        if give.send((i, w, img)).is_err() {
                            return;
                        }
                    }
                }
            }
        });
        rx
    }
}

// ---------------------------------------------------------------- the viewer

enum Loaded {
    Image(ColorImage),
    Text(String, bool),
    Media(PathBuf, player::Probe),
}

struct Media {
    player: Player,
    picture: Option<TextureHandle>,
    picture_size: Vec2,
    /// Being dragged on the time bar: where it would jump to.
    scrub: Option<f64>,
    volume: f32,
    muted: bool,
}

#[cfg(windows)]
struct Pdf {
    doc: pdf::Doc,
    pages: HashMap<usize, (u32, TextureHandle)>,
    asked: HashMap<usize, u32>,
    current: usize,
}

enum Content {
    Loading(Receiver<Result<Loaded, String>>),
    #[cfg(windows)]
    PdfLoading(Receiver<Result<pdf::Doc, String>>),
    Failed(String),
    Media(Box<Media>),
    Image(TextureHandle, Vec2),
    #[cfg(windows)]
    Pdf(Box<Pdf>),
    Text(String, bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    OpenWith,
    ShowFolder,
}

pub struct Viewer {
    pub path: PathBuf,
    name: String,
    kind: Kind,
    content: Content,
    /// Pictures and PDF: None fits the window.
    zoom: Option<f32>,
    fullscreen: bool,
    last_move: Instant,
    pub volume: f32,
    /// Asked to show the file in its folder or open it elsewhere.
    pub request: Option<Request>,
}

impl Viewer {
    pub fn open(path: PathBuf, volume: f32) -> Option<Viewer> {
        let kind = kind_of(&path)?;
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let content = match kind {
            #[cfg(windows)]
            Kind::Pdf => Content::PdfLoading(pdf::open(path.clone())),
            _ => {
                let (tx, rx) = channel();
                let p = path.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(load(&p, kind));
                });
                Content::Loading(rx)
            }
        };
        Some(Viewer { path, name, kind, content, zoom: None, fullscreen: false, last_move: Instant::now(), volume, request: None })
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let next = match &self.content {
            Content::Loading(rx) => match rx.try_recv() {
                Ok(Ok(Loaded::Image(img))) => {
                    let size = vec2(img.size[0] as f32, img.size[1] as f32);
                    Some(Content::Image(ctx.load_texture("viewer-image", img, TextureOptions::LINEAR), size))
                }
                Ok(Ok(Loaded::Text(s, cut))) => Some(Content::Text(s, cut)),
                Ok(Ok(Loaded::Media(exe, info))) => {
                    let player = Player::open(exe, self.path.clone(), info, self.volume);
                    Some(Content::Media(Box::new(Media { player, picture: None, picture_size: Vec2::ZERO, scrub: None, volume: self.volume, muted: false })))
                }
                Ok(Err(e)) => Some(Content::Failed(e)),
                Err(TryRecvError::Disconnected) => Some(Content::Failed(String::new())),
                Err(TryRecvError::Empty) => None,
            },
            #[cfg(windows)]
            Content::PdfLoading(rx) => match rx.try_recv() {
                Ok(Ok(doc)) if doc.sizes.is_empty() => Some(Content::Failed(String::new())),
                Ok(Ok(doc)) => Some(Content::Pdf(Box::new(Pdf { doc, pages: HashMap::new(), asked: HashMap::new(), current: 0 }))),
                Ok(Err(e)) => Some(Content::Failed(e)),
                Err(TryRecvError::Disconnected) => Some(Content::Failed(String::new())),
                Err(TryRecvError::Empty) => None,
            },
            _ => None,
        };
        if let Some(c) = next {
            self.content = c;
        }
    }

    /// Draws the viewer in its own window (or, for screenshots, in the main
    /// one). Returns false once it was closed.
    pub fn show(&mut self, ctx: &egui::Context, p: &Palette, in_main: bool) -> bool {
        let mut open = true;
        if in_main {
            self.contents(ctx, p, &mut open);
            return open;
        }
        let builder = egui::ViewportBuilder::default()
            .with_title(format!("{} · Downloader Pro", self.name))
            .with_inner_size([1000.0, 680.0])
            .with_min_inner_size([520.0, 360.0]);
        ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("viewer"), builder, |vctx, _| {
            if vctx.input(|i| i.viewport().close_requested()) {
                open = false;
            }
            self.contents(vctx, p, &mut open);
        });
        open
    }

    fn contents(&mut self, ctx: &egui::Context, p: &Palette, open: &mut bool) {
        self.poll(ctx);
        let media = matches!(self.content, Content::Media(_));
        let dark_stage = self.kind == Kind::Video && media;
        // Keyboard: Esc leaves full screen (or closes), F toggles it.
        let (esc, f) = ctx.input(|i| (i.key_pressed(egui::Key::Escape), i.key_pressed(egui::Key::F)));
        if esc {
            if self.fullscreen {
                self.set_fullscreen(ctx, false);
            } else {
                *open = false;
            }
        }
        if f && dark_stage {
            self.set_fullscreen(ctx, !self.fullscreen);
        }
        if ctx.input(|i| i.pointer.delta() != Vec2::ZERO || i.pointer.any_pressed()) {
            self.last_move = Instant::now();
        }
        let controls_visible = !self.fullscreen || self.last_move.elapsed() < Duration::from_millis(2500);

        if !self.fullscreen {
            egui::TopBottomPanel::top("viewer-top")
                .frame(egui::Frame::new().fill(p.surface).inner_margin(egui::Margin::symmetric(14, 10)).stroke(Stroke::new(1.0_f32, p.border)))
                .show(ctx, |ui| self.header(ui, p));
        }
        if media && controls_visible {
            let fill = if dark_stage { Color32::from_rgb(14, 14, 18) } else { p.surface };
            egui::TopBottomPanel::bottom("viewer-controls")
                .frame(egui::Frame::new().fill(fill).inner_margin(egui::Margin::symmetric(14, 10)))
                .show(ctx, |ui| self.controls(ui, ctx, p, dark_stage));
        }
        let bg = if dark_stage { Color32::BLACK } else { p.bg };
        egui::CentralPanel::default().frame(egui::Frame::new().fill(bg)).show(ctx, |ui| self.body(ui, ctx, p));

        match &self.content {
            Content::Media(m) if !m.player.paused() => ctx.request_repaint_after(Duration::from_secs_f64(m.player.frame_interval() / 2.0)),
            Content::Media(_) => ctx.request_repaint_after(Duration::from_millis(250)),
            Content::Loading(_) => ctx.request_repaint_after(Duration::from_millis(60)),
            #[cfg(windows)]
            Content::PdfLoading(_) | Content::Pdf(_) => ctx.request_repaint_after(Duration::from_millis(60)),
            _ => {}
        }
        if self.fullscreen && !controls_visible {
            ctx.set_cursor_icon(egui::CursorIcon::None);
        }
    }

    fn set_fullscreen(&mut self, ctx: &egui::Context, on: bool) {
        self.fullscreen = on;
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(on));
    }

    fn header(&mut self, ui: &mut egui::Ui, p: &Palette) {
        ui.horizontal(|ui| {
            let icon = match self.kind {
                Kind::Video => "video",
                Kind::Audio => "music-note",
                Kind::Image => "file",
                _ => "document-text",
            };
            ui.add(theme::icon_image(icon, 18.0, p.accent_text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if button(ui, p, ButtonKind::Secondary, Some("folder-open"), t("viewer.show_folder"), true).clicked() {
                    self.request = Some(Request::ShowFolder);
                }
                if button(ui, p, ButtonKind::Secondary, Some("link"), t("viewer.open_with"), true).clicked() {
                    self.request = Some(Request::OpenWith);
                }
                let zoomable = matches!(self.kind, Kind::Image | Kind::Pdf) && !matches!(self.content, Content::Failed(_));
                if zoomable {
                    ui.add_space(8.0);
                    let z = self.zoom.unwrap_or(1.0);
                    if icon_button(ui, p, "plus", t("viewer.zoom_in"), 32.0, true, true).clicked() {
                        self.zoom = Some((z * 1.25).min(8.0));
                    }
                    let label = match self.zoom {
                        None => t("viewer.zoom_fit").to_string(),
                        Some(z) => i18n::fmt_percent(z as f64, 0),
                    };
                    if theme::pill(ui, p, self.zoom.is_none(), &label, 32.0).clicked() {
                        self.zoom = None;
                    }
                    let minus = egui::Button::new(RichText::new("−").size(18.0).color(p.text)).min_size(vec2(32.0, 32.0)).corner_radius(10).fill(p.surface_hi);
                    if ui.add(minus).on_hover_text(t("viewer.zoom_out")).clicked() {
                        self.zoom = Some((z / 1.25).max(0.1));
                    }
                }
                #[cfg(windows)]
                if let Content::Pdf(pdf) = &self.content {
                    ui.add_space(8.0);
                    ui.label(RichText::new(tf!("viewer.page", n = pdf.current + 1, total = pdf.doc.sizes.len())).color(p.muted));
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(&self.name).font(theme::semibold(15.0)).color(p.text)).truncate());
                });
            });
        });
    }

    fn body(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: &Palette) {
        let zoom = self.zoom;
        let kind = self.kind;
        let name = self.name.clone();
        let mut toggle_fullscreen = false;
        match &mut self.content {
            Content::Loading(_) => loading(ui, p),
            #[cfg(windows)]
            Content::PdfLoading(_) => loading(ui, p),
            Content::Failed(e) => {
                let msg = if e.is_empty() { t("viewer.failed_plain").to_string() } else { tf!("viewer.failed", error = e) };
                centered(ui, |ui| {
                    ui.add(theme::icon_image("alert-triangle", 36.0, p.warning));
                    ui.add_space(8.0);
                    ui.add(egui::Label::new(RichText::new(msg).color(p.text)).wrap());
                    ui.add_space(4.0);
                    ui.label(RichText::new(t("viewer.failed_hint")).small().color(p.muted));
                });
            }
            Content::Image(tex, size) => {
                let size = *size;
                let avail = ui.available_size();
                let scale = zoom.unwrap_or_else(|| (avail.x / size.x).min(avail.y / size.y).min(1.0));
                let shown = size * scale;
                egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                    let area = vec2(shown.x.max(avail.x), shown.y.max(avail.y));
                    let (rect, _) = ui.allocate_exact_size(area, Sense::hover());
                    let img = Rect::from_center_size(rect.center(), shown);
                    // A plain backing under see-through pictures.
                    ui.painter().rect_filled(img, 0, if p.dark { Color32::from_gray(40) } else { Color32::from_gray(235) });
                    ui.painter().image(tex.id(), img, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                });
            }
            Content::Text(text, cut) => {
                egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                    egui::Frame::new().inner_margin(egui::Margin::same(18)).show(ui, |ui| {
                        if *cut {
                            ui.label(RichText::new(tf!("viewer.truncated", size = crate::model::fmt_size(TEXT_LIMIT as u64))).small().color(p.warning));
                            ui.add_space(6.0);
                        }
                        if kind == Kind::Word {
                            ui.label(RichText::new(t("viewer.word_note")).small().color(p.muted));
                            ui.add_space(10.0);
                            ui.add(egui::Label::new(RichText::new(text.as_str()).size(15.0).color(p.text)).wrap());
                        } else {
                            ui.add(egui::TextEdit::multiline(&mut text.as_str()).code_editor().desired_width(f32::INFINITY).frame(false).text_color(p.text));
                        }
                    });
                });
            }
            #[cfg(windows)]
            Content::Pdf(pdf) => pdf_pages(ui, ctx, p, pdf, zoom),
            Content::Media(m) => {
                if let Some(f) = m.player.next_frame() {
                    let img = ColorImage::from_rgba_unmultiplied([f.size.0 as usize, f.size.1 as usize], &f.rgba);
                    m.picture_size = vec2(f.size.0 as f32, f.size.1 as f32);
                    match &mut m.picture {
                        Some(tex) => tex.set(img, TextureOptions::LINEAR),
                        None => m.picture = Some(ctx.load_texture("viewer-video", img, TextureOptions::LINEAR)),
                    }
                }
                let rect = ui.available_rect_before_wrap();
                let resp = ui.allocate_rect(rect, Sense::click());
                if kind == Kind::Video {
                    if let Some(tex) = &m.picture {
                        let s = m.picture_size;
                        let scale = (rect.width() / s.x).min(rect.height() / s.y);
                        ui.painter().image(tex.id(), Rect::from_center_size(rect.center(), s * scale), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                    } else {
                        ui.put(Rect::from_center_size(rect.center(), vec2(40.0, 40.0)), egui::Spinner::new().size(32.0).color(Color32::from_gray(200)));
                    }
                } else {
                    // Sound only: a large note and the name.
                    let c = rect.center();
                    let tile = Rect::from_center_size(c - vec2(0.0, 30.0), vec2(140.0, 140.0));
                    ui.painter().rect_filled(tile, 32, p.accent_soft);
                    theme::paint_icon(ui, "music-note", tile.shrink(36.0), p.accent_text);
                    ui.painter().text(c + vec2(0.0, 70.0), egui::Align2::CENTER_CENTER, &name, theme::semibold(17.0), p.text);
                }
                if resp.double_clicked() && kind == Kind::Video {
                    toggle_fullscreen = true;
                } else if resp.clicked() {
                    let paused = m.player.paused();
                    m.player.set_paused(!paused);
                }
            }
        }
        if toggle_fullscreen {
            let on = !self.fullscreen;
            self.set_fullscreen(ctx, on);
        }
    }

    fn controls(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: &Palette, dark: bool) {
        let fullscreen = self.fullscreen;
        let kind = self.kind;
        let Content::Media(m) = &mut self.content else { return };
        let (fg, muted, track) = if dark { (Color32::from_gray(240), Color32::from_gray(170), Color32::from_gray(70)) } else { (p.text, p.muted, p.border) };
        // Keys: Space / K play-pause, arrows (and J, L) jump and change the volume, M mutes.
        let keys = ctx.input(|i| {
            [
                i.key_pressed(egui::Key::Space) || i.key_pressed(egui::Key::K),
                i.key_pressed(egui::Key::ArrowLeft),
                i.key_pressed(egui::Key::ArrowRight),
                i.key_pressed(egui::Key::J),
                i.key_pressed(egui::Key::L),
                i.key_pressed(egui::Key::ArrowUp),
                i.key_pressed(egui::Key::ArrowDown),
                i.key_pressed(egui::Key::M),
            ]
        });
        let pos = m.player.position();
        if keys[0] {
            let paused = m.player.paused();
            m.player.set_paused(!paused);
        }
        for (pressed, d) in [(keys[1], -5.0), (keys[2], 5.0), (keys[3], -10.0), (keys[4], 10.0)] {
            if pressed {
                m.player.seek(pos + d);
            }
        }
        if keys[5] || keys[6] {
            m.volume = (m.volume + if keys[5] { 0.1 } else { -0.1 }).clamp(0.0, 1.0);
            m.muted = false;
        }
        if keys[7] {
            m.muted = !m.muted;
        }
        let duration = m.player.info.duration.unwrap_or(0.0);
        let mut go_fullscreen = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let (icon, tip) = if m.player.paused() { ("play-filled", t("viewer.play")) } else { ("pause", t("viewer.pause")) };
            let (r, resp) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::click());
            ui.painter().circle_filled(r.center(), 20.0, if resp.hovered() { p.accent_hover } else { p.accent });
            theme::paint_icon(ui, icon, Rect::from_center_size(r.center(), vec2(18.0, 18.0)), p.on_accent);
            if resp.on_hover_text(tip).clicked() {
                let paused = m.player.paused();
                m.player.set_paused(!paused);
            }
            let shown = m.scrub.unwrap_or(pos);
            ui.label(RichText::new(fmt_time(shown)).monospace().color(fg));
            // The time bar (leaves room for the volume and the full screen button).
            let right = if kind == Kind::Video { 250.0 } else { 200.0 };
            let w = (ui.available_width() - right).max(80.0);
            let (bar, resp) = ui.allocate_exact_size(vec2(w, 28.0), Sense::click_and_drag());
            let line = Rect::from_center_size(bar.center(), vec2(bar.width(), 5.0));
            ui.painter().rect_filled(line, 3, track);
            let frac = if duration > 0.0 { (shown / duration).clamp(0.0, 1.0) as f32 } else { 0.0 };
            let done = Rect::from_min_max(line.min, pos2(line.left() + line.width() * frac, line.bottom()));
            ui.painter().rect_filled(done, 3, p.accent);
            if resp.hovered() || resp.dragged() {
                ui.painter().circle_filled(pos2(done.right(), line.center().y), 7.0, fg);
            }
            if let Some(at) = resp.interact_pointer_pos() {
                if duration > 0.0 {
                    let f = ((at.x - line.left()) / line.width()).clamp(0.0, 1.0) as f64;
                    m.scrub = Some(f * duration);
                }
            }
            if resp.drag_stopped() || resp.clicked() {
                if let Some(t) = m.scrub.take() {
                    m.player.seek(t);
                }
            }
            let _ = resp.on_hover_text(t("viewer.seek"));
            ui.label(RichText::new(if duration > 0.0 { fmt_time(duration) } else { "--:--".into() }).monospace().color(muted));
            // Volume: a speaker (click mutes) and a short bar.
            let (sp, sresp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
            paint_speaker(ui.painter(), sp, fg, if m.muted { 0.0 } else { m.volume });
            if sresp.on_hover_text(if m.muted { t("viewer.unmute") } else { t("viewer.mute") }).clicked() {
                m.muted = !m.muted;
            }
            let (vb, vresp) = ui.allocate_exact_size(vec2(90.0, 26.0), Sense::click_and_drag());
            let vl = Rect::from_center_size(vb.center(), vec2(vb.width(), 4.0));
            ui.painter().rect_filled(vl, 2, track);
            let vol = if m.muted { 0.0 } else { m.volume };
            ui.painter().rect_filled(Rect::from_min_max(vl.min, pos2(vl.left() + vl.width() * vol, vl.bottom())), 2, fg);
            if let Some(at) = vresp.interact_pointer_pos() {
                m.volume = ((at.x - vl.left()) / vl.width()).clamp(0.0, 1.0);
                m.muted = false;
            }
            if kind == Kind::Video {
                let (fr, fresp) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
                if fresp.hovered() {
                    ui.painter().rect_filled(fr, 8, Color32::from_white_alpha(24));
                }
                paint_fullscreen(ui.painter(), fr.shrink(8.0), fg, fullscreen);
                if fresp.on_hover_text(if fullscreen { t("viewer.exit_fullscreen") } else { t("viewer.fullscreen") }).clicked() {
                    go_fullscreen = Some(!fullscreen);
                }
            }
        });
        if let Some(e) = &m.player.sound_error {
            ui.label(RichText::new(tf!("viewer.no_sound", error = e)).small().color(p.warning));
        }
        let vol = if m.muted { 0.0 } else { m.volume };
        m.player.set_volume(vol);
        self.volume = m.volume;
        if let Some(on) = go_fullscreen {
            self.set_fullscreen(ctx, on);
        }
    }
}

fn load(path: &Path, kind: Kind) -> Result<Loaded, String> {
    match kind {
        Kind::Image => {
            let img = image::open(path).map_err(|e| e.to_string())?;
            // Very large pictures are made smaller (graphics cards cap textures).
            let img = if img.width().max(img.height()) > 8192 { img.thumbnail(8192, 8192) } else { img };
            let im = img.to_rgba8();
            Ok(Loaded::Image(ColorImage::from_rgba_unmultiplied([im.width() as usize, im.height() as usize], im.as_raw())))
        }
        Kind::Text => {
            use std::io::Read;
            let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
            let len = f.metadata().map(|m| m.len()).unwrap_or(0);
            let mut bytes = Vec::new();
            f.take(TEXT_LIMIT as u64).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
            let cut = len > TEXT_LIMIT as u64;
            Ok(Loaded::Text(decode_text(&bytes, cut), cut))
        }
        Kind::Word => Ok(Loaded::Text(word_text(path)?, false)),
        Kind::Video | Kind::Audio => {
            let exe = crate::ytdlp::ffmpeg_path().ok_or_else(|| t("viewer.needs_ffmpeg").to_string())?;
            let info = player::probe(&exe, path)?;
            Ok(Loaded::Media(exe, info))
        }
        Kind::Pdf => Err(String::new()),
    }
}

fn centered(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    let h = ui.available_height();
    ui.vertical_centered(|ui| {
        ui.add_space((h / 2.0 - 70.0).max(12.0));
        ui.set_max_width(520.0);
        add(ui);
    });
}

fn loading(ui: &mut egui::Ui, p: &Palette) {
    centered(ui, |ui| {
        ui.spinner();
        ui.add_space(6.0);
        ui.label(RichText::new(t("viewer.loading")).color(p.muted));
    });
}

#[cfg(windows)]
fn pdf_pages(ui: &mut egui::Ui, ctx: &egui::Context, p: &Palette, pdf: &mut Pdf, zoom: Option<f32>) {
    // Pages that came in.
    while let Ok((i, w, img)) = pdf.doc.pages.try_recv() {
        let tex = ctx.load_texture(format!("pdf-{i}"), img, TextureOptions::LINEAR);
        pdf.pages.insert(i, (w, tex));
    }
    let ppp = ctx.pixels_per_point();
    let gap = 16.0;
    let avail = ui.available_width();
    let fit = (avail - 48.0).clamp(200.0, 1000.0);
    let width = fit * zoom.unwrap_or(1.0);
    let heights: Vec<f32> = pdf.doc.sizes.iter().map(|(w, h)| width * h / w.max(1.0)).collect();
    let total: f32 = heights.iter().sum::<f32>() + gap * (heights.len() as f32 + 1.0);
    // Pages are drawn at the size shown (in steps, so zooming doesn't redraw every frame).
    let want = (((width * ppp) / 160.0).ceil() * 160.0).clamp(320.0, 3200.0) as u32;
    egui::ScrollArea::both().auto_shrink([false, false]).show_viewport(ui, |ui, view| {
        let content_w = (width + 48.0).max(avail);
        let (rect, _) = ui.allocate_exact_size(vec2(content_w, total), Sense::hover());
        let mut y = rect.top() + gap;
        let mut visible = Vec::new();
        for (i, h) in heights.iter().enumerate() {
            let page = Rect::from_min_size(pos2(rect.center().x - width / 2.0, y), vec2(width, *h));
            let local = page.translate(-rect.min.to_vec2());
            if local.max.y >= view.min.y - 800.0 && local.min.y <= view.max.y + 800.0 {
                visible.push(i);
                ui.painter().rect_filled(page.translate(vec2(0.0, 2.0)), 2, Color32::from_black_alpha(if p.dark { 90 } else { 30 }));
                ui.painter().rect_filled(page, 2, Color32::WHITE);
                match pdf.pages.get(&i) {
                    Some((_, tex)) => {
                        ui.painter().image(tex.id(), page, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                    }
                    None => {
                        ui.put(Rect::from_center_size(page.center(), vec2(32.0, 32.0)), egui::Spinner::new().color(Color32::from_gray(120)));
                    }
                }
            }
            if local.min.y <= view.center().y {
                pdf.current = i;
            }
            y += h + gap;
        }
        for i in &visible {
            let have = pdf.pages.get(i).map(|(w, _)| *w);
            if have != Some(want) && pdf.asked.get(i) != Some(&want) {
                pdf.asked.insert(*i, want);
                let _ = pdf.doc.ask.send((*i, want));
            }
        }
        // Pages far from view are let go (memory).
        pdf.pages.retain(|i, _| visible.contains(i));
        pdf.asked.retain(|i, _| visible.contains(i));
    });
}

fn paint_speaker(painter: &egui::Painter, r: Rect, color: Color32, level: f32) {
    let c = r.center();
    let body = vec![pos2(c.x - 9.0, c.y - 3.5), pos2(c.x - 5.0, c.y - 3.5), pos2(c.x, c.y - 8.0), pos2(c.x, c.y + 8.0), pos2(c.x - 5.0, c.y + 3.5), pos2(c.x - 9.0, c.y + 3.5)];
    painter.add(egui::Shape::convex_polygon(body, color, Stroke::NONE));
    let stroke = Stroke::new(1.8_f32, color);
    if level <= 0.0 {
        painter.line_segment([pos2(c.x + 3.0, c.y - 4.0), pos2(c.x + 9.0, c.y + 4.0)], stroke);
        painter.line_segment([pos2(c.x + 9.0, c.y - 4.0), pos2(c.x + 3.0, c.y + 4.0)], stroke);
        return;
    }
    let arcs = if level > 0.66 { 3 } else if level > 0.33 { 2 } else { 1 };
    for k in 0..arcs {
        let rad = 4.0 + k as f32 * 3.5;
        let pts: Vec<_> = (0..=8)
            .map(|j| {
                let a = -0.9 + 1.8 * j as f32 / 8.0;
                pos2(c.x + 1.5 + rad * a.cos(), c.y + rad * a.sin())
            })
            .collect();
        painter.add(egui::Shape::line(pts, stroke));
    }
}

fn paint_fullscreen(painter: &egui::Painter, r: Rect, color: Color32, exit: bool) {
    let s = Stroke::new(2.0_f32, color);
    let k = 5.0;
    for (corner, dx, dy) in [(r.left_top(), 1.0, 1.0), (r.right_top(), -1.0, 1.0), (r.left_bottom(), 1.0, -1.0), (r.right_bottom(), -1.0, -1.0)] {
        // Corners point out to enter full screen, in to leave it.
        let o = if exit { corner + vec2(dx * k, dy * k) } else { corner };
        let (a, b) = if exit { (o - vec2(dx * k, 0.0), o - vec2(0.0, dy * k)) } else { (o + vec2(dx * k, 0.0), o + vec2(0.0, dy * k)) };
        painter.line_segment([a, o], s);
        painter.line_segment([o, b], s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_by_extension() {
        assert_eq!(kind_of(Path::new("a/Clip (1).MP4")), Some(Kind::Video));
        assert_eq!(kind_of(Path::new("song.flac")), Some(Kind::Audio));
        assert_eq!(kind_of(Path::new("photo.jpeg")), Some(Kind::Image));
        assert_eq!(kind_of(Path::new("notes.md")), Some(Kind::Text));
        assert_eq!(kind_of(Path::new("letter.docx")), Some(Kind::Word));
        assert_eq!(kind_of(Path::new("setup.exe")), None);
        assert_eq!(kind_of(Path::new("archive.zip")), None);
        assert_eq!(kind_of(Path::new("no-extension")), None);
        if cfg!(windows) {
            assert_eq!(kind_of(Path::new("informe.pdf")), Some(Kind::Pdf));
        }
    }

    #[test]
    fn text_in_any_encoding() {
        assert_eq!(decode_text("ñandú".as_bytes(), false), "ñandú");
        assert_eq!(decode_text(&[0xEF, 0xBB, 0xBF, b'h', b'i'], false), "hi");
        assert_eq!(decode_text(&[0xFF, 0xFE, b'h', 0, 0xF1, 0], false), "hñ");
        assert_eq!(decode_text(&[b'a', 0xF1, 0x80], false), "añ€");
        // Cut in the middle of "ñ" by the size limit.
        assert_eq!(decode_text(&[b'a', 0xC3], true), "a");
    }

    #[test]
    fn word_paragraphs_and_signs() {
        let xml = r#"<w:document><w:body><w:p><w:r><w:t>Hola</w:t></w:r><w:r><w:t xml:space="preserve"> mundo &amp; más</w:t></w:r></w:p><w:p/><w:p><w:r><w:t>A</w:t><w:tab/><w:t>B&#233;</w:t><w:br/><w:t>C</w:t></w:r></w:p></w:body></w:document>"#;
        assert_eq!(word_xml_text(xml), "Hola mundo & más\n\nA\tBé\nC");
    }

    #[test]
    fn times() {
        assert_eq!(fmt_time(0.0), "0:00");
        assert_eq!(fmt_time(247.9), "4:07");
        assert_eq!(fmt_time(3903.0), "1:05:03");
    }
}
