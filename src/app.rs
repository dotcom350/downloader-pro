//! The window: state, actions, dialogs and the per-frame loop. The main
//! window's layout lives in `app_views.rs`.

use crate::desktop::{self, TrayEvent};
use crate::engine::{self, ConnInfo, EngineCfg, Job, Limiter};
use crate::i18n::{self, render, t, tf, tn, Lang};
use crate::model::*;
use crate::server::{self, Bridge, Incoming};
use crate::theme::{self, button, ButtonKind, Palette, ThemeMode, Tone};
use crate::update;
use crate::ytdlp;

#[path = "app_views.rs"]
mod views;
#[path = "app_activity.rs"]
mod activity;
use activity::{Activity, Wipe};
use eframe::egui::{self, Align2, Color32, RichText, Stroke, Vec2};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Sidebar choice (the same destinations as before the redesign).
#[derive(Clone, Copy, PartialEq)]
enum Filter {
    All,
    Cat(Category),
    Unfinished,
    Finished,
    Queue,
}

/// Status pills above the list; combined with the sidebar choice.
#[derive(Clone, Copy, PartialEq)]
enum StatusFilter {
    All,
    Active,
    Completed,
    Errors,
}

/// What the browser link looks like right now.
#[derive(Clone, Copy, PartialEq)]
enum BrowserLink {
    /// The extension got in touch recently.
    Connected,
    /// The app is listening but hasn't heard from the extension.
    Disconnected,
    /// The app couldn't open its local port (another copy running?).
    Unavailable,
}

struct Speed {
    t: Instant,
    bytes: u64,
    rate: f64,
}

struct AddDialog {
    urls: String,
    name: String,
    name_edited: bool,
    category: Category,
    cat_edited: bool,
    dir: String,
    dir_edited: bool,
    connections: u32,
    description: String,
    error: Option<String>,
    focus: bool,
    referer: String,
    yt: Option<YtLookup>,
}

/// The small floating window for a link sent by the browser extension: the
/// link, the folder (with "remember it") and the quality for YouTube. It opens
/// on its own, even while the main window waits in the background.
struct QuickAdd {
    dlg: AddDialog,
    page_title: String,
    remember: bool,
    /// Size of the window's contents last frame (the window follows it).
    size: Vec2,
    /// The folder picker's answer, filled in by its own thread.
    picked: Arc<std::sync::Mutex<Option<Option<PathBuf>>>>,
    picking: bool,
}

const QUICK_WIDTH: f32 = 460.0;

#[derive(Clone, Copy, PartialEq)]
enum QuickAction {
    Download,
    More,
    Cancel,
}

/// The floating window's contents (also drawn in the main window for screenshots).
fn quick_contents(
    ui: &mut egui::Ui,
    p: &Palette,
    q: &mut QuickAdd,
    helper: &mut Option<Arc<std::sync::Mutex<ytdlp::HelperState>>>,
    settings: &Settings,
    waiting: usize,
) -> Option<QuickAction> {
    let mut action = None;
    let url = q.dlg.urls.trim().to_string();
    let youtube = ytdlp::is_youtube(&url);
    ui.spacing_mut().item_spacing.y = 6.0;
    ui.horizontal(|ui| {
        views::file_tile(ui, q.dlg.category, 40.0);
        ui.vertical(|ui| {
            let shown = if q.dlg.name.contains("%(") || q.dlg.name.trim().is_empty() { q.page_title.clone() } else { q.dlg.name.clone() };
            ui.add(egui::Label::new(RichText::new(shown).font(theme::semibold(15.5)).color(p.text)).truncate());
            ui.add(egui::Label::new(RichText::new(&url).small().color(p.muted)).truncate()).on_hover_text(&url);
        });
    });
    if youtube {
        ui.add_space(6.0);
        youtube_panel(ui, p, &mut q.dlg, &url, helper, settings);
    }
    ui.add_space(8.0);
    views::field_label(ui, p, t("quick.folder"));
    ui.horizontal(|ui| ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if button(ui, p, ButtonKind::Secondary, Some("folder-open"), t("quick.browse"), !q.picking).clicked() {
            let (slot, start, c) = (q.picked.clone(), PathBuf::from(q.dlg.dir.trim()), ui.ctx().clone());
            std::thread::spawn(move || {
                let r = desktop::pick_folder(&start);
                *slot.lock().unwrap() = Some(r);
                c.request_repaint();
            });
            q.picking = true;
        }
        let shown = q.dlg.dir.clone();
        let edit = egui::TextEdit::singleline(&mut q.dlg.dir).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(12, 9));
        if ui.add(edit).on_hover_text(shown).changed() {
            q.dlg.dir_edited = true;
        }
    }));
    ui.add_space(2.0);
    ui.scope(|ui| {
        // A square box (the theme rounds widgets fully, which reads as a radio button).
        let w = &mut ui.visuals_mut().widgets;
        for v in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.noninteractive] {
            v.corner_radius = egui::CornerRadius::same(5);
        }
        ui.checkbox(&mut q.remember, t("quick.remember")).on_hover_text(t("quick.remember_hint"));
    });
    if waiting > 0 {
        ui.label(RichText::new(tn("quick.waiting", waiting as u64)).small().color(p.muted));
    }
    if let Some(e) = &q.dlg.error {
        ui.horizontal(|ui| {
            ui.add(theme::icon_image("alert-triangle", 16.0, p.danger));
            ui.label(RichText::new(e).color(p.danger));
        });
    }
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        if button(ui, p, ButtonKind::Primary, Some("download2"), t("add.download_now"), true).clicked() {
            action = Some(QuickAction::Download);
        }
        if button(ui, p, ButtonKind::Secondary, None, t("quick.more"), true).clicked() {
            action = Some(QuickAction::More);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if button(ui, p, ButtonKind::Ghost, None, t("common.cancel"), true).clicked() {
                action = Some(QuickAction::Cancel);
            }
        });
    });
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        action = Some(QuickAction::Cancel);
    }
    action
}

/// What yt-dlp said about the YouTube link in the download window.
struct YtLookup {
    url: String,
    result: Arc<std::sync::Mutex<Option<Result<ytdlp::VideoInfo, String>>>>,
    choice: usize,
}

impl YtLookup {
    fn start(url: &str, ctx: &egui::Context) -> Self {
        let result = Arc::new(std::sync::Mutex::new(None));
        let (r, u, c) = (result.clone(), url.to_string(), ctx.clone());
        std::thread::spawn(move || {
            *r.lock().unwrap() = Some(ytdlp::info(&u));
            c.request_repaint();
        });
        YtLookup { url: url.to_string(), result, choice: 0 }
    }

    fn chosen(&self) -> Option<ytdlp::Quality> {
        match &*self.result.lock().unwrap() {
            Some(Ok(info)) => info.qualities.get(self.choice).cloned(),
            _ => None,
        }
    }
}

fn helper_progress(ui: &mut egui::Ui, p: &Palette, helper: &mut Option<Arc<std::sync::Mutex<ytdlp::HelperState>>>) -> bool {
    let Some(h) = helper.clone() else { return false };
    let s = h.lock().unwrap().clone();
    if s.done {
        *helper = None;
        if let Some(e) = s.error {
            ui.colored_label(p.danger, tf!("yt.helper_failed", error = render(&e)));
        }
        return false;
    }
    let frac = s.total.map(|t| s.got as f32 / t.max(1) as f32).unwrap_or(0.0);
    ui.label(RichText::new(tf!("yt.installing", what = render(&s.what), size = fmt_size(s.got))).color(p.muted));
    views::slim_bar(ui, p, frac, p.accent, 8.0);
    ui.ctx().request_repaint_after(Duration::from_millis(200));
    true
}

/// The part of the download window for YouTube links: helpers and quality.
fn youtube_panel(
    ui: &mut egui::Ui,
    p: &Palette,
    dlg: &mut AddDialog,
    url: &str,
    helper: &mut Option<Arc<std::sync::Mutex<ytdlp::HelperState>>>,
    settings: &Settings,
) {
    egui::Frame::new()
        .fill(p.surface_hi)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(theme::radius::PANEL)
        .inner_margin(egui::Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.add(theme::icon_image("video-play", 18.0, p.danger));
                ui.label(RichText::new(t("yt.title")).font(theme::semibold(15.0)));
            });
            ui.add_space(6.0);
            if helper_progress(ui, p, helper) {
                return;
            }
            let missing = ytdlp::missing();
            if missing.blocks_youtube() {
                ui.label(RichText::new(t("yt.need_helper")).color(p.muted));
                ui.add_space(6.0);
                if button(ui, p, ButtonKind::Secondary, Some("download2"), t("yt.install_helper"), true).clicked() {
                    *helper = Some(ytdlp::install(missing));
                }
                return;
            }
            if dlg.yt.as_ref().map(|y| y.url.as_str()) != Some(url) {
                dlg.yt = Some(YtLookup::start(url, ui.ctx()));
            }
            let yt = dlg.yt.as_mut().unwrap();
            let res = yt.result.lock().unwrap().clone();
            match res {
                None => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new(t("yt.looking")).color(p.muted));
                    });
                }
                Some(Err(e)) => {
                    ui.colored_label(p.danger, render(&e));
                    if button(ui, p, ButtonKind::Secondary, Some("retry"), t("common.retry"), true).clicked() {
                        dlg.yt = None;
                    }
                }
                Some(Ok(info)) => {
                    ui.label(RichText::new(&info.title).font(theme::medium(15.0)));
                    if let Some(d) = info.duration {
                        ui.label(RichText::new(tf!("yt.duration", time = fmt_left(d))).small().color(p.muted));
                    }
                    let before = yt.choice;
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(t("yt.quality")).color(p.muted));
                        egui::ComboBox::from_id_salt("yt_quality")
                            .width(300.0)
                            .selected_text(info.qualities.get(yt.choice).map(|q| q.label.clone()).unwrap_or_default())
                            .show_ui(ui, |ui| {
                                for (i, q) in info.qualities.iter().enumerate() {
                                    ui.selectable_value(&mut yt.choice, i, &q.label);
                                }
                            });
                    });
                    let audio = info.qualities.get(yt.choice).is_some_and(|q| q.audio_only);
                    let fresh_name = !dlg.name_edited || before != yt.choice || dlg.name.to_ascii_lowercase().starts_with("watch");
                    if fresh_name && !info.title.is_empty() {
                        let stem: String = sanitize(&info.title).chars().take(120).collect();
                        let stem = if dlg.name_edited {
                            dlg.name.rsplit_once('.').map(|(s, _)| s.to_string()).unwrap_or(stem)
                        } else {
                            stem
                        };
                        dlg.name = format!("{stem}.{}", if audio { "m4a" } else { "mp4" });
                        if !dlg.cat_edited {
                            dlg.category = if audio { Category::Music } else { Category::Video };
                            if !dlg.dir_edited {
                                dlg.dir = settings.dir_for(dlg.category);
                            }
                        }
                    }
                }
            }
            if ytdlp::ffmpeg_path().is_none() {
                ui.add_space(6.0);
                ui.label(RichText::new(t("yt.no_ffmpeg")).small().color(p.warning));
                if cfg!(target_os = "windows") && button(ui, p, ButtonKind::Secondary, Some("download2"), t("yt.install_ffmpeg"), true).clicked() {
                    *helper = Some(ytdlp::install(ytdlp::Missing { ytdlp: false, ffmpeg: true, runtime: false }));
                    dlg.yt = None;
                }
            }
        });
}

/// First guess of name and category for a typed link (YouTube's come later, from the video's title).
fn guess_name(url: &str) -> (String, Category) {
    if ytdlp::is_youtube(url) {
        (String::new(), Category::Video)
    } else {
        let n = name_from_url(url);
        let c = Category::for_file(&n);
        (n, c)
    }
}

/// File name for a link sent by the browser: the page title plus a fitting extension.
fn browser_name(inc: &Incoming) -> String {
    let from_url = name_from_url(&inc.url);
    let url_cat = Category::for_file(&from_url);
    let url_ext = from_url.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    let kind = inc.kind.to_ascii_lowercase();
    if kind == "youtube" || ytdlp::is_youtube(&inc.url) {
        let mut t = inc.title.trim().trim_end_matches("- YouTube").trim();
        // "(3) Title": the number of unread notifications, not part of the title.
        if let Some(rest) = t.strip_prefix('(') {
            if let Some((n, after)) = rest.split_once(')') {
                if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit() || c == '+') {
                    t = after.trim();
                }
            }
        }
        let t: String = sanitize(t).chars().take(120).collect();
        return if t.is_empty() { "%(title)s.mp4".into() } else { format!("{t}.mp4") };
    }
    let ext = if kind == "hls" || url_ext.as_deref() == Some("m3u8") {
        "ts".to_string()
    } else if matches!(url_cat, Category::Video | Category::Music) {
        url_ext.unwrap_or_else(|| "mp4".into())
    } else if kind.contains("webm") {
        "webm".into()
    } else if kind.contains("audio/mpeg") || kind == "audio" {
        "mp3".into()
    } else if kind.starts_with("audio/") {
        "m4a".into()
    } else if kind.starts_with("video/") || kind == "video" {
        "mp4".into()
    } else {
        return from_url; // an ordinary link: keep its own name
    };
    let title: String = sanitize(&inc.title).chars().take(120).collect();
    if title.trim().is_empty() {
        let stem = from_url.rsplit_once('.').map(|(s, _)| s.to_string()).unwrap_or(from_url);
        format!("{stem}.{ext}")
    } else {
        format!("{}.{ext}", title.trim())
    }
}

#[derive(PartialEq, Clone, Copy)]
enum OptTab {
    General,
    Notices,
    Connection,
    Speed,
    Queue,
    Data,
}

pub struct App {
    saved: Saved,
    jobs: HashMap<u64, Arc<Job>>,
    conns: HashMap<u64, Vec<ConnInfo>>,
    speeds: HashMap<u64, Speed>,
    limiter: Arc<Limiter>,
    selected: Option<u64>,
    filter: Filter,
    status_filter: StatusFilter,
    search: String,
    focus_search: bool,
    add: Option<AddDialog>,
    options: Option<(Settings, OptTab)>,
    scheduler: Option<Settings>,
    confirm_delete: Option<(Vec<u64>, bool)>,
    about: bool,
    queue_running: bool,
    sched_minute: String,
    toasts: Vec<(String, Tone, Instant)>,
    dirty: bool,
    last_save: Instant,
    screenshot: Option<PathBuf>,
    frame: u32,
    shot_sent: bool,
    demo: bool,
    clip_rx: Option<std::sync::mpsc::Receiver<String>>,
    clip_offer: Option<(String, Instant)>,
    help: bool,
    browser_rx: Option<std::sync::mpsc::Receiver<Incoming>>,
    bridge: Arc<Bridge>,
    incoming: std::collections::VecDeque<Incoming>,
    ext_dir: Result<PathBuf, String>,
    helper: Option<Arc<std::sync::Mutex<ytdlp::HelperState>>>,
    pal: Palette,
    /// (dark, high contrast) the visuals were last built for.
    look_now: Option<(bool, bool)>,
    high_contrast: bool,
    reduced_motion: bool,
    system_dark: Option<bool>,
    last_sys_check: Option<Instant>,
    lang_now: Option<Lang>,
    browser_help: bool,
    art: theme::Art,
    show_conns: bool,
    details_h: f32,
    sized_to_monitor: bool,
    rows_offset: f32,
    scroll_to_selected: bool,
    quick: Option<QuickAdd>,
    tray: Option<std::sync::mpsc::Receiver<TrayEvent>>,
    hwnd: Option<isize>,
    /// The main window waits minimized, off the taskbar (icon in the tray).
    in_background: bool,
    /// Started with `--background`: send the window to the background on the first frame.
    start_in_background: bool,
    /// The window was created off-screen (background start): place it when first shown.
    place_on_show: bool,
    /// Quitting for real (tray "Quit", the installer), not just closing to the background.
    quitting: bool,
    /// When to take the minimized window off the taskbar and Alt+Tab (just
    /// after minimizing: the window system resets the style while minimizing).
    bg_style_due: Option<Instant>,
    /// The updater's progress (checks GitHub, downloads the new installer).
    update: update::Shared,
    next_update_check: Instant,
    /// The update prompt is showing.
    update_prompt: bool,
    /// The version the person said "Later" to (asked again at the next start).
    update_dismissed: Option<String>,
    /// The installer was started; the app is about to be closed by it.
    update_installing: bool,
    /// Whether the result of a previous update was looked at (once per start).
    update_result_seen: bool,
    /// Height of the floating update window's contents last frame.
    update_height: f32,
    started: Instant,
    /// The YouTube components were checked at start-up (and fetched if missing).
    helpers_checked: bool,
    /// They are being fetched on their own (not from the YouTube panel's button).
    helpers_auto: bool,
    /// The floating activity window and what the extension sees.
    activity: Activity,
    viewer: Option<crate::viewer::Viewer>,
    /// "Delete all data".
    wipe: Wipe,
}

#[derive(Clone, Copy, PartialEq)]
enum UpdateAction {
    Install,
    OpenPage,
    Later,
}

/// Watches the clipboard in the background and sends each newly copied text.
/// What was already copied when the program started is not offered.
fn watch_clipboard(ctx: egui::Context) -> std::sync::mpsc::Receiver<String> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut board = None;
        let mut last: Option<String> = None;
        let mut first = true;
        loop {
            if board.is_none() {
                board = arboard::Clipboard::new().ok();
            }
            if let Some(b) = board.as_mut() {
                let now = b.get_text().ok();
                if first {
                    last = now;
                    first = false;
                } else if now.is_some() && now != last {
                    last = now.clone();
                    if tx.send(now.unwrap_or_default()).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            }
            std::thread::sleep(Duration::from_millis(800));
        }
    });
    rx
}

/// Windows' "apps use dark mode" setting, read directly so that "Like the
/// system" follows changes while the app is open.
fn system_prefers_dark() -> Option<bool> {
    #[cfg(windows)]
    {
        #[link(name = "advapi32")]
        extern "system" {
            fn RegGetValueW(
                hkey: isize,
                sub_key: *const u16,
                value: *const u16,
                flags: u32,
                kind: *mut u32,
                data: *mut core::ffi::c_void,
                len: *mut u32,
            ) -> i32;
        }
        const HKEY_CURRENT_USER: isize = 0x8000_0001_u32 as i32 as isize;
        const RRF_RT_REG_DWORD: u32 = 0x10;
        let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
        let key = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
        let val = wide("AppsUseLightTheme");
        let mut data: u32 = 1;
        let mut len: u32 = 4;
        // SAFETY: valid NUL-terminated strings and a 4-byte buffer for a DWORD.
        let rc = unsafe {
            RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), val.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), &mut data as *mut u32 as *mut _, &mut len)
        };
        if rc == 0 {
            return Some(data == 0);
        }
        None
    }
    #[cfg(not(windows))]
    {
        None
    }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, screenshot: Option<PathBuf>, background: bool) -> Self {
        let mut saved = load();
        // For tests and screenshots: DESCARGADOR_OPEN_FILE=<file> opens it in the viewer.
        let open_file = std::env::var_os("DESCARGADOR_OPEN_FILE").and_then(|f| crate::viewer::Viewer::open(PathBuf::from(f), saved.settings.player_volume));
        // Preview aids: show a given look/language in a screenshot (never saved in that mode).
        if screenshot.is_some() {
            match std::env::var("DESCARGADOR_PREVIEW_THEME").as_deref() {
                Ok("light") => saved.settings.theme = ThemeMode::Light,
                Ok("dark") => saved.settings.theme = ThemeMode::Dark,
                Ok("system") => saved.settings.theme = ThemeMode::System,
                _ => {}
            }
            if let Some(l) = std::env::var("DESCARGADOR_PREVIEW_LANG").ok().and_then(|v| Lang::from_code(&v)) {
                saved.settings.language = Some(l);
            }
            // Simulates display scaling (1.25, 1.5, 2.0) for layout checks.
            if let Some(z) = std::env::var("DESCARGADOR_PREVIEW_SCALE").ok().and_then(|v| v.parse::<f32>().ok()) {
                cc.egui_ctx.set_zoom_factor(z.clamp(0.5, 3.0));
            }
        }
        i18n::set_lang(saved.settings.language.unwrap_or_else(i18n::detect_system));
        let mut demo = false;
        if screenshot.is_some() && saved.downloads.is_empty() && std::env::var("DESCARGADOR_PREVIEW_EMPTY").is_err() {
            saved.downloads = demo_rows(&saved.settings);
            demo = true;
        }
        let limiter = Arc::new(Limiter::new());
        limiter.set(saved.settings.limiter_on, saved.settings.limit_kbps);
        egui_extras::install_image_loaders(&cc.egui_ctx);
        theme::install_fonts(&cc.egui_ctx);
        let high_contrast = theme::system_high_contrast();
        let reduced_motion = theme::system_reduced_motion();
        let system_dark = system_prefers_dark();
        let dark = match saved.settings.theme {
            ThemeMode::System => system_dark.unwrap_or_else(|| theme::is_dark(ThemeMode::System, &cc.egui_ctx)),
            m => theme::is_dark(m, &cc.egui_ctx),
        };
        let pal = theme::palette_with(dark, high_contrast);
        theme::apply(&cc.egui_ctx, &pal, reduced_motion);
        let selected = saved.downloads.first().map(|d| d.id);
        let clip_rx = if screenshot.is_none() { Some(watch_clipboard(cc.egui_ctx.clone())) } else { None };
        // Preview aid: show the copied-link notice in a screenshot when asked.
        let clip_offer = std::env::var("DESCARGADOR_PREVIEW_LINK")
            .ok()
            .filter(|_| screenshot.is_some())
            .map(|u| (u, Instant::now()));
        let bridge = Bridge::new();
        bridge.set_prefs(i18n::lang().code(), saved.settings.theme.code());
        let browser_rx = if screenshot.is_none() { server::start(cc.egui_ctx.clone(), bridge.clone()) } else { None };
        let ext_dir = if screenshot.is_none() {
            server::write_extension().map_err(|e| e.to_string())
        } else {
            Ok(server::extension_dir())
        };
        let preview_dialog = std::env::var("DESCARGADOR_PREVIEW_DIALOG").ok().filter(|_| screenshot.is_some());
        let tray = if screenshot.is_none() { desktop::start_tray(cc.egui_ctx.clone()) } else { None };
        let options = match preview_dialog.as_deref() {
            Some("settings") => Some((saved.settings.clone(), OptTab::General)),
            Some("settings-notices") => Some((saved.settings.clone(), OptTab::Notices)),
            Some("settings-data") => Some((saved.settings.clone(), OptTab::Data)),
            _ => None,
        };
        let scheduler = (preview_dialog.as_deref() == Some("scheduler")).then(|| saved.settings.clone());
        App {
            pal,
            look_now: Some((dark, high_contrast)),
            high_contrast,
            reduced_motion,
            system_dark,
            last_sys_check: Some(Instant::now()),
            lang_now: None,
            clip_rx,
            clip_offer,
            help: preview_dialog.as_deref() == Some("help"),
            browser_rx,
            bridge,
            incoming: std::collections::VecDeque::new(),
            ext_dir,
            browser_help: screenshot.is_some()
                && (std::env::var("DESCARGADOR_PREVIEW_BROWSER").is_ok() || preview_dialog.as_deref() == Some("browser")),
            helper: None,
            saved,
            jobs: HashMap::new(),
            conns: HashMap::new(),
            speeds: HashMap::new(),
            limiter,
            selected,
            filter: Filter::All,
            status_filter: StatusFilter::All,
            search: String::new(),
            focus_search: false,
            add: None,
            options,
            scheduler,
            confirm_delete: None,
            about: preview_dialog.as_deref() == Some("about"),
            queue_running: false,
            sched_minute: String::new(),
            toasts: Vec::new(),
            dirty: false,
            last_save: Instant::now(),
            screenshot,
            frame: 0,
            shot_sent: false,
            demo,
            art: theme::Art::start(&cc.egui_ctx),
            show_conns: false,
            details_h: 236.0,
            sized_to_monitor: false,
            rows_offset: 0.0,
            scroll_to_selected: false,
            quick: None,
            tray,
            hwnd: None,
            in_background: false,
            start_in_background: background,
            place_on_show: background,
            quitting: false,
            bg_style_due: None,
            update: Default::default(),
            // The first look a little after start-up, so it doesn't slow it down.
            next_update_check: Instant::now() + Duration::from_secs(8),
            update_prompt: false,
            update_dismissed: None,
            update_installing: false,
            update_result_seen: false,
            update_height: 220.0,
            started: Instant::now(),
            helpers_checked: false,
            helpers_auto: false,
            activity: Activity::default(),
            viewer: open_file,
            wipe: Wipe::asked(preview_dialog.as_deref() == Some("wipe")),
        }
    }

    /// A few seconds after start-up, fetches the YouTube components (yt-dlp,
    /// FFmpeg, Deno) if any is missing, so YouTube links just work.
    fn auto_helpers(&mut self) {
        if self.screenshot.is_some() {
            return;
        }
        if !self.helpers_checked && self.started.elapsed() > Duration::from_secs(3) {
            self.helpers_checked = true;
            let missing = ytdlp::missing();
            if missing.any() && self.helper.is_none() {
                self.helper = Some(ytdlp::install(missing));
                self.helpers_auto = true;
            }
        }
        if self.helpers_auto {
            let done = self.helper.as_ref().map(|h| h.lock().unwrap().clone());
            match done {
                Some(s) if s.done => {
                    self.helper = None;
                    self.helpers_auto = false;
                    if let Some(e) = s.error {
                        self.toast(tf!("yt.auto_failed", error = render(&e)), Tone::Danger);
                    }
                }
                // Finished and shown by the YouTube panel instead.
                None => self.helpers_auto = false,
                _ => {}
            }
        }
    }

    /// Starts a check now (also from About and the menu).
    pub(super) fn check_updates(&mut self, ctx: &egui::Context) {
        let busy = matches!(*self.update.lock().unwrap(), update::State::Checking | update::State::Downloading { .. });
        if !busy {
            update::check_and_download(self.update.clone(), ctx.clone());
        }
        self.update_dismissed = None;
        self.next_update_check = Instant::now() + update::CHECK_EVERY;
    }

    /// Checks for updates every few hours and shows the prompt when one is ready.
    fn run_updater(&mut self, ctx: &egui::Context) {
        if self.screenshot.is_some() {
            return;
        }
        if !self.update_result_seen {
            self.update_result_seen = true;
            // Back from an update? (Also as a system notice while in the background.)
            let (text, tone) = match update::finished_update() {
                Some(Ok(v)) => (tf!("update.done", version = v), Tone::Success),
                Some(Err(v)) => (tf!("update.not_installed", version = v), Tone::Danger),
                None => return,
            };
            if self.in_background {
                desktop::notify("Downloader Pro", &text);
            }
            self.toast(text, tone);
        }
        if Instant::now() >= self.next_update_check {
            self.next_update_check = Instant::now() + update::CHECK_EVERY;
            let idle = matches!(*self.update.lock().unwrap(), update::State::Idle | update::State::UpToDate | update::State::Failed(_));
            if self.saved.settings.auto_update && idle {
                update::check_and_download(self.update.clone(), ctx.clone());
            }
        }
        let offered = match &*self.update.lock().unwrap() {
            update::State::Ready { release, .. } | update::State::Manual { release } => Some(release.version.clone()),
            _ => None,
        };
        if let Some(v) = offered {
            if !self.update_prompt && self.update_dismissed.as_deref() != Some(v.as_str()) {
                self.update_prompt = true;
            }
        }
    }

    /// "Update available": in the main window, or as a small floating window
    /// while the app waits in the background.
    fn update_window(&mut self, ctx: &egui::Context) {
        if !self.update_prompt {
            return;
        }
        let state = self.update.lock().unwrap().clone();
        let (release, ready) = match &state {
            update::State::Ready { release, installer } => (release.clone(), Some(installer.clone())),
            update::State::Manual { release } => (release.clone(), None),
            _ => {
                self.update_prompt = false;
                return;
            }
        };
        let p = self.pal;
        let busy = !self.jobs.is_empty();
        let installing = self.update_installing;
        let mut action = None;
        let contents = |ui: &mut egui::Ui, action: &mut Option<UpdateAction>| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(40.0), egui::Sense::hover());
                ui.painter().rect_filled(r, 12, p.accent_soft);
                theme::paint_icon(ui, "arrow-down-circle", egui::Rect::from_center_size(r.center(), Vec2::splat(22.0)), p.accent_text);
                ui.label(RichText::new(t("update.title")).font(theme::semibold(19.0)));
            });
            ui.add_space(10.0);
            let key = if ready.is_some() { t("update.ready") } else { t("update.manual") };
            ui.add(egui::Label::new(i18n::fill(key, &[("new", &release.version), ("old", &env!("CARGO_PKG_VERSION"))])).wrap());
            if !release.notes.is_empty() {
                ui.add_space(8.0);
                egui::Frame::new().fill(p.surface_hi).corner_radius(10).inner_margin(10).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::vertical().max_height(120.0).show(ui, |ui| {
                        ui.add(egui::Label::new(RichText::new(crate::update::notes_for(&release.notes, i18n::lang())).small().color(p.muted)).wrap());
                    });
                });
            }
            if ready.is_some() && busy {
                ui.add_space(6.0);
                ui.label(RichText::new(t("update.pauses")).small().color(p.warning));
            }
            ui.add_space(14.0);
            if installing {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.add(egui::Label::new(RichText::new(t("update.installing")).color(p.muted)).wrap());
                });
                return;
            }
            ui.horizontal(|ui| {
                if ready.is_some() {
                    if button(ui, &p, ButtonKind::Primary, Some("download2"), t("update.install_now"), true).clicked() {
                        *action = Some(UpdateAction::Install);
                    }
                } else if button(ui, &p, ButtonKind::Primary, Some("download2"), t("update.download_page"), true).clicked() {
                    *action = Some(UpdateAction::OpenPage);
                }
                if button(ui, &p, ButtonKind::Secondary, None, t("update.later"), true).clicked() {
                    *action = Some(UpdateAction::Later);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.link(t("update.whats_new")).clicked() {
                        update::open_url(&release.page);
                    }
                });
            });
        };
        if self.in_background && self.screenshot.is_none() {
            // Waits for the floating download window to close first.
            if self.quick.is_some() {
                return;
            }
            let ppp = ctx.input(|i| i.viewport().native_pixels_per_point).unwrap_or(1.0).max(0.5);
            let size = Vec2::new(QUICK_WIDTH, self.update_height);
            let mut measured = self.update_height;
            let mut builder = egui::ViewportBuilder::default()
                .with_title(t("update.title"))
                .with_inner_size(size)
                .with_resizable(false)
                .with_maximize_button(false)
                .with_window_level(egui::WindowLevel::AlwaysOnTop);
            if let Some(icon) = theme::window_icon() {
                builder = builder.with_icon(Arc::new(icon));
            }
            if let Some((_, _, r, b)) = desktop::work_area() {
                builder = builder.with_position(egui::pos2(r / ppp - size.x - 20.0, b / ppp - size.y - 52.0));
            }
            ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("update_prompt"), builder, |ctx, _| {
                if ctx.input(|i| i.viewport().close_requested()) {
                    action = Some(UpdateAction::Later);
                }
                egui::CentralPanel::default().frame(egui::Frame::new().fill(p.bg).inner_margin(egui::Margin::same(18))).show(ctx, |ui| {
                    let top = ui.min_rect().top();
                    let mut a = None;
                    contents(ui, &mut a);
                    action = action.or(a);
                    measured = (ui.min_rect().bottom() - top + 36.0).ceil();
                });
            });
            if (measured - self.update_height).abs() > 1.0 {
                self.update_height = measured.clamp(160.0, 600.0);
                ctx.request_repaint();
            }
        } else {
            let mut open = true;
            theme::dialog(ctx, &p, "update_dialog", 480.0, &mut open, |ui| contents(ui, &mut action));
            if !open {
                action = Some(UpdateAction::Later);
            }
        }
        match action {
            Some(UpdateAction::Later) if !installing => {
                self.update_prompt = false;
                self.update_dismissed = Some(release.version.clone());
            }
            Some(UpdateAction::OpenPage) => {
                update::open_url(&release.page);
                self.update_prompt = false;
                self.update_dismissed = Some(release.version.clone());
            }
            Some(UpdateAction::Install) => {
                if let Some(installer) = ready {
                    // The installer asks this app to quit (downloads are paused
                    // and the list saved), updates it and opens it again.
                    self.save_now();
                    match update::install(&installer, &release.version, !self.in_background) {
                        Ok(()) => self.update_installing = true,
                        Err(e) => self.toast(tf!("update.start_failed", error = e), Tone::Danger),
                    }
                }
            }
            _ => {}
        }
    }

    /// Settings as the Settings window edits them (with the Windows-only parts filled in).
    pub(super) fn settings_for_edit(&self) -> Settings {
        let mut s = self.saved.settings.clone();
        s.autostart = desktop::autostart_enabled();
        s
    }

    // ------------------------------------------------------------ background

    /// Minimizes the main window and takes it off the taskbar and Alt+Tab.
    /// It keeps running (downloads, the browser's links, the scheduler).
    fn go_background(&mut self, ctx: &egui::Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        self.bg_style_due = Some(Instant::now() + Duration::from_millis(250));
        ctx.request_repaint_after(Duration::from_millis(300));
        self.in_background = true;
    }

    /// Brings the main window back from the background (or from the taskbar).
    fn show_main(&mut self, ctx: &egui::Context) {
        if let Some(h) = self.hwnd {
            desktop::set_in_background(h, false);
        }
        self.bg_style_due = None;
        self.in_background = false;
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        if self.place_on_show {
            // Started in the background, off-screen: centre it on the desktop now.
            self.place_on_show = false;
            self.sized_to_monitor = true;
            if let Some((l, t, r, b)) = desktop::work_area() {
                let ppp = ctx.input(|i| i.viewport().native_pixels_per_point).unwrap_or(1.0).max(0.5);
                let (w, h) = ((r - l) / ppp, (b - t) / ppp);
                let size = Vec2::new(1440f32.min(w * 0.94), 900f32.min(h * 0.88));
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(l / ppp + (w - size.x) / 2.0, t / ppp + ((h - size.y) / 2.0 - 16.0).max(0.0))));
            }
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    /// The notification-area icon and requests from another copy of the app or the installer.
    fn check_desktop(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        if self.hwnd.is_none() && self.screenshot.is_none() {
            self.hwnd = desktop::window_handle(frame);
        }
        if self.start_in_background {
            self.start_in_background = false;
            if self.tray.is_some() {
                self.go_background(ctx);
            } else {
                // No notification area to come back from: just show the window.
                self.show_main(ctx);
            }
        }
        if let Some(due) = self.bg_style_due {
            if Instant::now() >= due {
                self.bg_style_due = None;
                if let (true, Some(h)) = (self.in_background, self.hwnd) {
                    desktop::set_in_background(h, true);
                }
            } else {
                ctx.request_repaint_after(due - Instant::now());
            }
        }
        let mut events = Vec::new();
        if let Some(rx) = &self.tray {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }
        if self.bridge.take_show() {
            events.push(TrayEvent::Open);
        }
        if self.bridge.take_quit() {
            events.push(TrayEvent::Quit);
        }
        for ev in events {
            match ev {
                TrayEvent::Open => self.show_main(ctx),
                TrayEvent::Quit => {
                    self.quitting = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
    }

    /// Preview aid: `DESCARGADOR_PREVIEW_ADD=<url>` with `--screenshot` opens the download window.
    fn preview_add(&mut self) {
        if self.frame == 1 && self.screenshot.is_some() {
            if let Ok(u) = std::env::var("DESCARGADOR_PREVIEW_ADD") {
                if std::env::var("DESCARGADOR_PREVIEW_DIALOG").as_deref() == Ok("quick") {
                    let title = std::env::var("DESCARGADOR_PREVIEW_TITLE").unwrap_or_default();
                    let kind = if ytdlp::is_youtube(&u) { "youtube" } else { "video/mp4" };
                    self.open_quick(&Incoming { url: u.clone(), title, page: String::new(), kind: kind.into() });
                } else {
                    self.open_add_with(&u);
                }
            }
            if std::env::var("DESCARGADOR_PREVIEW_DIALOG").as_deref() == Ok("delete") {
                if let Some(id) = self.selected {
                    self.confirm_delete = Some((vec![id], false));
                }
            }
        }
    }

    fn toast(&mut self, text: impl Into<String>, tone: Tone) {
        self.toasts.push((text.into(), tone, Instant::now()));
    }

    fn find(&self, id: u64) -> Option<&Download> {
        self.saved.downloads.iter().find(|d| d.id == id)
    }
    fn find_mut(&mut self, id: u64) -> Option<&mut Download> {
        self.saved.downloads.iter_mut().find(|d| d.id == id)
    }

    fn browser_link(&self) -> BrowserLink {
        if self.demo {
            return BrowserLink::Connected;
        }
        // (Screenshots never open the port; they show the usual idle state.)
        if self.browser_rx.is_none() && self.screenshot.is_none() {
            return BrowserLink::Unavailable;
        }
        match self.bridge.last_contact() {
            Some(t) if t.elapsed() < server::CONTACT_WINDOW => BrowserLink::Connected,
            _ => BrowserLink::Disconnected,
        }
    }

    // ------------------------------------------------------------ actions

    fn start(&mut self, id: u64) {
        if self.jobs.contains_key(&id) {
            return;
        }
        let settings = self.saved.settings.clone();
        let limiter = self.limiter.clone();
        let Some(d) = self.find_mut(id) else { return };
        if d.status == Status::Complete {
            return;
        }
        d.status = Status::Connecting;
        d.last_try = now_text();
        let retries = settings.retries;
        let timeout = Duration::from_secs(settings.timeout_secs.max(5));
        let limit_kbps = if settings.limiter_on { settings.limit_kbps } else { 0 };
        let cfg = EngineCfg {
            base_dir_for: Box::new(move |c| settings.dir_for(c)),
            retries,
            timeout,
            limit_kbps,
        };
        let job = engine::start(d, cfg, limiter);
        self.jobs.insert(id, job);
        self.activity.started();
        self.speeds.insert(id, Speed { t: Instant::now(), bytes: 0, rate: 0.0 });
        self.dirty = true;
    }

    fn stop(&mut self, id: u64) {
        if let Some(job) = self.jobs.remove(&id) {
            job.stop.store(true, Ordering::Relaxed);
            let segs = job.segments();
            let got = job.downloaded();
            if let Some(d) = self.find_mut(id) {
                if !segs.is_empty() {
                    d.segments = segs;
                }
                d.downloaded = got;
                if d.status.is_active() {
                    d.status = Status::Paused;
                }
            }
        } else if let Some(d) = self.find_mut(id) {
            if d.status == Status::Queued {
                d.status = Status::Paused;
            }
        }
        self.speeds.remove(&id);
        self.conns.remove(&id);
        self.dirty = true;
    }

    fn stop_all(&mut self) {
        self.queue_running = false;
        let ids: Vec<u64> = self.jobs.keys().copied().collect();
        for id in ids {
            self.stop(id);
        }
    }

    fn resume_all(&mut self) {
        let ids: Vec<u64> = self
            .saved
            .downloads
            .iter()
            .filter(|d| matches!(d.status, Status::Paused | Status::Queued | Status::Error(_)))
            .map(|d| d.id)
            .collect();
        for id in ids {
            self.start(id);
        }
    }

    fn clear_completed(&mut self) {
        let ids: Vec<u64> = self.saved.downloads.iter().filter(|d| d.status == Status::Complete).map(|d| d.id).collect();
        self.delete(&ids, false);
        self.toast(t("toast.cleared"), Tone::Success);
    }

    fn start_queue(&mut self) {
        self.queue_running = true;
        self.toast(t("toast.queue_started"), Tone::Info);
    }

    fn stop_queue(&mut self) {
        self.queue_running = false;
        let ids: Vec<u64> = self
            .saved
            .downloads
            .iter()
            .filter(|d| d.in_queue && self.jobs.contains_key(&d.id))
            .map(|d| d.id)
            .collect();
        for id in ids {
            self.stop(id);
            if let Some(d) = self.find_mut(id) {
                d.status = Status::Queued;
            }
        }
    }

    fn redownload(&mut self, id: u64) {
        self.stop(id);
        if let Some(d) = self.find_mut(id) {
            let _ = std::fs::remove_file(d.part_path());
            d.segments.clear();
            d.downloaded = 0;
            d.size = None;
            d.status = Status::Paused;
        }
        self.start(id);
    }

    fn delete(&mut self, ids: &[u64], with_file: bool) {
        for &id in ids {
            self.stop(id);
            if let Some(d) = self.find(id) {
                if d.status != Status::Complete {
                    let _ = std::fs::remove_file(d.part_path());
                } else if with_file {
                    let _ = std::fs::remove_file(d.final_path());
                }
            }
            self.saved.downloads.retain(|d| d.id != id);
            if self.selected == Some(id) {
                self.selected = None;
            }
        }
        self.dirty = true;
    }

    fn add_downloads(&mut self, dlg: &AddDialog, now: bool) -> Result<(), String> {
        let urls: Vec<String> = dlg
            .urls
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();
        if urls.is_empty() {
            return Err(t("add.err_empty").into());
        }
        if let Some(bad) = urls
            .iter()
            .find(|u| !(u.starts_with("http://") || u.starts_with("https://")))
        {
            return Err(tf!("add.err_not_http", url = bad));
        }
        let single = urls.len() == 1;
        let mut first = None;
        for url in urls {
            let youtube = ytdlp::is_youtube(&url);
            let quality = if single && youtube { dlg.yt.as_ref().and_then(|y| y.chosen()) } else { None };
            if single && youtube && !ytdlp::ready() {
                return Err(t("add.err_need_helper").into());
            }
            let name = if single && !dlg.name.trim().is_empty() && !(youtube && dlg.name.to_ascii_lowercase().starts_with("watch")) {
                sanitize(dlg.name.trim())
            } else if youtube {
                // yt-dlp fills in the video's title.
                "%(title)s.mp4".to_string()
            } else {
                name_from_url(&url)
            };
            let yt_format = if youtube { Some(quality.as_ref().map(|q| q.selector.clone()).unwrap_or_else(ytdlp::default_selector)) } else { None };
            let category = if single && dlg.cat_edited {
                dlg.category
            } else if youtube {
                if quality.as_ref().is_some_and(|q| q.audio_only) { Category::Music } else { Category::Video }
            } else {
                Category::for_file(&name)
            };
            let auto_dir = !(single && (dlg.dir_edited || dlg.cat_edited));
            let save_dir = if single && dlg.dir_edited {
                dlg.dir.clone()
            } else {
                self.saved.settings.dir_for(category)
            };
            let id = self.saved.next_id;
            self.saved.next_id += 1;
            self.saved.downloads.push(Download {
                id,
                url,
                file_name: name,
                name_fixed: single && dlg.name_edited,
                save_dir,
                auto_dir,
                category,
                size: None,
                downloaded: 0,
                status: if now { Status::Paused } else { Status::Queued },
                resumable: None,
                segments: Vec::new(),
                connections: dlg.connections,
                in_queue: !now,
                added: now_text(),
                last_try: String::new(),
                description: dlg.description.clone(),
                referer: dlg.referer.clone(),
                yt_format,
            });
            first.get_or_insert(id);
            if now {
                self.start(id);
            }
        }
        self.selected = first;
        self.dirty = true;
        if !now {
            self.toast(t("toast.queued"), Tone::Info);
        }
        Ok(())
    }

    fn open_add(&mut self) {
        self.add = Some(AddDialog {
            urls: String::new(),
            name: String::new(),
            name_edited: false,
            category: Category::General,
            cat_edited: false,
            dir: self.saved.settings.dir_for(Category::General),
            dir_edited: false,
            connections: self.saved.settings.connections,
            description: String::new(),
            error: None,
            focus: true,
            referer: String::new(),
            yt: None,
        });
    }

    /// Links the browser extension sent: each opens the download window in turn.
    fn check_browser(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.browser_rx {
            while let Ok(inc) = rx.try_recv() {
                self.incoming.push_back(inc);
            }
        }
        if self.quick.is_some() {
            return;
        }
        let Some(inc) = self.incoming.pop_front() else { return };
        self.open_quick(&inc);
        ctx.request_repaint();
    }

    /// Opens the small floating download window for a link from the browser.
    fn open_quick(&mut self, inc: &Incoming) {
        let name = browser_name(inc);
        self.open_add_with(&inc.url);
        let settings = self.saved.settings.clone();
        let Some(mut dlg) = self.add.take() else { return };
        dlg.name = name;
        dlg.name_edited = true;
        dlg.category = Category::for_file(&dlg.name);
        dlg.dir = settings.dir_for(dlg.category);
        dlg.referer = inc.page.clone();
        if !inc.title.trim().is_empty() {
            dlg.description = tf!("add.from_page", title = inc.title.trim());
        }
        self.quick = Some(QuickAdd {
            dlg,
            page_title: inc.title.trim().to_string(),
            remember: settings.fixed_dir.is_some(),
            size: Vec2::new(QUICK_WIDTH, 300.0),
            picked: Arc::new(std::sync::Mutex::new(None)),
            picking: false,
        });
    }

    fn open_add_with(&mut self, url: &str) {
        self.open_add();
        let settings = self.saved.settings.clone();
        if let Some(dlg) = self.add.as_mut() {
            dlg.urls = url.to_string();
            (dlg.name, dlg.category) = guess_name(url);
            dlg.dir = settings.dir_for(dlg.category);
            dlg.focus = false;
        }
    }

    // ------------------------------------------------------------ copied links

    fn check_clipboard(&mut self) {
        let Some(rx) = &self.clip_rx else { return };
        let mut newest = None;
        while let Ok(text) = rx.try_recv() {
            newest = Some(text);
        }
        if let Some(text) = newest {
            if self.saved.settings.watch_clipboard && !self.in_background {
                if let Some(url) = looks_downloadable(&text) {
                    if !self.saved.downloads.iter().any(|d| d.url == url) {
                        self.clip_offer = Some((url, Instant::now()));
                    }
                }
            }
        }
        if self.clip_offer.as_ref().is_some_and(|o| o.1.elapsed() > Duration::from_secs(20)) {
            self.clip_offer = None;
        }
    }

    fn clipboard_offer(&mut self, ctx: &egui::Context) {
        let Some((url, _)) = self.clip_offer.clone() else { return };
        let p = self.pal;
        let name = name_from_url(&url);
        let cat = Category::for_file(&name);
        let mut choice = 0;
        egui::Area::new(egui::Id::new("clip_offer"))
            .anchor(Align2::RIGHT_TOP, [-28.0, 120.0])
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .corner_radius(theme::radius::PANEL)
                    .inner_margin(egui::Margin::same(18))
                    .show(ui, |ui| {
                        ui.set_width(380.0);
                        ui.horizontal(|ui| {
                            ui.add(theme::icon_image("link", 18.0, p.accent_text));
                            ui.label(RichText::new(t("clip.title")).font(theme::semibold(15.0)));
                        });
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            views::file_tile(ui, cat, 36.0);
                            ui.vertical(|ui| {
                                ui.add(egui::Label::new(RichText::new(&name).font(theme::medium(15.0))).truncate());
                                ui.add(egui::Label::new(RichText::new(&url).small().color(p.muted)).truncate());
                            });
                        });
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            if button(ui, &p, ButtonKind::Primary, Some("download2"), t("clip.download"), true).clicked() {
                                choice = 1;
                            }
                            if button(ui, &p, ButtonKind::Secondary, None, t("clip.dismiss"), true).clicked() {
                                choice = 2;
                            }
                        });
                    });
            });
        match choice {
            1 => {
                self.clip_offer = None;
                self.open_add_with(&url);
            }
            2 => self.clip_offer = None,
            _ => {}
        }
    }

    // ------------------------------------------------------------ per-frame upkeep

    fn sync_jobs(&mut self) {
        let ids: Vec<u64> = self.jobs.keys().copied().collect();
        let mut done = Vec::new();
        for id in ids {
            let job = self.jobs[&id].clone();
            let info = job.info.lock().unwrap().clone();
            let segs = job.segments();
            let got = job.downloaded();
            self.conns.insert(id, job.conns.lock().unwrap().clone());
            let finished = job.finished.load(Ordering::Acquire);
            if let Some(d) = self.find_mut(id) {
                d.file_name = info.file_name;
                d.save_dir = info.save_dir;
                d.category = info.category;
                d.size = info.size;
                d.resumable = info.resumable;
                if !segs.is_empty() {
                    d.segments = segs;
                }
                d.downloaded = got;
                d.status = info.status.clone();
                if finished {
                    if d.status == Status::Complete {
                        d.downloaded = d.size.unwrap_or(d.downloaded);
                        d.in_queue = false;
                    } else if d.status.is_active() {
                        d.status = Status::Paused;
                    }
                    done.push((id, d.file_name.clone(), d.status.clone()));
                }
            }
            if let Some(sp) = self.speeds.get_mut(&id) {
                let dt = sp.t.elapsed().as_secs_f64();
                if dt >= 0.8 {
                    let inst = got.saturating_sub(sp.bytes) as f64 / dt;
                    sp.rate = if sp.rate == 0.0 { inst } else { sp.rate * 0.6 + inst * 0.4 };
                    sp.bytes = got;
                    sp.t = Instant::now();
                }
            }
        }
        for (id, name, status) in done {
            self.jobs.remove(&id);
            self.speeds.remove(&id);
            self.dirty = true;
            let s = &self.saved.settings;
            let (notice, windows) = (s.finished_popup, s.windows_notice || (!s.finished_popup && self.in_background));
            match status {
                Status::Complete => {
                    self.activity.ended(id, true, notice);
                    if windows {
                        desktop::notify(t("notify.completed"), &name);
                    }
                    self.toast(tf!("toast.completed", name = name), Tone::Success)
                }
                Status::Error(e) => {
                    self.activity.ended(id, false, notice);
                    self.toast(tf!("toast.failed", name = name, error = render(&e)), Tone::Danger)
                }
                _ => self.activity.ended(id, false, false),
            }
        }
    }

    fn run_queue(&mut self) {
        if !self.queue_running {
            return;
        }
        let active = self
            .saved
            .downloads
            .iter()
            .filter(|d| d.in_queue && self.jobs.contains_key(&d.id))
            .count();
        let room = (self.saved.settings.queue_parallel.clamp(1, 10) as usize).saturating_sub(active);
        let next: Vec<u64> = self
            .saved
            .downloads
            .iter()
            .filter(|d| {
                d.in_queue && !self.jobs.contains_key(&d.id) && matches!(d.status, Status::Queued | Status::Paused)
            })
            .take(room)
            .map(|d| d.id)
            .collect();
        if next.is_empty() && active == 0 {
            self.queue_running = false;
            self.toast(t("toast.queue_finished"), Tone::Success);
            return;
        }
        for id in next {
            self.start(id);
        }
    }

    fn run_scheduler(&mut self) {
        let s = &self.saved.settings;
        if !s.sched_on && !s.sched_stop_on {
            return;
        }
        let now = chrono::Local::now().format("%H:%M").to_string();
        if now == self.sched_minute {
            return;
        }
        self.sched_minute = now.clone();
        let (start_on, start, stop_on, stop) = (s.sched_on, s.sched_start.clone(), s.sched_stop_on, s.sched_stop.clone());
        if start_on && now == start.trim() && !self.queue_running {
            self.queue_running = true;
            self.toast(t("toast.sched_started"), Tone::Info);
        }
        if stop_on && now == stop.trim() && self.queue_running {
            self.stop_queue();
            self.toast(t("toast.sched_stopped"), Tone::Warning);
        }
    }

    fn save_now(&mut self) {
        if self.demo || self.screenshot.is_some() {
            return;
        }
        if self.wipe.done {
            if !self.dirty {
                return;
            }
            self.wipe.done = false;
        }
        for (id, job) in &self.jobs {
            let segs = job.segments();
            let got = job.downloaded();
            if let Some(d) = self.saved.downloads.iter_mut().find(|d| d.id == *id) {
                if !segs.is_empty() {
                    d.segments = segs;
                }
                d.downloaded = got;
            }
        }
        store(&self.saved);
        self.dirty = false;
        self.last_save = Instant::now();
    }

    fn rate_of(&self, id: u64) -> f64 {
        self.speeds.get(&id).map(|s| s.rate).unwrap_or(0.0)
    }

    fn visible(&self) -> Vec<usize> {
        let q = self.search.to_lowercase();
        self.saved
            .downloads
            .iter()
            .enumerate()
            .filter(|(_, d)| match self.filter {
                Filter::All => true,
                Filter::Cat(c) => d.category == c,
                Filter::Unfinished => d.status != Status::Complete,
                Filter::Finished => d.status == Status::Complete,
                Filter::Queue => d.in_queue,
            })
            .filter(|(_, d)| match self.status_filter {
                StatusFilter::All => true,
                StatusFilter::Active => d.status.is_active(),
                StatusFilter::Completed => d.status == Status::Complete,
                StatusFilter::Errors => matches!(d.status, Status::Error(_)),
            })
            .filter(|(_, d)| {
                q.is_empty() || d.file_name.to_lowercase().contains(&q) || d.url.to_lowercase().contains(&q)
            })
            .map(|(i, _)| i)
            .collect()
    }

    fn do_action(&mut self, ctx: &egui::Context, id: u64, what: &str) {
        let Some(d) = self.find(id).cloned() else { return };
        match what {
            "open" => {
                let path = d.final_path();
                let viewer = (self.saved.settings.use_viewer && path.is_file())
                    .then(|| crate::viewer::Viewer::open(path.clone(), self.saved.settings.player_volume))
                    .flatten();
                match viewer {
                    Some(v) => self.viewer = Some(v),
                    None => open_path(&path, false),
                }
            }
            "folder" => {
                if d.status == Status::Complete && d.final_path().exists() {
                    open_path(&d.final_path(), true)
                } else {
                    let _ = std::fs::create_dir_all(&d.save_dir);
                    open_path(&PathBuf::from(&d.save_dir), false)
                }
            }
            "start" => self.start(id),
            "stop" => self.stop(id),
            "again" => self.redownload(id),
            "queue" => {
                if let Some(d) = self.find_mut(id) {
                    d.in_queue = !d.in_queue;
                    if d.in_queue && d.status == Status::Paused {
                        d.status = Status::Queued;
                    }
                }
                self.dirty = true;
            }
            "copy" => {
                ctx.copy_text(d.url.clone());
                self.toast(t("toast.copied"), Tone::Info);
            }
            "delete" => self.confirm_delete = Some((vec![id], false)),
            _ => {}
        }
    }

    // ------------------------------------------------------------ dialogs

    fn add_window(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = self.add.take() else { return };
        let mut open = true;
        let mut result: Option<bool> = None;
        let mut cancelled = false;
        let settings = self.saved.settings.clone();
        let helper = &mut self.helper;
        let p = self.pal;
        theme::dialog(ctx, &p, "add_dialog", 600.0, &mut open, |ui| {
            theme::dialog_title(ui, &p, t("add.title"), Some(t("add.subtitle")));
            views::field_label(ui, &p, t("add.address"));
            let r = ui.add(
                egui::TextEdit::multiline(&mut dlg.urls)
                    .desired_rows(3)
                    .desired_width(f32::INFINITY)
                    .margin(egui::Margin::symmetric(12, 10))
                    .hint_text(t("add.address_hint")),
            );
            if dlg.focus {
                r.request_focus();
                dlg.focus = false;
            }
            let lines: Vec<String> = dlg.urls.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
            let single = lines.len() <= 1;
            if r.changed() && single {
                if let Some(u) = lines.first() {
                    let (n, c) = guess_name(u);
                    if !dlg.name_edited {
                        dlg.name = n;
                    }
                    if !dlg.cat_edited {
                        dlg.category = if dlg.name.is_empty() { c } else { Category::for_file(&dlg.name) };
                    }
                    if !dlg.dir_edited {
                        dlg.dir = settings.dir_for(dlg.category);
                    }
                }
            }
            if single {
                if let Some(u) = lines.first() {
                    if ytdlp::is_youtube(u) {
                        ui.add_space(10.0);
                        youtube_panel(ui, &p, &mut dlg, u, helper, &settings);
                    }
                }
            }
            if !single {
                ui.label(RichText::new(tn("add.many_links", lines.len() as u64)).small().color(p.muted));
            }
            ui.add_space(12.0);
            ui.add_enabled_ui(single, |ui| {
                views::field_label(ui, &p, t("add.save_as"));
                let edit = egui::TextEdit::singleline(&mut dlg.name)
                    .desired_width(f32::INFINITY)
                    .margin(egui::Margin::symmetric(12, 9))
                    .hint_text(t("add.save_as_hint"));
                if ui.add(edit).changed() {
                    dlg.name_edited = !dlg.name.trim().is_empty();
                    if !dlg.cat_edited {
                        dlg.category = Category::for_file(&dlg.name);
                        if !dlg.dir_edited {
                            dlg.dir = settings.dir_for(dlg.category);
                        }
                    }
                }
            });
            ui.add_space(10.0);
            ui.columns(2, |cols| {
                cols[0].add_enabled_ui(single, |ui| {
                    views::field_label(ui, &p, t("add.category"));
                    let before = dlg.category;
                    egui::ComboBox::from_id_salt("cat")
                        .width(ui.available_width())
                        .selected_text(dlg.category.label())
                        .show_ui(ui, |ui| {
                            for c in Category::ALL {
                                ui.selectable_value(&mut dlg.category, c, c.label());
                            }
                        });
                    if before != dlg.category {
                        dlg.cat_edited = true;
                        if !dlg.dir_edited {
                            dlg.dir = settings.dir_for(dlg.category);
                        }
                    }
                });
                views::field_label(&mut cols[1], &p, t("add.connections"));
                connections_combo(&mut cols[1], "add_conn", &mut dlg.connections);
            });
            ui.add_space(10.0);
            ui.add_enabled_ui(single, |ui| {
                views::field_label(ui, &p, t("add.folder"));
                if ui.add(egui::TextEdit::singleline(&mut dlg.dir).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(12, 9))).changed() {
                    dlg.dir_edited = true;
                }
            });
            ui.add_space(10.0);
            views::field_label(ui, &p, t("add.description"));
            ui.add(egui::TextEdit::singleline(&mut dlg.description).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(12, 9)));
            if let Some(e) = &dlg.error {
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.add(theme::icon_image("alert-triangle", 16.0, p.danger));
                    ui.label(RichText::new(e).color(p.danger));
                });
            }
            ui.add_space(20.0);
            ui.horizontal(|ui| {
                if button(ui, &p, ButtonKind::Primary, Some("download2"), t("add.download_now"), true).clicked() {
                    result = Some(true);
                }
                if button(ui, &p, ButtonKind::Secondary, Some("list"), t("add.add_to_queue"), true).clicked() {
                    result = Some(false);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if button(ui, &p, ButtonKind::Ghost, None, t("common.cancel"), true).clicked() {
                        cancelled = true;
                    }
                });
            });
        });
        if cancelled || !open {
            return;
        }
        if let Some(now) = result {
            match self.add_downloads(&dlg, now) {
                Ok(()) => return,
                Err(e) => dlg.error = Some(e),
            }
        }
        self.add = Some(dlg);
    }

    /// The small floating window for links from the browser: its own window,
    /// always on top, in the corner above the taskbar. It works while the main
    /// window waits in the background.
    fn quick_window(&mut self, ctx: &egui::Context) {
        let Some(mut q) = self.quick.take() else { return };
        if q.picking {
            if let Some(answer) = q.picked.lock().unwrap().take() {
                q.picking = false;
                if let Some(dir) = answer {
                    q.dlg.dir = dir.to_string_lossy().into_owned();
                    q.dlg.dir_edited = true;
                }
            }
        }
        let p = self.pal;
        let settings = self.saved.settings.clone();
        let waiting = self.incoming.len();
        let helper = &mut self.helper;
        let mut action = None;
        let mut measured = q.size.y;
        let mut draw = |ui: &mut egui::Ui, q: &mut QuickAdd, action: &mut Option<QuickAction>, measured: &mut f32| {
            let top = ui.min_rect().top();
            *action = quick_contents(ui, &p, q, helper, &settings, waiting);
            *measured = (ui.min_rect().bottom() - top + 2.0 * 18.0).ceil();
        };
        if self.screenshot.is_some() {
            // Screenshots: the same contents, drawn in the main window.
            egui::CentralPanel::default().frame(egui::Frame::new().fill(p.bg).inner_margin(egui::Margin::same(18))).show(ctx, |ui| {
                draw(ui, &mut q, &mut action, &mut measured);
            });
        } else {
            static ICON: std::sync::OnceLock<Option<Arc<egui::IconData>>> = std::sync::OnceLock::new();
            let ppp = ctx.input(|i| i.viewport().native_pixels_per_point).unwrap_or(1.0).max(0.5);
            let size = q.size;
            let mut builder = egui::ViewportBuilder::default()
                .with_title(t("quick.title"))
                .with_inner_size(size)
                .with_resizable(false)
                .with_maximize_button(false)
                .with_active(true)
                // Dropped while the folder picker is open, so the picker isn't hidden behind it.
                .with_window_level(if q.picking { egui::WindowLevel::Normal } else { egui::WindowLevel::AlwaysOnTop });
            if let Some(icon) = ICON.get_or_init(|| theme::window_icon().map(Arc::new)) {
                builder = builder.with_icon(icon.clone());
            }
            if let Some((_, _, r, b)) = desktop::work_area() {
                // Bottom-right, above the taskbar (the title bar is about 32 points tall).
                builder = builder.with_position(egui::pos2(r / ppp - size.x - 20.0, b / ppp - size.y - 32.0 - 20.0));
            }
            ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("quick_add"), builder, |ctx, _class| {
                if ctx.input(|i| i.viewport().close_requested()) {
                    action = Some(QuickAction::Cancel);
                }
                egui::CentralPanel::default().frame(egui::Frame::new().fill(p.bg).inner_margin(egui::Margin::same(18))).show(ctx, |ui| {
                    let mut a = None;
                    draw(ui, &mut q, &mut a, &mut measured);
                    action = action.or(a);
                });
            });
        }
        if (measured - q.size.y).abs() > 1.0 {
            q.size.y = measured.clamp(200.0, 760.0);
            ctx.request_repaint();
        }
        match action {
            None => self.quick = Some(q),
            Some(QuickAction::Cancel) => {}
            Some(QuickAction::More) => {
                q.dlg.focus = false;
                self.add = Some(q.dlg);
                self.show_main(ctx);
            }
            Some(QuickAction::Download) => {
                let before = self.saved.settings.fixed_dir.clone();
                let dir = q.dlg.dir.trim().to_string();
                if q.remember && !dir.is_empty() {
                    self.saved.settings.fixed_dir = Some(dir.clone());
                } else if !q.remember {
                    self.saved.settings.fixed_dir = None;
                }
                // The download goes exactly where the window showed.
                if !dir.is_empty() {
                    q.dlg.dir = dir;
                    q.dlg.dir_edited = true;
                }
                match self.add_downloads(&q.dlg, true) {
                    Ok(()) => {
                        self.dirty = true;
                        if self.in_background && !self.saved.settings.progress_popup {
                            let name = if q.dlg.name.contains("%(") { q.page_title.clone() } else { q.dlg.name.clone() };
                            desktop::notify(t("quick.started"), &name);
                        }
                    }
                    Err(e) => {
                        self.saved.settings.fixed_dir = before;
                        q.dlg.error = Some(e);
                        self.quick = Some(q);
                    }
                }
            }
        }
    }

    fn set_language(&mut self, l: Lang) {
        self.saved.settings.language = Some(l);
        i18n::set_lang(l);
        self.dirty = true;
    }

    fn set_theme(&mut self, m: ThemeMode) {
        self.saved.settings.theme = m;
        self.dirty = true;
    }

    fn options_window(&mut self, ctx: &egui::Context) {
        let Some((mut s, mut tab)) = self.options.take() else { return };
        let p = self.pal;
        let mut open = true;
        let mut save = false;
        let mut cancel = false;
        let mut new_lang = None;
        let mut new_theme = None;
        let current_lang = i18n::lang();
        let current_theme = self.saved.settings.theme;
        let has_uninstaller = Self::uninstaller().is_some();
        let data_folder = data_dir();
        let mut wipe_asked = false;
        let mut uninstall_asked = false;
        theme::dialog(ctx, &p, "settings_dialog", 740.0, &mut open, |ui| {
            theme::dialog_title(ui, &p, t("settings.title"), None);
            ui.horizontal_wrapped(|ui| {
                for (tb, label) in [
                    (OptTab::General, t("settings.tab_general")),
                    (OptTab::Notices, t("settings.tab_notices")),
                    (OptTab::Connection, t("settings.tab_connection")),
                    (OptTab::Speed, t("settings.tab_speed")),
                    (OptTab::Queue, t("settings.tab_queue")),
                    (OptTab::Data, t("settings.tab_data")),
                ] {
                    if theme::pill(ui, &p, tab == tb, label, 38.0).clicked() {
                        tab = tb;
                    }
                }
            });
            ui.add_space(18.0);
            match tab {
                OptTab::General => {
                    views::section_label(ui, &p, t("settings.language"));
                    ui.horizontal_wrapped(|ui| {
                        for l in Lang::ALL {
                            if theme::pill(ui, &p, current_lang == l, l.native_name(), 38.0).clicked() {
                                new_lang = Some(l);
                            }
                        }
                    });
                    ui.add_space(14.0);
                    views::section_label(ui, &p, t("settings.appearance"));
                    ui.horizontal_wrapped(|ui| {
                        for m in ThemeMode::ALL {
                            if theme::pill(ui, &p, current_theme == m, m.label(), 38.0).clicked() {
                                new_theme = Some(m);
                            }
                        }
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        theme::switch(ui, &p, &mut s.blur_dialogs, t("settings.blur_dialogs"));
                        ui.label(t("settings.blur_dialogs"));
                    });
                    ui.label(RichText::new(t("settings.applies_now")).small().color(p.muted));
                    ui.add_space(14.0);
                    views::section_label(ui, &p, t("settings.download_folder"));
                    ui.add(egui::TextEdit::singleline(&mut s.download_dir).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(12, 9)));
                    ui.label(RichText::new(t("settings.folder_hint")).small().color(p.muted));
                    if let Some(dir) = s.fixed_dir.clone() {
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.add(theme::icon_image("folder", 16.0, p.accent_text));
                            ui.label(tf!("settings.fixed_dir", dir = dir));
                            if button(ui, &p, ButtonKind::Ghost, None, t("settings.use_categories"), true).clicked() {
                                s.fixed_dir = None;
                            }
                        });
                    }
                    ui.add_space(14.0);
                    views::section_label(ui, &p, t("settings.background"));
                    ui.horizontal(|ui| {
                        theme::switch(ui, &p, &mut s.run_in_background, t("settings.run_in_background"));
                        ui.label(t("settings.run_in_background"));
                    });
                    if cfg!(windows) {
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            theme::switch(ui, &p, &mut s.autostart, t("settings.autostart"));
                            ui.label(t("settings.autostart"));
                        });
                    }
                    ui.label(RichText::new(t("settings.background_hint")).small().color(p.muted));
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        theme::switch(ui, &p, &mut s.auto_update, t("settings.auto_update"));
                        ui.label(t("settings.auto_update"));
                    });
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        theme::switch(ui, &p, &mut s.watch_clipboard, t("settings.watch_clipboard"));
                        ui.label(t("settings.watch_clipboard"));
                    });
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        theme::switch(ui, &p, &mut s.use_viewer, t("settings.use_viewer"));
                        ui.label(t("settings.use_viewer"));
                    });
                    ui.label(RichText::new(t("settings.use_viewer_hint")).small().color(p.muted));
                    ui.add_space(14.0);
                    views::section_label(ui, &p, t("settings.file_types"));
                    egui::Grid::new("masks").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
                        for c in Category::ALL.iter().skip(1) {
                            ui.horizontal(|ui| {
                                ui.add(theme::icon_image(c.nav_icon(), 16.0, p.muted));
                                ui.label(c.label());
                            });
                            ui.label(RichText::new(c.masks()).small().color(p.muted));
                            ui.end_row();
                        }
                    });
                }
                OptTab::Notices => {
                    views::section_label(ui, &p, t("settings.while_downloading"));
                    ui.horizontal(|ui| {
                        theme::switch(ui, &p, &mut s.progress_popup, t("settings.progress_popup"));
                        ui.label(t("settings.progress_popup"));
                    });
                    ui.label(RichText::new(t("settings.progress_popup_hint")).small().color(p.muted));
                    ui.add_space(14.0);
                    views::section_label(ui, &p, t("settings.when_finished"));
                    ui.horizontal(|ui| {
                        theme::switch(ui, &p, &mut s.finished_popup, t("settings.finished_popup"));
                        ui.label(t("settings.finished_popup"));
                    });
                    ui.add_space(8.0);
                    ui.add_enabled_ui(s.finished_popup, |ui| {
                        ui.label(RichText::new(t("settings.close_after")).color(p.muted));
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            for secs in CLOSE_CHOICES {
                                let label = if secs == 0 { t("settings.close_never").to_string() } else { tf!("settings.close_secs", n = secs) };
                                if theme::pill(ui, &p, s.popup_close_secs == secs, &label, 34.0).clicked() {
                                    s.popup_close_secs = secs;
                                }
                            }
                        });
                    });
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        theme::switch(ui, &p, &mut s.windows_notice, t("settings.windows_notice"));
                        ui.label(t("settings.windows_notice"));
                    });
                    ui.add_space(14.0);
                    views::section_label(ui, &p, t("settings.popup_corner"));
                    ui.horizontal_wrapped(|ui| {
                        for c in Corner::ALL {
                            if theme::pill(ui, &p, s.popup_corner == c, c.label(), 34.0).clicked() {
                                s.popup_corner = c;
                            }
                        }
                    });
                    ui.label(RichText::new(t("settings.popup_hint")).small().color(p.muted));
                }
                OptTab::Data => {
                    views::section_label(ui, &p, t("data.where"));
                    ui.label(RichText::new(data_folder.display().to_string()).monospace().small().color(p.muted));
                    ui.add_space(6.0);
                    if button(ui, &p, ButtonKind::Secondary, Some("folder-open"), t("data.open_folder"), data_folder.exists()).clicked() {
                        open_path(&data_folder, false);
                    }
                    ui.add_space(18.0);
                    views::section_label(ui, &p, t("data.delete_title"));
                    ui.label(RichText::new(t("data.delete_body")).color(p.muted));
                    ui.add_space(8.0);
                    if button(ui, &p, ButtonKind::Danger, Some("trash"), t("data.delete_button"), true).clicked() {
                        wipe_asked = true;
                    }
                    ui.add_space(18.0);
                    views::section_label(ui, &p, t("data.uninstall_title"));
                    if has_uninstaller {
                        ui.label(RichText::new(t("data.uninstall_body")).color(p.muted));
                        ui.add_space(8.0);
                        if button(ui, &p, ButtonKind::Secondary, Some("x-circle"), t("data.uninstall_button"), true).clicked() {
                            uninstall_asked = true;
                        }
                    } else {
                        ui.label(RichText::new(t("data.not_installed")).color(p.muted));
                    }
                }
                OptTab::Connection => {
                    views::section_label(ui, &p, t("settings.max_connections"));
                    connections_combo(ui, "opt_conn", &mut s.connections);
                    if s.connections > 8 {
                        ui.add_space(6.0);
                        ui.label(RichText::new(t("settings.many_connections_warning")).color(p.warning));
                    }
                    ui.add_space(14.0);
                    views::section_label(ui, &p, t("settings.retries"));
                    ui.add(egui::DragValue::new(&mut s.retries).range(0..=100));
                    ui.add_space(14.0);
                    views::section_label(ui, &p, t("settings.timeout"));
                    ui.add(egui::DragValue::new(&mut s.timeout_secs).range(5..=600).suffix(" s"));
                }
                OptTab::Speed => {
                    ui.horizontal(|ui| {
                        theme::switch(ui, &p, &mut s.limiter_on, t("settings.use_limiter"));
                        ui.label(t("settings.use_limiter"));
                    });
                    ui.add_space(14.0);
                    views::section_label(ui, &p, t("settings.max_speed"));
                    ui.add_enabled(s.limiter_on, egui::DragValue::new(&mut s.limit_kbps).range(1..=1_000_000).speed(16.0).suffix(" KB/s"));
                    ui.label(RichText::new(t("settings.limit_shared")).small().color(p.muted));
                }
                OptTab::Queue => {
                    views::section_label(ui, &p, t("settings.queue_parallel"));
                    ui.add(egui::DragValue::new(&mut s.queue_parallel).range(1..=10));
                    ui.label(RichText::new(t("settings.queue_hint")).small().color(p.muted));
                }
            }
            ui.add_space(22.0);
            ui.horizontal(|ui| {
                if button(ui, &p, ButtonKind::Primary, Some("check-circle"), t("common.save"), true).clicked() {
                    save = true;
                }
                if button(ui, &p, ButtonKind::Secondary, None, t("common.cancel"), true).clicked() {
                    cancel = true;
                }
            });
        });
        if wipe_asked {
            self.wipe.confirm = true;
        }
        if uninstall_asked {
            self.start_uninstall();
        }
        // Language and appearance apply (and are kept) right away.
        if let Some(l) = new_lang {
            self.set_language(l);
            s.language = Some(l);
        }
        if let Some(m) = new_theme {
            self.set_theme(m);
            s.theme = m;
        }
        if save {
            s.language = self.saved.settings.language;
            s.theme = self.saved.settings.theme;
            self.limiter.set(s.limiter_on, s.limit_kbps);
            if cfg!(windows) && s.autostart != desktop::autostart_enabled() {
                if let Err(e) = desktop::set_autostart(s.autostart) {
                    self.toast(tf!("settings.autostart_failed", error = e), Tone::Danger);
                }
            }
            self.saved.settings = s;
            self.dirty = true;
            self.toast(t("toast.settings_saved"), Tone::Success);
            return;
        }
        if open && !cancel {
            self.options = Some((s, tab));
        }
    }

    fn scheduler_window(&mut self, ctx: &egui::Context) {
        let Some(mut s) = self.scheduler.take() else { return };
        let p = self.pal;
        let mut open = true;
        let mut save = false;
        let mut cancel = false;
        let pending = self.saved.downloads.iter().filter(|d| d.in_queue && d.status != Status::Complete).count();
        theme::dialog(ctx, &p, "scheduler_dialog", 460.0, &mut open, |ui| {
            theme::dialog_title(ui, &p, t("sched.title"), Some(t("sched.subtitle")));
            for (on, time, label) in [(&mut s.sched_on, &mut s.sched_start, t("sched.start_at")), (&mut s.sched_stop_on, &mut s.sched_stop, t("sched.stop_at"))] {
                ui.horizontal(|ui| {
                    theme::switch(ui, &p, on, label);
                    ui.label(label);
                    ui.add_enabled(*on, egui::TextEdit::singleline(time).desired_width(70.0).margin(egui::Margin::symmetric(10, 8)));
                    ui.label(RichText::new(t("sched.format")).small().color(p.muted));
                });
                ui.add_space(8.0);
            }
            let ok = (!s.sched_on || valid_time(&s.sched_start)) && (!s.sched_stop_on || valid_time(&s.sched_stop));
            if !ok {
                ui.horizontal(|ui| {
                    ui.add(theme::icon_image("alert-triangle", 16.0, p.danger));
                    ui.label(RichText::new(t("sched.err_time")).color(p.danger));
                });
            }
            ui.add_space(6.0);
            ui.label(RichText::new(tn("sched.pending", pending as u64)).color(p.muted));
            ui.add_space(18.0);
            ui.horizontal(|ui| {
                if button(ui, &p, ButtonKind::Primary, Some("check-circle"), t("common.save"), ok).clicked() {
                    save = true;
                }
                if button(ui, &p, ButtonKind::Secondary, None, t("common.cancel"), true).clicked() {
                    cancel = true;
                }
            });
        });
        if save {
            let st = &mut self.saved.settings;
            st.sched_on = s.sched_on;
            st.sched_start = fix_time(&s.sched_start);
            st.sched_stop_on = s.sched_stop_on;
            st.sched_stop = fix_time(&s.sched_stop);
            self.sched_minute.clear();
            self.dirty = true;
            self.toast(t("toast.sched_saved"), Tone::Success);
            return;
        }
        if open && !cancel {
            self.scheduler = Some(s);
        }
    }

    fn delete_window(&mut self, ctx: &egui::Context) {
        let Some((ids, mut with_file)) = self.confirm_delete.take() else { return };
        let p = self.pal;
        let mut open = true;
        let mut go = false;
        let mut cancel = false;
        let names: Vec<String> = ids.iter().filter_map(|id| self.find(*id)).map(|d| d.file_name.clone()).collect();
        let any_complete = ids.iter().filter_map(|id| self.find(*id)).any(|d| d.status == Status::Complete);
        theme::dialog(ctx, &p, "delete_dialog", 460.0, &mut open, |ui| {
            theme::dialog_title(ui, &p, t("delete.title"), None);
            ui.label(tf!("delete.body", name = names.join(", ")));
            ui.add_space(10.0);
            if any_complete {
                ui.horizontal(|ui| {
                    theme::switch(ui, &p, &mut with_file, t("delete.with_file"));
                    ui.label(t("delete.with_file"));
                });
            } else {
                ui.label(RichText::new(t("delete.partial_note")).small().color(p.muted));
            }
            ui.add_space(18.0);
            ui.horizontal(|ui| {
                if button(ui, &p, ButtonKind::Danger, Some("trash"), t("delete.confirm"), true).clicked() {
                    go = true;
                }
                if button(ui, &p, ButtonKind::Secondary, None, t("common.cancel"), true).clicked() {
                    cancel = true;
                }
            });
        });
        if go {
            self.delete(&ids, with_file);
        } else if open && !cancel {
            self.confirm_delete = Some((ids, with_file));
        }
    }

    fn about_window(&mut self, ctx: &egui::Context) {
        if !self.about {
            return;
        }
        let p = self.pal;
        let mut open = true;
        let logo = self.art.logo.clone();
        let state = self.update.lock().unwrap().clone();
        let mut check = false;
        let mut show_prompt = false;
        theme::dialog(ctx, &p, "about_dialog", 460.0, &mut open, |ui| {
            ui.vertical_centered(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(88.0), egui::Sense::hover());
                match &logo {
                    Some(tex) => {
                        theme::paint_contain(ui.painter(), tex, r, egui::CornerRadius::ZERO, Align2::CENTER_CENTER, Color32::WHITE);
                    }
                    None => theme::paint_brand_gradient(ui.painter(), r.shrink(6.0), 20),
                }
                ui.add_space(8.0);
                ui.label(RichText::new("Downloader Pro").font(theme::bold(24.0)));
                ui.label(RichText::new(tf!("about.version", version = env!("CARGO_PKG_VERSION"))).color(p.muted));
                ui.add_space(10.0);
                ui.label(t("about.body"));
                ui.add_space(12.0);
                ui.label(RichText::new(t("about.credits")).small().color(p.muted));
                ui.add_space(14.0);
                // Updates.
                match &state {
                    update::State::Checking => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(RichText::new(t("update.checking")).color(p.muted));
                        });
                    }
                    update::State::Downloading { release, got } => {
                        ui.label(RichText::new(i18n::fill(t("update.downloading"), &[("new", &release.version), ("size", &fmt_size(*got))])).color(p.muted));
                        let frac = if release.size > 0 { *got as f32 / release.size as f32 } else { 0.0 };
                        views::slim_bar(ui, &p, frac, p.accent, 8.0);
                    }
                    update::State::Ready { release, .. } | update::State::Manual { release } => {
                        let label = format!("{} · {}", t("update.title"), release.version);
                        if button(ui, &p, ButtonKind::Primary, Some("arrow-down-circle"), &label, true).clicked() {
                            show_prompt = true;
                        }
                    }
                    other => {
                        match other {
                            update::State::UpToDate => {
                                ui.label(RichText::new(t("update.up_to_date")).color(p.success));
                            }
                            update::State::Failed(e) => {
                                ui.add(egui::Label::new(RichText::new(tf!("update.failed", error = render(e))).color(p.danger)).wrap());
                            }
                            _ => {}
                        }
                        if button(ui, &p, ButtonKind::Secondary, Some("refresh"), t("update.check"), true).clicked() {
                            check = true;
                        }
                    }
                }
                ui.add_space(14.0);
                // Links: the public repository, the author's website, donations.
                for (icon, label, url) in [
                    ("code", t("links.repo"), update::REPO_URL),
                    ("globe", t("links.website"), update::WEBSITE_URL),
                    ("heart", t("links.donate"), update::DONATE_URL),
                ] {
                    if button(ui, &p, ButtonKind::Ghost, Some(icon), label, true).on_hover_text(url).clicked() {
                        update::open_url(url);
                    }
                }
            });
        });
        self.about = open;
        if check {
            self.check_updates(ctx);
        }
        if show_prompt {
            self.about = false;
            self.update_dismissed = None;
            self.update_prompt = true;
        }
    }

    fn help_window(&mut self, ctx: &egui::Context) {
        if !self.help {
            return;
        }
        let p = self.pal;
        let mut open = true;
        theme::dialog(ctx, &p, "help_dialog", 580.0, &mut open, |ui| {
            theme::dialog_title(ui, &p, t("help.title"), None);
            let step = |ui: &mut egui::Ui, icon: &str, title: &str, text: &str| {
                ui.horizontal_top(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(40.0), egui::Sense::hover());
                    ui.painter().rect_filled(r, 12, p.accent_soft);
                    theme::paint_icon(ui, icon, egui::Rect::from_center_size(r.center(), Vec2::splat(20.0)), p.accent_text);
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(title).font(theme::semibold(15.5)));
                        ui.label(RichText::new(text).color(p.muted));
                    });
                });
                ui.add_space(12.0);
            };
            step(ui, "link-outline", t("help.copy_title"), t("help.copy_body"));
            step(ui, "layers", t("help.parts_title"), t("help.parts_body"));
            step(ui, "folder-outline", t("help.sort_title"), t("help.sort_body"));
            step(ui, "video-square", t("help.youtube_title"), t("help.youtube_body"));
            step(ui, "pause-outline", t("help.pause_title"), t("help.pause_body"));
            step(ui, "alarm-clock", t("help.queue_title"), t("help.queue_body"));
            ui.label(RichText::new(t("help.clipboard_note")).small().color(p.muted));
        });
        self.help = open;
    }

    fn browser_window(&mut self, ctx: &egui::Context) {
        if !self.browser_help {
            return;
        }
        let p = self.pal;
        let mut open = true;
        let link = self.browser_link();
        let dir = self.ext_dir.clone();
        theme::dialog(ctx, &p, "browser_dialog", 600.0, &mut open, |ui| {
            theme::dialog_title(ui, &p, t("browser.title"), Some(t("browser.intro")));
            let (tone, icon, text) = match link {
                BrowserLink::Connected => (Tone::Success, "check-circle", t("browser.state_connected")),
                BrowserLink::Disconnected => (Tone::Warning, "info-circle", t("browser.state_waiting")),
                BrowserLink::Unavailable => (Tone::Danger, "alert-triangle", t("browser.state_unavailable")),
            };
            let (fg, bg) = p.tone(tone);
            egui::Frame::new().fill(bg).corner_radius(14).inner_margin(egui::Margin::symmetric(14, 10)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.add(theme::icon_image(icon, 18.0, fg));
                    ui.add(egui::Label::new(RichText::new(tf!("browser.state_line", state = text, port = server::port())).color(fg)).wrap());
                });
            });
            ui.add_space(16.0);
            ui.label(RichText::new(t("browser.install_title")).font(theme::semibold(15.5)));
            ui.add_space(6.0);
            for (i, key) in ["browser.step1", "browser.step2", "browser.step3"].into_iter().enumerate() {
                ui.horizontal_top(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(24.0), egui::Sense::hover());
                    ui.painter().circle_filled(r.center(), 12.0, p.accent_soft);
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, (i + 1).to_string(), theme::semibold(13.0), p.accent_text);
                    ui.add(egui::Label::new(t(key)).wrap());
                });
                ui.add_space(4.0);
            }
            ui.add_space(6.0);
            match &dir {
                Ok(path) => {
                    egui::Frame::new().fill(p.surface_hi).stroke(Stroke::new(1.0_f32, p.border)).corner_radius(12).inner_margin(egui::Margin::symmetric(12, 10)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(egui::Label::new(RichText::new(path.display().to_string()).monospace()).wrap());
                    });
                    ui.add_space(10.0);
                    ui.horizontal_wrapped(|ui| {
                        if button(ui, &p, ButtonKind::Primary, Some("folder-outline"), t("browser.open_folder"), true).clicked() {
                            open_path(path, false);
                        }
                        if button(ui, &p, ButtonKind::Secondary, Some("copy"), t("browser.copy_extensions_url"), true).clicked() {
                            ui.ctx().copy_text("chrome://extensions".into());
                        }
                        if button(ui, &p, ButtonKind::Secondary, Some("copy"), t("browser.copy_path"), true).clicked() {
                            ui.ctx().copy_text(path.display().to_string());
                        }
                    });
                }
                Err(e) => {
                    ui.colored_label(p.danger, tf!("browser.folder_error", error = e));
                }
            }
            ui.add_space(14.0);
            ui.label(RichText::new(t("browser.note_idm")).small().color(p.muted));
            ui.add_space(4.0);
            ui.label(RichText::new(t("browser.note_youtube")).small().color(p.muted));
        });
        self.browser_help = open;
    }

    fn show_toasts(&mut self, ctx: &egui::Context) {
        let p = self.pal;
        self.toasts.retain(|t| t.2.elapsed() < Duration::from_secs(4));
        for (i, (text, tone, _)) in self.toasts.iter().enumerate() {
            let (fg, bg) = p.tone(*tone);
            let icon = match tone {
                Tone::Success => "check-circle",
                Tone::Danger => "alert-triangle",
                Tone::Warning => "info-circle",
                _ => "info-circle",
            };
            egui::Area::new(egui::Id::new(("toast", i)))
                .anchor(Align2::RIGHT_BOTTOM, [-28.0, -96.0 - i as f32 * 64.0])
                .order(egui::Order::Foreground)
                .interactable(false)
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style())
                        .fill(p.surface)
                        .stroke(Stroke::new(1.0_f32, p.border))
                        .corner_radius(16)
                        .inner_margin(egui::Margin::symmetric(14, 12))
                        .show(ui, |ui| {
                            ui.set_max_width(420.0);
                            ui.horizontal(|ui| {
                                let (r, _) = ui.allocate_exact_size(Vec2::splat(28.0), egui::Sense::hover());
                                ui.painter().circle_filled(r.center(), 14.0, bg);
                                theme::paint_icon(ui, icon, egui::Rect::from_center_size(r.center(), Vec2::splat(16.0)), fg);
                                ui.add(egui::Label::new(RichText::new(text).color(p.text)).wrap());
                            });
                        });
                });
        }
    }

    /// The built-in player and document viewer (its own window).
    fn viewer_window(&mut self, ctx: &egui::Context) {
        let Some(v) = self.viewer.as_mut() else { return };
        let p = self.pal;
        let keep = v.show(ctx, &p, self.screenshot.is_some());
        if (v.volume - self.saved.settings.player_volume).abs() > 0.001 {
            self.saved.settings.player_volume = v.volume;
            self.dirty = true;
        }
        let path = v.path.clone();
        match v.request.take() {
            Some(crate::viewer::Request::OpenWith) => open_path(&path, false),
            Some(crate::viewer::Request::ShowFolder) => open_path(&path, true),
            None => {}
        }
        if !keep {
            self.viewer = None;
        }
    }

    fn handle_screenshot(&mut self, ctx: &egui::Context) {
        let Some(path) = self.screenshot.clone() else { return };
        self.frame += 1;
        // Wait (up to ~15 s) for a YouTube lookup in an open download window.
        let looking = self.add.as_ref().and_then(|d| d.yt.as_ref()).is_some_and(|y| y.result.lock().unwrap().is_none());
        if looking || !self.art.ready() {
            std::thread::sleep(Duration::from_millis(16));
        }
        let ready = (!looking && self.art.ready()) || self.frame > 1000;
        ctx.request_repaint();
        if self.frame >= 120 && ready && !self.shot_sent {
            self.shot_sent = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
        }
        let shot = ctx.input(|i| {
            i.raw.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, user_data, .. } if !crate::backdrop::is_ours(user_data) => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(img) = shot {
            let [w, h] = img.size;
            let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if let Some(buf) = image::RgbaImage::from_raw(w as u32, h as u32, bytes) {
                if let Err(e) = buf.save(&path) {
                    eprintln!("screenshot: {e}");
                }
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if self.frame > 1300 {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// Light/dark/high-contrast and language upkeep, once per frame.
    fn keep_look(&mut self, ctx: &egui::Context) {
        crate::backdrop::set_enabled(self.saved.settings.blur_dialogs);
        if self.last_sys_check.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
            self.last_sys_check = Some(Instant::now());
            self.high_contrast = theme::system_high_contrast();
            self.system_dark = system_prefers_dark();
            let rm = theme::system_reduced_motion();
            if rm != self.reduced_motion {
                self.reduced_motion = rm;
                self.look_now = None;
            }
        }
        let dark = match self.saved.settings.theme {
            ThemeMode::System => self.system_dark.unwrap_or_else(|| theme::is_dark(ThemeMode::System, ctx)),
            m => theme::is_dark(m, ctx),
        };
        let look = (dark, self.high_contrast);
        if self.look_now != Some(look) {
            self.pal = theme::palette_with(dark, self.high_contrast);
            theme::apply(ctx, &self.pal, self.reduced_motion);
            // The native title bar follows the app's look.
            ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(if dark { egui::SystemTheme::Dark } else { egui::SystemTheme::Light }));
            self.look_now = Some(look);
        }
        let l = i18n::lang();
        if self.lang_now != Some(l) {
            self.lang_now = Some(l);
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(t("app.window_title").into()));
        }
        self.bridge.set_prefs(l.code(), self.saved.settings.theme.code());
    }

    /// The first time, make sure the window fits the screen it opened on.
    fn fit_to_monitor(&mut self, ctx: &egui::Context) {
        if self.sized_to_monitor || self.screenshot.is_some() || self.place_on_show || self.in_background {
            return;
        }
        let (monitor, inner) = ctx.input(|i| (i.viewport().monitor_size, i.viewport().inner_rect));
        let (Some(m), Some(r)) = (monitor, inner) else { return };
        self.sized_to_monitor = true;
        let max = Vec2::new(m.x * 0.94, m.y * 0.88);
        if r.width() > max.x || r.height() > max.y {
            let size = Vec2::new(r.width().min(max.x), r.height().min(max.y));
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2((m.x - size.x) / 2.0, ((m.y - size.y) / 2.0 - 16.0).max(0.0))));
        }
    }

    /// Keyboard: Insert / Ctrl+N add, Delete removes, ↑/↓ move the selection,
    /// Enter opens or resumes, Ctrl+F searches.
    fn keyboard(&mut self, ctx: &egui::Context) {
        let no_dialog = self.add.is_none()
            && self.options.is_none()
            && self.scheduler.is_none()
            && self.confirm_delete.is_none()
            && !self.about
            && !self.help
            && !self.browser_help;
        if !no_dialog {
            return;
        }
        let typing = ctx.wants_keyboard_input();
        let (ins, del, ctrl_n, ctrl_f, up, down, enter) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::Insert),
                i.key_pressed(egui::Key::Delete),
                i.modifiers.command && i.key_pressed(egui::Key::N),
                i.modifiers.command && i.key_pressed(egui::Key::F),
                i.key_pressed(egui::Key::ArrowUp),
                i.key_pressed(egui::Key::ArrowDown),
                i.key_pressed(egui::Key::Enter),
            )
        });
        if ins || ctrl_n {
            self.open_add();
        }
        if ctrl_f {
            self.focus_search = true;
        }
        if typing {
            return;
        }
        // Only when nothing else has keyboard focus, so Tab navigation and
        // focused buttons keep their own keys.
        let focused = ctx.memory(|m| m.focused().is_some());
        if del {
            if let Some(id) = self.selected {
                self.confirm_delete = Some((vec![id], false));
            }
        }
        if (up || down) && !focused {
            let rows = self.visible();
            if !rows.is_empty() {
                let ids: Vec<u64> = rows.iter().map(|&i| self.saved.downloads[i].id).collect();
                let pos = self.selected.and_then(|s| ids.iter().position(|x| *x == s));
                let next = match (pos, up) {
                    (None, _) => 0,
                    (Some(p), true) => p.saturating_sub(1),
                    (Some(p), false) => (p + 1).min(ids.len() - 1),
                };
                self.selected = Some(ids[next]);
                self.scroll_to_selected = true;
            }
        }
        if enter && !focused {
            if let Some(id) = self.selected {
                match self.find(id).map(|d| d.status.clone()) {
                    Some(Status::Complete) => self.do_action(ctx, id, "open"),
                    Some(s) if !s.is_active() => self.start(id),
                    _ => {}
                }
            }
        }
    }
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        // The window's first paint already has the theme's colour (no white flash).
        self.pal.bg.to_normalized_gamma_f32()
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.check_desktop(ctx, frame);
        self.run_updater(ctx);
        self.auto_helpers();
        self.keep_look(ctx);
        self.art.poll(ctx);
        self.fit_to_monitor(ctx);
        self.preview_add();
        self.sync_jobs();
        self.run_wipe(ctx);
        self.publish_status();
        self.check_clipboard();
        self.check_browser(ctx);
        self.run_scheduler();
        self.run_queue();
        self.keyboard(ctx);

        // (A screenshot of a floating window draws it in place of the main one.)
        let floating_shot = self.screenshot.is_some()
            && (self.quick.is_some() || self.viewer.is_some() || std::env::var("DESCARGADOR_PREVIEW_DIALOG").as_deref() == Ok("activity"));
        if !floating_shot {
            self.main_window(ctx);
        }

        self.add_window(ctx);
        self.options_window(ctx);
        self.scheduler_window(ctx);
        self.delete_window(ctx);
        self.wipe_window(ctx);
        self.about_window(ctx);
        self.help_window(ctx);
        self.browser_window(ctx);
        if self.add.is_none() && !self.in_background {
            self.clipboard_offer(ctx);
        }
        self.show_toasts(ctx);
        self.quick_window(ctx);
        self.update_window(ctx);
        self.activity_window(ctx);
        self.viewer_window(ctx);

        let closing = ctx.input(|i| i.viewport().close_requested());
        if closing && !self.quitting && self.tray.is_some() && self.saved.settings.run_in_background && self.screenshot.is_none() {
            // Closing the window keeps the app in the background, so the
            // browser's links still arrive. (Quit is on the tray icon.)
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.go_background(ctx);
            if !self.saved.settings.background_hint_shown {
                self.saved.settings.background_hint_shown = true;
                self.dirty = true;
                desktop::notify(t("bg.hint_title"), t("bg.hint_body"));
            }
        } else if closing {
            desktop::remove_tray();
            for job in self.jobs.values() {
                job.stop.store(true, Ordering::Relaxed);
            }
            for d in self.saved.downloads.iter_mut() {
                if d.status.is_active() {
                    d.status = Status::Paused;
                }
            }
            self.save_now();
        } else if (self.dirty && self.last_save.elapsed() > Duration::from_secs(2))
            || (!self.jobs.is_empty() && self.last_save.elapsed() > Duration::from_secs(10))
        {
            self.save_now();
        }

        self.handle_screenshot(ctx);
        if !self.jobs.is_empty() || !self.toasts.is_empty() || self.queue_running {
            ctx.request_repaint_after(Duration::from_millis(250));
        } else {
            // Also picks up theme/contrast changes in Windows.
            ctx.request_repaint_after(Duration::from_secs(2));
        }
    }
}

// ---------------------------------------------------------------- helpers

fn valid_time(t: &str) -> bool {
    chrono::NaiveTime::parse_from_str(t.trim(), "%H:%M").is_ok()
}

fn fix_time(t: &str) -> String {
    chrono::NaiveTime::parse_from_str(t.trim(), "%H:%M")
        .map(|t| t.format("%H:%M").to_string())
        .unwrap_or_else(|_| t.trim().to_string())
}

fn connections_combo(ui: &mut egui::Ui, id: &str, value: &mut u32) {
    egui::ComboBox::from_id_salt(id)
        .selected_text(value.to_string())
        .width(ui.available_width().min(220.0))
        .show_ui(ui, |ui| {
            for c in CONNECTION_CHOICES {
                let label = if c == DEFAULT_CONNECTIONS { tf!("settings.connections_default", n = c) } else { c.to_string() };
                ui.selectable_value(value, c, label);
            }
        });
}

/// One word (or short phrase) for a download's state, with its colour tone and icon.
fn status_badge(d: &Download) -> (Tone, &'static str, &'static str) {
    match &d.status {
        Status::Queued => (Tone::Neutral, "list", t("status.queued")),
        Status::Connecting => (Tone::Info, "refresh", t("status.connecting")),
        Status::Downloading => (Tone::Info, "arrow-down", t("status.downloading")),
        Status::Paused => (Tone::Warning, "pause-outline", t("status.paused")),
        Status::Complete => (Tone::Success, "check-circle", t("status.completed")),
        Status::Error(_) => (Tone::Danger, "alert-triangle", t("status.error")),
    }
}

fn open_path(path: &std::path::Path, select: bool) {
    #[cfg(target_os = "windows")]
    {
        let mut cmd = std::process::Command::new("explorer");
        if select {
            cmd.arg(format!("/select,{}", path.display()));
        } else {
            cmd.arg(path);
        }
        let _ = cmd.spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let mut cmd = std::process::Command::new("open");
        if select {
            cmd.arg("-R");
        }
        let _ = cmd.arg(path).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let target = if select { path.parent().unwrap_or(path) } else { path };
        let _ = std::process::Command::new("xdg-open").arg(target).spawn();
    }
}

/// Example rows shown only in the preview picture when the list is empty (never saved).
fn demo_rows(s: &Settings) -> Vec<Download> {
    let mk = |id: u64, name: &str, size: u64, got: u64, status: Status, q: bool| {
        let cat = Category::for_file(name);
        let segs = if got > 0 && got < size {
            let n = 8u64;
            let step = size / n;
            (0..n)
                .map(|i| {
                    let start = i * step;
                    let end = if i == n - 1 { size } else { start + step };
                    Segment { start, pos: start + (got / n).min(end - start), end }
                })
                .collect()
        } else {
            Vec::new()
        };
        Download {
            id,
            url: format!("https://example.com/files/{name}"),
            file_name: name.into(),
            name_fixed: false,
            save_dir: s.dir_for(cat),
            auto_dir: true,
            category: cat,
            size: Some(size),
            downloaded: got,
            status,
            resumable: Some(true),
            segments: segs,
            connections: 8,
            in_queue: q,
            added: "04/12/2026 09:15".into(),
            last_try: "04/12/2026 09:16".into(),
            description: String::new(),
            referer: String::new(),
            yt_format: None,
        }
    };
    vec![
        mk(1, "project-final.zip", 734_003_200, 412_000_000, Status::Paused, false),
        mk(2, "user-manual.pdf", 5_242_880, 5_242_880, Status::Complete, false),
        mk(3, "podcast-episode-12.mp3", 48_234_496, 48_234_496, Status::Complete, false),
        mk(4, "editor-setup.exe", 98_566_144, 0, Status::Queued, true),
        mk(5, "holiday-video.mp4", 1_610_612_736, 0, Status::Queued, true),
    ]
}
