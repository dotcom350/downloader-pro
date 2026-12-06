//! The floating activity window (downloads in progress, then a "finished"
//! notice with buttons to open the file or its folder), the progress the
//! browser extension reads, deleting everything the app saved, and starting
//! the uninstaller.

use super::*;
use crate::theme::{button_sized, icon_button, icon_image, radius, semibold};
use eframe::egui::{pos2, vec2, Layout};

/// Width of the activity window, in points.
const WIDTH: f32 = 380.0;
/// Downloads in progress listed before "and N more".
const MAX_RUNNING: usize = 4;
/// Finished notices listed at once (the newest).
const MAX_ENDED: usize = 3;
/// How long a download that ended stays in what the extension sees.
const ENDED_KEPT: Duration = Duration::from_secs(30 * 60);

#[derive(Default)]
pub(super) struct Activity {
    /// Downloads that ended and are waiting to be seen: (id, when, finished well).
    ended: Vec<(u64, Instant, bool)>,
    /// When each download ended during this run (for the extension).
    ended_at: HashMap<u64, Instant>,
    /// Closed with its x: stays closed until another download starts or ends.
    closed: bool,
    height: f32,
    last_publish: Option<Instant>,
    last_json: String,
}

impl Activity {
    /// A download started: the window may show again.
    pub(super) fn started(&mut self) {
        self.closed = false;
    }
    /// A download ended; `notice`: show it in the window.
    pub(super) fn ended(&mut self, id: u64, ok: bool, notice: bool) {
        self.ended_at.insert(id, Instant::now());
        if notice {
            self.ended.retain(|e| e.0 != id);
            self.ended.push((id, Instant::now(), ok));
            self.closed = false;
        }
    }
}

/// "Delete all data": asking, then waiting for the downloads to stop.
#[derive(Default)]
pub(super) struct Wipe {
    pub(super) confirm: bool,
    due: Option<(Instant, Vec<Arc<Job>>)>,
    /// Everything was deleted: nothing is written again until something changes.
    pub(super) done: bool,
}

impl Wipe {
    /// `asked`: the question is showing (screenshots of the dialog).
    pub(super) fn asked(asked: bool) -> Wipe {
        Wipe { confirm: asked, ..Wipe::default() }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum RowKind {
    Running,
    Done,
    Failed,
}

struct Row {
    id: u64,
    name: String,
    category: Category,
    kind: RowKind,
    frac: Option<f32>,
    /// Shown at the right of the name (the percentage).
    right: String,
    line: String,
}

enum Act {
    Close,
    OpenApp,
    Open(u64),
    Folder(u64),
}

impl App {
    /// The floating window: progress while downloading (when the main window
    /// isn't in front), then the "finished" notice. Both can be turned off.
    pub(super) fn activity_window(&mut self, ctx: &egui::Context) {
        let preview = self.screenshot.is_some() && std::env::var("DESCARGADOR_PREVIEW_DIALOG").as_deref() == Ok("activity");
        if self.screenshot.is_some() && !preview {
            return;
        }
        let s = self.saved.settings.clone();
        let in_front = !self.in_background && ctx.input(|i| i.viewport().focused.unwrap_or(false) && !i.viewport().minimized.unwrap_or(false));
        if in_front && !preview {
            // Seen in the main window (its own notices say the same).
            self.activity.ended.clear();
            return;
        }
        self.activity.ended.retain(|e| self.saved.downloads.iter().any(|d| d.id == e.0));
        let running: Vec<u64> = if s.progress_popup || preview {
            self.saved.downloads.iter().filter(|d| self.jobs.contains_key(&d.id) || (preview && d.status.is_active())).map(|d| d.id).collect()
        } else {
            Vec::new()
        };
        if preview && self.activity.ended.is_empty() {
            if let Some(d) = self.saved.downloads.iter().find(|d| d.status == Status::Complete) {
                self.activity.ended.push((d.id, Instant::now(), true));
            }
        }
        // Finished notices go once their time is up (and nothing is downloading).
        if s.popup_close_secs > 0 && running.is_empty() && !preview {
            let keep = Duration::from_secs(u64::from(s.popup_close_secs));
            if self.activity.ended.iter().all(|e| e.1.elapsed() >= keep) {
                self.activity.ended.clear();
            }
        }
        let busy_elsewhere = self.quick.is_some() || (self.update_prompt && self.in_background);
        if self.activity.closed || busy_elsewhere || (running.is_empty() && self.activity.ended.is_empty()) {
            return;
        }

        let mut rows = Vec::new();
        for &(id, _, ok) in self.activity.ended.iter().rev().take(MAX_ENDED) {
            let Some(d) = self.find(id) else { continue };
            let line = match (&d.status, ok) {
                (Status::Error(e), _) => tf!("activity.failed_line", error = render(e)),
                (_, false) => t("status.paused").to_string(),
                _ => match d.size.filter(|s| *s > 0) {
                    Some(size) => tf!("activity.done_line", size = fmt_size(size)),
                    None => t("activity.done").to_string(),
                },
            };
            let kind = if ok { RowKind::Done } else { RowKind::Failed };
            rows.push(Row { id, name: d.file_name.clone(), category: d.category, kind, frac: Some(1.0), right: String::new(), line });
        }
        for &id in running.iter().take(MAX_RUNNING) {
            let Some(d) = self.find(id) else { continue };
            let rate = self.rate_of(id);
            let mut parts = Vec::new();
            match &d.status {
                Status::Connecting => parts.push(t("status.connecting").to_string()),
                Status::Queued => parts.push(t("status.queued").to_string()),
                _ => {
                    match (d.progress(), d.size) {
                        (Some(_), Some(size)) => {
                            parts.push(tf!("activity.of", done = fmt_size(d.downloaded), total = fmt_size(size)));
                            if rate > 0.0 {
                                parts.push(fmt_rate(rate));
                                let left = size.saturating_sub(d.downloaded) as f64 / rate;
                                parts.push(tf!("activity.left", time = fmt_left(left as u64)));
                            }
                        }
                        _ => {
                            parts.push(fmt_size(d.downloaded));
                            if rate > 0.0 {
                                parts.push(fmt_rate(rate));
                            }
                        }
                    }
                }
            }
            let right = d.progress().map(|f| i18n::fmt_percent(f as f64, 0)).unwrap_or_default();
            rows.push(Row { id, name: d.file_name.clone(), category: d.category, kind: RowKind::Running, frac: d.progress(), right, line: parts.join(" · ") });
        }
        let more = running.len().saturating_sub(MAX_RUNNING);
        let ended_ok = self.activity.ended.iter().filter(|e| e.2).count();
        let title = if !running.is_empty() {
            tn("activity.downloading", running.len() as u64)
        } else if ended_ok > 0 {
            tn("activity.finished", ended_ok as u64)
        } else {
            t("activity.failed_title").to_string()
        };

        let p = self.pal;
        let mut act = None;
        let mut measured = self.activity.height;
        let draw = |ui: &mut egui::Ui, act: &mut Option<Act>, measured: &mut f32| {
            let top = ui.min_rect().top();
            ui.horizontal(|ui| {
                let (icon, color) = if running.is_empty() { ("check-circle", p.success) } else { ("download2", p.accent_text) };
                ui.add(icon_image(icon, 18.0, color));
                ui.label(RichText::new(&title).font(semibold(15.0)).color(p.text));
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(ui, &p, "x", t("activity.close"), 28.0, false, true).clicked() {
                        *act = Some(Act::Close);
                    }
                    if icon_button(ui, &p, "list", t("activity.open_app"), 28.0, false, true).clicked() {
                        *act = Some(Act::OpenApp);
                    }
                });
            });
            for row in &rows {
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    views::file_tile(ui, row.category, 34.0);
                    ui.vertical(|ui| {
                        let w = ui.available_width();
                        ui.set_max_width(w);
                        ui.horizontal(|ui| {
                            let pct_w = if row.right.is_empty() { 0.0 } else { 48.0 };
                            ui.allocate_ui(vec2(w - pct_w, 20.0), |ui| {
                                ui.add(egui::Label::new(RichText::new(&row.name).font(semibold(14.0)).color(p.text)).truncate());
                            });
                            if !row.right.is_empty() {
                                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.label(RichText::new(&row.right).font(semibold(14.0)).color(p.accent_text));
                                });
                            }
                        });
                        let color = match row.kind {
                            RowKind::Done => p.success,
                            RowKind::Failed => p.danger,
                            RowKind::Running => p.muted,
                        };
                        ui.add(egui::Label::new(RichText::new(&row.line).small().color(color)).truncate());
                    });
                });
                match row.kind {
                    RowKind::Running => {
                        ui.add_space(6.0);
                        views::slim_bar(ui, &p, row.frac.unwrap_or(0.0), p.accent, 6.0);
                    }
                    RowKind::Done => {
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if button_sized(ui, &p, ButtonKind::Primary, Some("play"), t("activity.open"), true, 34.0, radius::CONTROL).clicked() {
                                *act = Some(Act::Open(row.id));
                            }
                            if button_sized(ui, &p, ButtonKind::Secondary, Some("folder-open"), t("activity.show_folder"), true, 34.0, radius::CONTROL).clicked() {
                                *act = Some(Act::Folder(row.id));
                            }
                        });
                    }
                    RowKind::Failed => {}
                }
            }
            if more > 0 {
                ui.add_space(8.0);
                ui.label(RichText::new(tn("activity.more", more as u64)).small().color(p.muted));
            }
            *measured = (ui.min_rect().bottom() - top + 2.0 * 14.0).ceil();
        };
        let frame = egui::Frame::new().fill(p.surface).stroke(Stroke::new(1.0_f32, p.border)).inner_margin(egui::Margin::same(14));
        if preview {
            // Screenshots: the same contents, drawn in the main window.
            egui::CentralPanel::default().frame(egui::Frame::new().fill(p.bg).inner_margin(egui::Margin::same(12))).show(ctx, |ui| {
                frame.show(ui, |ui| draw(ui, &mut act, &mut measured));
            });
        } else {
            let size = vec2(WIDTH, self.activity.height.max(80.0));
            let ppp = ctx.input(|i| i.viewport().native_pixels_per_point).unwrap_or(1.0).max(0.5);
            let mut builder = egui::ViewportBuilder::default()
                .with_title(t("activity.title"))
                .with_inner_size(size)
                .with_decorations(false)
                .with_resizable(false)
                .with_taskbar(false)
                .with_active(false)
                .with_window_level(egui::WindowLevel::AlwaysOnTop);
            if let Some((l, tp, r, b)) = desktop::work_area() {
                let (l, tp, r, b) = (l / ppp, tp / ppp, r / ppp, b / ppp);
                let m = 16.0;
                builder = builder.with_position(match s.popup_corner {
                    Corner::BottomRight => pos2(r - size.x - m, b - size.y - m),
                    Corner::BottomLeft => pos2(l + m, b - size.y - m),
                    Corner::TopRight => pos2(r - size.x - m, tp + m),
                    Corner::TopLeft => pos2(l + m, tp + m),
                });
            }
            ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("activity"), builder, |ctx, _| {
                if ctx.input(|i| i.viewport().close_requested()) {
                    act = Some(Act::Close);
                }
                egui::CentralPanel::default().frame(frame).show(ctx, |ui| draw(ui, &mut act, &mut measured));
            });
        }
        if (measured - self.activity.height).abs() > 1.0 {
            self.activity.height = measured.clamp(80.0, 640.0);
            ctx.request_repaint();
        }
        // The countdown of the finished notice.
        ctx.request_repaint_after(Duration::from_millis(500));
        match act {
            None => {}
            Some(Act::Close) => {
                self.activity.closed = true;
                self.activity.ended.clear();
            }
            Some(Act::OpenApp) => {
                self.activity.ended.clear();
                self.show_main(ctx);
            }
            Some(Act::Open(id)) => {
                self.activity.ended.retain(|e| e.0 != id);
                self.do_action(ctx, id, "open");
            }
            Some(Act::Folder(id)) => {
                self.activity.ended.retain(|e| e.0 != id);
                self.do_action(ctx, id, "folder");
            }
        }
    }

    /// What the extension shows: the downloads in progress or waiting in the
    /// running queue, and those that ended in the last half hour.
    pub(super) fn publish_status(&mut self) {
        if self.screenshot.is_some() || self.activity.last_publish.is_some_and(|t| t.elapsed() < Duration::from_millis(600)) {
            return;
        }
        self.activity.last_publish = Some(Instant::now());
        self.activity.ended_at.retain(|_, t| t.elapsed() < ENDED_KEPT);
        let mut list = Vec::new();
        for d in &self.saved.downloads {
            let running = self.jobs.contains_key(&d.id);
            let waiting = self.queue_running && d.in_queue && d.status == Status::Queued;
            if !(running || waiting || self.activity.ended_at.contains_key(&d.id)) {
                continue;
            }
            let state = match &d.status {
                Status::Queued => "queued",
                Status::Connecting => "connecting",
                Status::Downloading => "downloading",
                Status::Paused => "paused",
                Status::Complete => "complete",
                Status::Error(_) => "error",
            };
            list.push(serde_json::json!({
                "id": d.id,
                "name": d.file_name,
                "url": d.url,
                "page": d.referer,
                "state": state,
                "progress": d.progress(),
                "done": d.downloaded,
                "total": d.size,
                "speed": if running { self.rate_of(d.id).round() as u64 } else { 0 },
            }));
        }
        let json = serde_json::json!({ "downloads": list }).to_string();
        if json != self.activity.last_json {
            self.bridge.set_status(json.clone());
            self.activity.last_json = json;
        }
    }

    pub(super) fn wipe_window(&mut self, ctx: &egui::Context) {
        if !self.wipe.confirm {
            return;
        }
        let p = self.pal;
        let mut open = true;
        let mut go = false;
        let mut cancel = false;
        theme::dialog(ctx, &p, "wipe_dialog", 520.0, &mut open, |ui| {
            theme::dialog_title(ui, &p, t("wipe.title"), None);
            ui.label(t("wipe.body"));
            ui.add_space(8.0);
            for key in ["wipe.item_list", "wipe.item_settings", "wipe.item_components", "wipe.item_parts", "wipe.item_updates"] {
                ui.horizontal(|ui| {
                    ui.add(icon_image("trash", 15.0, p.danger));
                    ui.label(t(key));
                });
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.add(icon_image("check-circle", 15.0, p.success));
                ui.label(RichText::new(t("wipe.kept")).color(p.muted));
            });
            if !self.jobs.is_empty() {
                ui.add_space(8.0);
                ui.label(RichText::new(t("wipe.stops_downloads")).color(p.warning));
            }
            ui.add_space(18.0);
            ui.horizontal(|ui| {
                if button(ui, &p, ButtonKind::Danger, Some("trash"), t("wipe.confirm"), true).clicked() {
                    go = true;
                }
                if button(ui, &p, ButtonKind::Secondary, None, t("common.cancel"), true).clicked() {
                    cancel = true;
                }
            });
        });
        if go {
            self.wipe.confirm = false;
            let jobs: Vec<Arc<Job>> = self.jobs.drain().map(|(_, j)| j).collect();
            for j in &jobs {
                j.stop.store(true, Ordering::Relaxed);
            }
            self.queue_running = false;
            self.options = None;
            self.wipe.due = Some((Instant::now(), jobs));
            ctx.request_repaint();
        } else if !open || cancel {
            self.wipe.confirm = false;
        }
    }

    /// Once the downloads have stopped: deletes the unfinished parts and the
    /// app's data folder, then starts over with empty settings and list.
    pub(super) fn run_wipe(&mut self, ctx: &egui::Context) {
        let Some((since, jobs)) = &self.wipe.due else { return };
        let stopped = jobs.iter().all(|j| j.finished.load(Ordering::Acquire));
        if !stopped && since.elapsed() < Duration::from_secs(8) {
            ctx.request_repaint_after(Duration::from_millis(200));
            return;
        }
        self.wipe.due = None;
        let failed = delete_everything(&self.saved.downloads, &data_dir());

        // Start over, as on the first run.
        self.saved = Saved::default();
        self.selected = None;
        self.speeds.clear();
        self.conns.clear();
        self.incoming.clear();
        self.quick = None;
        self.add = None;
        self.confirm_delete = None;
        self.scheduler = None;
        self.clip_offer = None;
        self.activity = Activity::default();
        self.helper = None;
        self.helpers_checked = true;
        *self.update.lock().unwrap() = update::State::Idle;
        self.update_prompt = false;
        self.limiter.set(false, self.saved.settings.limit_kbps);
        i18n::set_lang(i18n::detect_system());
        self.bridge.set_prefs(i18n::lang().code(), self.saved.settings.theme.code());
        self.wipe.done = true;
        self.dirty = false;
        if failed.is_empty() {
            self.toast(t("wipe.done"), Tone::Success);
        } else {
            self.toast(tf!("wipe.partly", list = failed.join(", ")), Tone::Danger);
        }
    }

    /// The uninstaller of this installation, if there is one.
    pub(super) fn uninstaller() -> Option<PathBuf> {
        desktop::installed_dir().map(|d| d.join("uninstall.exe")).filter(|p| p.is_file())
    }

    /// Opens the uninstaller (it asks first, and closes the app itself).
    pub(super) fn start_uninstall(&mut self) {
        let Some(exe) = Self::uninstaller() else { return };
        if let Err(e) = std::process::Command::new(exe).arg("--uninstall").spawn() {
            self.toast(tf!("data.uninstall_failed", error = e), Tone::Danger);
        }
    }
}

/// Deletes the parts of the unfinished downloads and the whole data folder
/// (list, settings, YouTube components and their cache, downloaded updates).
/// Finished files are never touched. Returns what couldn't be deleted.
fn delete_everything(downloads: &[Download], data: &std::path::Path) -> Vec<String> {
    let mut failed = Vec::new();
    for f in downloads.iter().flat_map(|d| d.leftovers()) {
        if std::fs::remove_file(&f).is_err() && f.exists() {
            failed.push(f.display().to_string());
        }
    }
    // A component that was just running may hold its file for a moment.
    for _ in 0..10 {
        if !data.exists() || std::fs::remove_dir_all(data).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    if data.exists() {
        failed.push(data.display().to_string());
    }
    failed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deleting_everything_keeps_finished_files_only() {
        let base = std::env::temp_dir().join(format!("dp-wipe-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (data, files) = (base.join("data"), base.join("files"));
        std::fs::create_dir_all(data.join("ayudantes").join("cache")).unwrap();
        std::fs::create_dir_all(data.join("updates")).unwrap();
        std::fs::create_dir_all(&files).unwrap();
        for f in [data.join("datos.json"), data.join("ayudantes").join("yt-dlp.exe"), data.join("updates").join("setup.exe")] {
            std::fs::write(f, b"x").unwrap();
        }
        for f in ["done.zip", "half.zip.part"] {
            std::fs::write(files.join(f), b"x").unwrap();
        }
        let mk = |name: &str, status: Status| Download {
            id: 1, url: String::new(), file_name: name.into(), name_fixed: false,
            save_dir: files.display().to_string(), auto_dir: false, category: Category::General,
            size: None, downloaded: 0, status, resumable: None, segments: vec![], connections: 8,
            in_queue: false, added: String::new(), last_try: String::new(), description: String::new(),
            referer: String::new(), yt_format: None,
        };
        let list = [mk("done.zip", Status::Complete), mk("half.zip", Status::Paused)];
        assert!(delete_everything(&list, &data).is_empty());
        assert!(!data.exists());
        assert!(!files.join("half.zip.part").exists());
        assert!(files.join("done.zip").exists());
        let _ = std::fs::remove_dir_all(&base);
    }
}
