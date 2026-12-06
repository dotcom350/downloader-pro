//! The setup and uninstall windows.

use crate::ops::{self, Existing, Options, Outcome, Places, Progress};
use crate::sys;
use crate::text::{fmt_size, t, tf, Lang};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, FontFamily, FontId, Layout, Rect, RichText, Sense, Stroke, TextureHandle, Vec2,
};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone, Copy)]
struct Pal {
    dark: bool,
    bg: Color32,
    surface: Color32,
    border: Color32,
    hover: Color32,
    text: Color32,
    muted: Color32,
    accent: Color32,
    accent_soft: Color32,
    accent_text: Color32,
    success: Color32,
    danger: Color32,
    danger_bg: Color32,
    track: Color32,
}

fn pal(dark: bool) -> Pal {
    let hex = |v: u32| Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8);
    if dark {
        Pal {
            dark,
            bg: hex(0x09090D),
            surface: hex(0x17171F),
            border: hex(0x32323E),
            hover: hex(0x262631),
            text: hex(0xF5F5FA),
            muted: hex(0xACADBD),
            accent: hex(0x253BFF),
            accent_soft: hex(0x292655),
            accent_text: hex(0x9AA6FF),
            success: hex(0x34D67A),
            danger: hex(0xFF7F7F),
            danger_bg: hex(0x4A171C),
            track: hex(0x272732),
        }
    } else {
        Pal {
            dark,
            bg: hex(0xF3F4FA),
            surface: Color32::WHITE,
            border: hex(0xE2E4ED),
            hover: hex(0xEDEFF7),
            text: hex(0x111218),
            muted: hex(0x5F6374),
            accent: hex(0x253BFF),
            accent_soft: hex(0xE0E3FF),
            accent_text: hex(0x1B2FE0),
            success: hex(0x1F9D57),
            danger: hex(0xB42323),
            danger_bg: hex(0xFFE2E2),
            track: hex(0xE9EBF3),
        }
    }
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert("inter".into(), Arc::new(egui::FontData::from_static(include_bytes!("../../assets/fonts/Inter-Regular.ttf"))));
    fonts.font_data.insert("inter-semibold".into(), Arc::new(egui::FontData::from_static(include_bytes!("../../assets/fonts/Inter-SemiBold.ttf"))));
    fonts.families.get_mut(&FontFamily::Proportional).unwrap().insert(0, "inter".into());
    let mut semi = vec!["inter-semibold".to_string()];
    semi.extend(fonts.families[&FontFamily::Proportional].iter().cloned());
    fonts.families.insert(FontFamily::Name("semibold".into()), semi);
    ctx.set_fonts(fonts);
}

fn regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

fn icon(name: &str) -> egui::ImageSource<'static> {
    match name {
        "check-circle" => egui::include_image!("../../assets/icons/check-circle.svg"),
        "alert-triangle" => egui::include_image!("../../assets/icons/alert-triangle.svg"),
        "folder-outline" => egui::include_image!("../../assets/icons/folder-outline.svg"),
        "globe" => egui::include_image!("../../assets/icons/globe.svg"),
        "language" => egui::include_image!("../../assets/icons/language.svg"),
        "info-circle" => egui::include_image!("../../assets/icons/info-circle.svg"),
        _ => egui::include_image!("../../assets/icons/x.svg"),
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page {
    Language,
    Welcome,
    Options,
    Working,
    Done,
    Failed,
    Cancelled,
    UninstallConfirm,
    UninstallWorking,
    UninstallDone,
    UninstallFailed,
}

pub struct Setup {
    lang: Lang,
    page: Page,
    places: Places,
    existing: Existing,
    opts: Options,
    dir_text: String,
    progress: Option<Arc<Progress>>,
    outcome: Option<Outcome>,
    p: Pal,
    logo: Option<TextureHandle>,
    remove_data: bool,
    uninstall_dir: PathBuf,
    looks_dark: Option<bool>,
    /// The app was started (or left closed) after the install: only once.
    app_started: bool,
}

impl Setup {
    fn start_app_once(&mut self) {
        if !self.app_started {
            self.app_started = true;
            let was = self.progress.as_ref().is_some_and(|p| p.app_was_running.load(std::sync::atomic::Ordering::Relaxed));
            ops::start_app(&self.opts, was);
        }
    }

    pub fn new_install(cc: &eframe::CreationContext<'_>, places: Places, existing: Existing, lang: Lang, dir: PathBuf) -> Setup {
        Self::common(cc, places, existing, lang, dir, Page::Language)
    }

    pub fn new_uninstall(cc: &eframe::CreationContext<'_>, places: Places, existing: Existing, lang: Lang, dir: PathBuf) -> Setup {
        Self::common(cc, places, existing, lang, dir, Page::UninstallConfirm)
    }

    fn common(cc: &eframe::CreationContext<'_>, places: Places, existing: Existing, lang: Lang, dir: PathBuf, page: Page) -> Setup {
        install_fonts(&cc.egui_ctx);
        egui_extras::install_image_loaders(&cc.egui_ctx);
        let logo = image::load_from_memory(include_bytes!("../../assets/brand/logo-128.png")).ok().map(|img| {
            let rgba = img.to_rgba8();
            let ci = egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw());
            cc.egui_ctx.load_texture("logo", ci, egui::TextureOptions::LINEAR)
        });
        let dark = sys::system_dark();
        Setup {
            lang,
            page,
            places,
            existing,
            opts: Options { lang, dir: dir.clone(), desktop: true, start_menu: true, launch: true, browser: true, autostart: true },
            dir_text: dir.display().to_string(),
            progress: None,
            outcome: None,
            p: pal(dark),
            logo,
            // Uninstalling deletes everything unless the box is cleared.
            remove_data: page == Page::UninstallConfirm,
            uninstall_dir: dir,
            looks_dark: None,
            app_started: false,
        }
    }

    fn tx(&self, key: &str) -> &'static str {
        t(self.lang, key)
    }

    fn apply_look(&mut self, ctx: &egui::Context) {
        let dark = self.p.dark;
        if self.looks_dark == Some(dark) {
            return;
        }
        self.looks_dark = Some(dark);
        let p = self.p;
        let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        v.panel_fill = p.bg;
        v.window_fill = p.surface;
        v.extreme_bg_color = p.surface;
        v.selection.bg_fill = p.accent;
        v.selection.stroke = Stroke::new(2.0_f32, Color32::WHITE);
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.corner_radius = CornerRadius::same(10);
        }
        v.widgets.inactive.bg_fill = p.surface;
        v.widgets.inactive.weak_bg_fill = p.surface;
        v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.border);
        v.widgets.inactive.fg_stroke = Stroke::new(1.5_f32, p.text);
        v.widgets.hovered.bg_fill = p.hover;
        v.widgets.hovered.weak_bg_fill = p.hover;
        v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.accent);
        v.widgets.active.bg_fill = p.accent;
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
        ctx.set_visuals(v);
        ctx.style_mut(|s| {
            s.spacing.item_spacing = vec2(10.0, 10.0);
            s.spacing.button_padding = vec2(14.0, 8.0);
            s.spacing.interact_size.y = 34.0;
            s.spacing.icon_width = 20.0;
            s.spacing.icon_spacing = 10.0;
            s.text_styles.insert(egui::TextStyle::Body, regular(15.0));
            s.text_styles.insert(egui::TextStyle::Button, regular(15.0));
            s.text_styles.insert(egui::TextStyle::Small, regular(13.0));
        });
        ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(if dark { egui::SystemTheme::Dark } else { egui::SystemTheme::Light }));
    }

    fn is_uninstall(&self) -> bool {
        matches!(self.page, Page::UninstallConfirm | Page::UninstallWorking | Page::UninstallDone | Page::UninstallFailed)
    }

    fn busy(&self) -> bool {
        matches!(self.page, Page::Working | Page::UninstallWorking)
    }
}

impl eframe::App for Setup {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        egui::Rgba::from(self.p.bg).to_array()
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.apply_look(ctx);
        let title = if self.is_uninstall() { self.tx("window.uninstall") } else { self.tx("window.setup") };
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.into()));

        // Closing during the work: cancel (and roll back) first.
        // Closing the window on the last page counts as Finish.
        if ctx.input(|i| i.viewport().close_requested()) && self.page == Page::Done {
            self.start_app_once();
        }
        if ctx.input(|i| i.viewport().close_requested()) && self.busy() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if let Some(p) = &self.progress {
                p.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            }
        }
        // Work finished?
        if let Some(p) = &self.progress {
            let finished = p.outcome.lock().unwrap().clone();
            if let Some(o) = finished {
                self.page = match (&o, self.page) {
                    (Outcome::Done { .. }, Page::Working) => Page::Done,
                    (Outcome::Failed { .. }, Page::Working) => Page::Failed,
                    (Outcome::Cancelled, Page::Working) => Page::Cancelled,
                    (Outcome::Done { .. }, Page::UninstallWorking) => Page::UninstallDone,
                    (Outcome::Failed { .. }, Page::UninstallWorking) => Page::UninstallFailed,
                    (_, page) => page,
                };
                self.outcome = Some(o);
                self.progress = None;
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(50));
            }
        }

        let p = self.p;
        egui::SidePanel::left("brand")
            .exact_width(250.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new())
            .show(ctx, |ui| self.brand_panel(ui));
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(p.bg).inner_margin(egui::Margin { left: 40, right: 40, top: 36, bottom: 28 }))
            .show(ctx, |ui| {
                let full = ui.available_rect_before_wrap();
                let footer_h = 44.0;
                let body = Rect::from_min_max(full.min, pos2(full.right(), full.bottom() - footer_h - 16.0));
                let footer = Rect::from_min_max(pos2(full.left(), full.bottom() - footer_h), full.max);
                let mut body_ui = ui.new_child(egui::UiBuilder::new().max_rect(body).layout(Layout::top_down(Align::Min)));
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut body_ui, |ui| self.page_body(ui));
                let mut foot_ui = ui.new_child(egui::UiBuilder::new().max_rect(footer).layout(Layout::right_to_left(Align::Center)));
                self.footer(&mut foot_ui);
            });
    }
}

impl Setup {
    fn brand_panel(&mut self, ui: &mut egui::Ui) {
        let r = ui.max_rect();
        // Brand gradient: electric blue to deep blue with a violet glow.
        let mut mesh = egui::Mesh::default();
        let top = Color32::from_rgb(0x25, 0x3B, 0xFF);
        let bottom = Color32::from_rgb(0x14, 0x20, 0xD8);
        mesh.colored_vertex(r.left_top(), top);
        mesh.colored_vertex(r.right_top(), Color32::from_rgb(0x2C, 0x6B, 0xFF));
        mesh.colored_vertex(r.right_bottom(), Color32::from_rgb(0x5A, 0x2D, 0xE0));
        mesh.colored_vertex(r.left_bottom(), bottom);
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        ui.painter().add(mesh);
        let logo_r = Rect::from_min_size(r.min + vec2(30.0, 36.0), Vec2::splat(56.0));
        if let Some(tex) = &self.logo {
            ui.painter().image(tex.id(), logo_r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        ui.painter().text(pos2(logo_r.left(), logo_r.bottom() + 22.0), Align2::LEFT_TOP, "Downloader Pro", semibold(22.0), Color32::WHITE);
        let sub = if self.is_uninstall() { self.tx("window.uninstall") } else { self.tx("window.setup") };
        ui.painter().text(pos2(logo_r.left(), logo_r.bottom() + 52.0), Align2::LEFT_TOP, sub, regular(14.0), Color32::from_white_alpha(210));
        if self.is_uninstall() {
            return;
        }
        let steps = [
            ("step.language", Page::Language),
            ("step.welcome", Page::Welcome),
            ("step.options", Page::Options),
            ("step.install", Page::Working),
            ("step.done", Page::Done),
        ];
        let current = match self.page {
            Page::Language => 0,
            Page::Welcome => 1,
            Page::Options => 2,
            Page::Working => 3,
            _ => 4,
        };
        let mut y = logo_r.bottom() + 110.0;
        for (i, (key, _)) in steps.iter().enumerate() {
            let c = pos2(logo_r.left() + 11.0, y + 11.0);
            let (fill, stroke) = if i < current {
                (Color32::WHITE, Color32::WHITE)
            } else if i == current {
                (Color32::from_white_alpha(60), Color32::WHITE)
            } else {
                (Color32::TRANSPARENT, Color32::from_white_alpha(120))
            };
            ui.painter().circle(c, 11.0, fill, Stroke::new(1.5_f32, stroke));
            if i < current {
                let blue = Stroke::new(2.0_f32, Color32::from_rgb(0x25, 0x3B, 0xFF));
                ui.painter().line_segment([c + vec2(-4.5, 0.5), c + vec2(-1.2, 3.8)], blue);
                ui.painter().line_segment([c + vec2(-1.2, 3.8), c + vec2(5.0, -3.5)], blue);
            } else {
                ui.painter().text(c, Align2::CENTER_CENTER, (i + 1).to_string(), semibold(12.0), Color32::WHITE);
            }
            let col = if i <= current { Color32::WHITE } else { Color32::from_white_alpha(170) };
            let font = if i == current { semibold(15.0) } else { regular(15.0) };
            ui.painter().text(pos2(c.x + 22.0, c.y), Align2::LEFT_CENTER, self.tx(key), font, col);
            y += 42.0;
        }
        ui.painter().text(pos2(logo_r.left(), r.bottom() - 30.0), Align2::LEFT_CENTER, format!("v{}", ops::VERSION), regular(12.5), Color32::from_white_alpha(170));
    }

    fn title(&self, ui: &mut egui::Ui, text: &str) {
        ui.label(RichText::new(text).font(semibold(26.0)).color(self.p.text));
        ui.add_space(4.0);
    }

    fn body(&self, ui: &mut egui::Ui, text: &str) {
        ui.add(egui::Label::new(RichText::new(text).color(self.p.muted)).wrap());
    }

    fn note(&self, ui: &mut egui::Ui, icon_name: &str, text: &str, color: Color32, bg: Color32) {
        egui::Frame::new().fill(bg).corner_radius(12).inner_margin(egui::Margin::symmetric(14, 10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.add(egui::Image::new(icon(icon_name)).fit_to_exact_size(Vec2::splat(18.0)).tint(color));
                ui.add(egui::Label::new(RichText::new(text).color(color)).wrap());
            });
        });
    }

    fn page_body(&mut self, ui: &mut egui::Ui) {
        let p = self.p;
        match self.page {
            Page::Language => {
                self.title(ui, self.tx("lang.title"));
                self.body(ui, self.tx("lang.body"));
                ui.add_space(18.0);
                for (lang, name, sub) in [(Lang::En, "English", "English (United States)"), (Lang::Es, "Español", "Español (España, Latinoamérica)")] {
                    if self.lang_card(ui, lang, name, sub) {
                        self.lang = lang;
                        self.opts.lang = lang;
                    }
                    ui.add_space(4.0);
                }
                if self.existing.app_language.is_some() {
                    ui.add_space(8.0);
                    self.note(ui, "info-circle", self.tx("lang.kept"), p.accent_text, p.accent_soft);
                }
            }
            Page::Welcome => {
                self.title(ui, self.tx("welcome.title"));
                ui.label(RichText::new(tf(self.lang, "welcome.version", &[("v", ops::VERSION)])).color(p.accent_text));
                ui.add_space(8.0);
                self.body(ui, self.tx("welcome.body"));
                ui.add_space(14.0);
                if let Some(old) = self.existing.version.clone().filter(|_| self.existing.dir.is_some()) {
                    let text = if old == ops::VERSION {
                        self.tx("welcome.same").to_string()
                    } else {
                        tf(self.lang, "welcome.upgrade", &[("old", &old), ("new", ops::VERSION)])
                    };
                    self.note(ui, "info-circle", &text, p.accent_text, p.accent_soft);
                    ui.add_space(8.0);
                }
                self.note(ui, "check-circle", self.tx("welcome.per_user"), p.muted, p.surface);
                ui.add_space(8.0);
                self.note(ui, "alert-triangle", self.tx("welcome.unsigned"), p.muted, p.surface);
            }
            Page::Options => {
                self.title(ui, self.tx("options.title"));
                ui.add_space(10.0);
                ui.label(RichText::new(self.tx("options.folder")).font(semibold(14.0)));
                ui.horizontal(|ui| {
                    // The button is as wide as its label (icon, gap, text, padding); the field takes the rest.
                    let browse = self.tx("options.browse");
                    let text_w = ui.fonts(|f| f.layout_no_wrap(browse.into(), egui::TextStyle::Button.resolve(ui.style()), p.text).size().x);
                    let button_w = (text_w + 16.0 + 6.0 + 2.0 * ui.spacing().button_padding.x + 4.0).max(110.0);
                    let w = ui.available_width() - button_w - ui.spacing().item_spacing.x;
                    ui.add_sized([w, 36.0], egui::TextEdit::singleline(&mut self.dir_text).margin(vec2(10.0, 9.0)));
                    if ui.add_sized([button_w, 36.0], egui::Button::image_and_text(egui::Image::new(icon("folder-outline")).fit_to_exact_size(Vec2::splat(16.0)).tint(p.text), browse)).clicked() {
                        if let Some(dir) = sys::pick_folder(&PathBuf::from(&self.dir_text)) {
                            // Picking a parent folder installs into a "Downloader Pro" folder inside it.
                            let dir = if dir.file_name().map(|n| n.eq_ignore_ascii_case("Downloader Pro")).unwrap_or(false) { dir } else { dir.join("Downloader Pro") };
                            self.dir_text = dir.display().to_string();
                        }
                    }
                });
                // The program plus the uninstaller (a copy of this setup program).
                let me = std::env::current_exe().ok().and_then(|m| std::fs::metadata(m).ok()).map(|m| m.len()).unwrap_or(0);
                let size = fmt_size(self.lang, ops::PAYLOAD.len() as u64 + me);
                ui.label(RichText::new(tf(self.lang, "options.space", &[("size", &size)])).small().color(p.muted));
                if !ops::valid_dir(&PathBuf::from(self.dir_text.trim())) {
                    ui.colored_label(p.danger, self.tx("options.bad_folder"));
                }
                ui.add_space(14.0);
                { let label = self.tx("options.start_menu"); check(ui, &mut self.opts.start_menu, label); }
                { let label = self.tx("options.desktop"); check(ui, &mut self.opts.desktop, label); }
                { let label = self.tx("options.autostart"); check(ui, &mut self.opts.autostart, label); }
                ui.indent("autostart_hint", |ui| {
                    ui.add(egui::Label::new(RichText::new(self.tx("options.autostart_hint")).small().color(p.muted)).wrap());
                });
                { let label = self.tx("options.launch"); check(ui, &mut self.opts.launch, label); }
                { let label = self.tx("options.browser"); check(ui, &mut self.opts.browser, label); }
                ui.indent("browser_hint", |ui| {
                    ui.add(egui::Label::new(RichText::new(self.tx("options.browser_hint")).small().color(p.muted)).wrap());
                });
            }
            Page::Working | Page::UninstallWorking => {
                let key = if self.page == Page::Working { "progress.title" } else { "progress.title_uninstall" };
                self.title(ui, self.tx(key));
                ui.add_space(18.0);
                let (step, frac) = match &self.progress {
                    Some(pr) => (*pr.step.lock().unwrap(), *pr.fraction.lock().unwrap()),
                    None => ("progress.check", 0.0),
                };
                ui.label(RichText::new(self.tx(step)).color(p.muted));
                ui.add_space(6.0);
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 10.0), Sense::hover());
                ui.painter().rect_filled(r, 5, p.track);
                let mut f = r;
                f.set_width((r.width() * frac).max(10.0));
                ui.painter().rect_filled(f, 5, p.accent);
                let pct = format!("{}%", (frac * 100.0).round() as u32);
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ProgressIndicator, true, &pct));
                ui.add_space(6.0);
                ui.label(RichText::new(pct).font(semibold(14.0)));
            }
            Page::Done => {
                self.status_icon(ui, "check-circle", p.success);
                self.title(ui, self.tx("done.title"));
                self.body(ui, self.tx("done.body"));
                if let Some(Outcome::Done { extension_dir: Some(dir) }) = self.outcome.clone() {
                    ui.add_space(16.0);
                    egui::Frame::new().fill(p.surface).stroke(Stroke::new(1.0_f32, p.border)).corner_radius(14).inner_margin(16).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_top(|ui| {
                            ui.add(egui::Image::new(icon("globe")).fit_to_exact_size(Vec2::splat(20.0)).tint(p.accent_text));
                            ui.vertical(|ui| {
                                ui.add(egui::Label::new(self.tx("done.browser")).wrap());
                                ui.add_space(6.0);
                                ui.label(RichText::new(dir.display().to_string()).monospace().small().color(p.muted));
                                ui.add_space(6.0);
                                if ui.button(self.tx("done.open_extension")).clicked() {
                                    let _ = std::process::Command::new("explorer").arg(&dir).spawn();
                                }
                            });
                        });
                    });
                }
                ui.add_space(14.0);
                { let label = self.tx("options.launch"); check(ui, &mut self.opts.launch, label); }
            }
            Page::Failed | Page::UninstallFailed => {
                self.status_icon(ui, "alert-triangle", p.danger);
                let key = if self.page == Page::Failed { "failed.title" } else { "uninstall.failed" };
                self.title(ui, self.tx(key));
                if let Some(Outcome::Failed { message, rolled_back }) = self.outcome.clone() {
                    if rolled_back {
                        self.body(ui, self.tx("failed.rolled_back"));
                    }
                    ui.add_space(12.0);
                    ui.label(RichText::new(self.tx("failed.details")).font(semibold(14.0)));
                    self.note(ui, "alert-triangle", &message, p.danger, p.danger_bg);
                }
            }
            Page::Cancelled => {
                self.status_icon(ui, "info-circle", p.muted);
                self.title(ui, self.tx("cancelled.title"));
                self.body(ui, self.tx("failed.rolled_back"));
            }
            Page::UninstallConfirm => {
                self.title(ui, self.tx("uninstall.title"));
                self.body(ui, self.tx("uninstall.body"));
                ui.add_space(10.0);
                ui.label(RichText::new(self.uninstall_dir.display().to_string()).monospace().small().color(p.muted));
                ui.add_space(14.0);
                { let label = self.tx("uninstall.keep_data"); check(ui, &mut self.remove_data, label); }
                ui.add_space(4.0);
                ui.label(RichText::new(self.tx("uninstall.kept_files")).small().color(p.muted));
                // (Screenshots show a made-up folder, so they skip this note.)
                if !self.uninstall_dir.join(ops::APP_EXE).exists() && std::env::var_os("DESCARGADOR_SETUP_PREVIEW").is_none() {
                    ui.add_space(10.0);
                    self.note(ui, "info-circle", self.tx("uninstall.not_found"), p.muted, p.surface);
                }
            }
            Page::UninstallDone => {
                self.status_icon(ui, "check-circle", p.success);
                self.title(ui, self.tx("uninstall.done"));
                self.body(ui, self.tx("uninstall.done_body"));
            }
        }
    }

    fn status_icon(&self, ui: &mut egui::Ui, name: &str, color: Color32) {
        ui.add(egui::Image::new(icon(name)).fit_to_exact_size(Vec2::splat(40.0)).tint(color));
        ui.add_space(8.0);
    }

    fn lang_card(&self, ui: &mut egui::Ui, lang: Lang, name: &str, sub: &str) -> bool {
        let p = self.p;
        let selected = self.lang == lang;
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 66.0), Sense::click());
        let fill = if selected { p.accent_soft } else if resp.hovered() { p.hover } else { p.surface };
        let stroke = if selected { Stroke::new(2.0_f32, p.accent) } else { Stroke::new(1.0_f32, p.border) };
        ui.painter().rect(r, 16, fill, stroke, egui::StrokeKind::Inside);
        let ic = Rect::from_center_size(pos2(r.left() + 32.0, r.center().y), Vec2::splat(22.0));
        egui::Image::new(icon("language")).tint(if selected { p.accent_text } else { p.muted }).paint_at(ui, ic);
        ui.painter().text(pos2(r.left() + 58.0, r.center().y - 10.0), Align2::LEFT_CENTER, name, semibold(16.0), p.text);
        ui.painter().text(pos2(r.left() + 58.0, r.center().y + 11.0), Align2::LEFT_CENTER, sub, regular(13.0), p.muted);
        // Radio mark.
        let c = pos2(r.right() - 30.0, r.center().y);
        ui.painter().circle_stroke(c, 10.0, Stroke::new(1.5_f32, if selected { p.accent } else { p.border }));
        if selected {
            ui.painter().circle_filled(c, 5.5, p.accent);
        }
        if resp.has_focus() {
            ui.painter().rect_stroke(r.expand(2.0), 18, Stroke::new(2.0_f32, p.accent), egui::StrokeKind::Outside);
        }
        let n = name.to_string();
        resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, selected, &n));
        resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    }

    fn primary(&self, ui: &mut egui::Ui, label: &str, enabled: bool) -> bool {
        let p = self.p;
        let b = egui::Button::new(RichText::new(label).font(semibold(15.0)).color(Color32::WHITE))
            .fill(p.accent)
            .corner_radius(12)
            .min_size(vec2(120.0, 42.0));
        ui.add_enabled(enabled, b).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    }

    fn secondary(&self, ui: &mut egui::Ui, label: &str, enabled: bool) -> bool {
        let p = self.p;
        let b = egui::Button::new(RichText::new(label).font(regular(15.0)).color(p.text))
            .fill(p.surface)
            .stroke(Stroke::new(1.0_f32, p.border))
            .corner_radius(12)
            .min_size(vec2(110.0, 42.0));
        ui.add_enabled(enabled, b).clicked()
    }

    fn footer(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        match self.page {
            Page::Language => {
                if self.primary(ui, self.tx("common.continue"), true) {
                    self.page = Page::Welcome;
                }
                if self.secondary(ui, self.tx("common.cancel"), true) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            Page::Welcome => {
                if self.primary(ui, self.tx("common.next"), true) {
                    self.page = Page::Options;
                }
                if self.secondary(ui, self.tx("common.back"), true) {
                    self.page = Page::Language;
                }
            }
            Page::Options => {
                let dir = PathBuf::from(self.dir_text.trim());
                let ok = ops::valid_dir(&dir);
                let label = if self.existing.dir.is_some() { self.tx("options.update") } else { self.tx("options.install") };
                if self.primary(ui, label, ok) {
                    self.opts.dir = dir;
                    self.opts.lang = self.lang;
                    let (opts, places) = (self.opts.clone(), self.places.clone());
                    self.progress = Some(ops::start(move |p| {
                        ops::install(&opts, &places, p);
                    }));
                    self.page = Page::Working;
                }
                if self.secondary(ui, self.tx("common.back"), true) {
                    self.page = Page::Welcome;
                }
            }
            Page::Working | Page::UninstallWorking => {
                let cancelling = self.progress.as_ref().map(|p| p.cancel.load(std::sync::atomic::Ordering::Relaxed)).unwrap_or(true);
                if self.page == Page::Working && self.secondary(ui, self.tx("common.cancel"), !cancelling) {
                    if let Some(p) = &self.progress {
                        p.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                }
            }
            Page::Done => {
                if self.primary(ui, self.tx("done.finish"), true) {
                    self.start_app_once();
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            Page::Failed => {
                if self.primary(ui, self.tx("common.retry"), true) {
                    self.page = Page::Options;
                }
                if self.secondary(ui, self.tx("common.close"), true) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            Page::Cancelled | Page::UninstallDone | Page::UninstallFailed => {
                if self.page == Page::UninstallFailed && self.secondary(ui, self.tx("common.retry"), true) {
                    self.page = Page::UninstallConfirm;
                }
                if self.primary(ui, self.tx("common.close"), true) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            Page::UninstallConfirm => {
                if self.primary(ui, self.tx("uninstall.confirm"), true) {
                    let (dir, places, lang, remove) = (self.uninstall_dir.clone(), self.places.clone(), self.lang, self.remove_data);
                    self.progress = Some(ops::start(move |p| {
                        ops::uninstall(&dir, remove, &places, lang, p);
                    }));
                    self.page = Page::UninstallWorking;
                }
                if self.secondary(ui, self.tx("common.cancel"), true) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
    }
}

/// Preview aid for screenshots: open on a given page.
pub fn preview_page(s: &mut Setup, page: &str) {
    s.page = match page {
        "welcome" => Page::Welcome,
        "options" => Page::Options,
        "done" => {
            s.outcome = Some(Outcome::Done { extension_dir: Some(PathBuf::from(r"C:\Users\you\AppData\Roaming\Downloader Pro\Extension")) });
            Page::Done
        }
        "failed" => {
            s.outcome = Some(Outcome::Failed { message: t(s.lang, "error.running").into(), rolled_back: true });
            Page::Failed
        }
        "working" => {
            let pr = Arc::new(Progress::default());
            *pr.step.lock().unwrap() = "progress.copy";
            *pr.fraction.lock().unwrap() = 0.46;
            s.progress = Some(pr);
            Page::Working
        }
        _ => s.page,
    };
}

pub fn set_dark(s: &mut Setup, dark: bool) {
    s.p = pal(dark);
    s.looks_dark = None;
}

/// A checkbox with a square-ish box: the buttons' large corner radius would
/// otherwise turn it into a circle that reads like a radio button.
fn check(ui: &mut egui::Ui, value: &mut bool, label: &str) -> egui::Response {
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        for s in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.noninteractive, &mut w.open] {
            s.corner_radius = CornerRadius::same(5);
        }
        ui.checkbox(value, label)
    })
    .inner
}
