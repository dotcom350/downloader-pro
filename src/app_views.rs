//! The main window: sidebar, header, hero and statistics, filters, the
//! download list, the selected download's details and the status bar.
//!
//! Layout is computed from the window size (no fixed positions for the whole
//! window): the sidebar becomes an icon rail on narrow windows, padding and
//! type scale down progressively, and the hero and statistics reflow.

use super::*;
use crate::theme::{
    anim, focus_ring, icon_button, icon_image, medium, mix, paint_icon, pill, radius, regular, semibold,
};
use eframe::egui::{pos2, vec2, Align, CornerRadius, FontId, Layout, Rect, Response, Sense, UiBuilder, WidgetInfo, WidgetType};

/// Sizes for the current window.
#[derive(Clone, Copy)]
pub(super) struct Metrics {
    /// Type and component scale, 0.78–1.0 (1.0 at about 1536 × 960).
    k: f32,
    rail: bool,
    sidebar_w: f32,
    pad_x: f32,
    pad_y: f32,
    gap: f32,
    /// Hero and statistics stack instead of sitting side by side.
    narrow: bool,
    /// Little height: smaller hero.
    short: bool,
    /// Little height: denser sidebar and a compact details card.
    dense: bool,
    /// Very little height: slim hero and compact statistics.
    tiny: bool,
}

fn metrics(size: Vec2) -> Metrics {
    let (w, h) = (size.x, size.y);
    let rail = w < 1060.0;
    let sidebar_w = if rail { 84.0 } else if w < 1380.0 { 280.0 } else { 308.0 };
    let cw = w - sidebar_w;
    let kw = ((cw - 560.0) / (1228.0 - 560.0)).clamp(0.0, 1.0);
    let kh = ((h - 600.0) / (940.0 - 600.0)).clamp(0.0, 1.0);
    let k = 0.78 + 0.22 * kw.min(kh);
    Metrics {
        k,
        rail,
        sidebar_w,
        pad_x: (16.0 + 14.0 * kw).round(),
        pad_y: (14.0 + 10.0 * kh).round(),
        gap: (14.0 + 6.0 * kw.min(kh)).round(),
        narrow: cw < 880.0,
        short: h < 900.0,
        dense: h < 860.0,
        tiny: h < 720.0,
    }
}

impl App {
    pub(super) fn main_window(&mut self, ctx: &egui::Context) {
        let m = metrics(ctx.screen_rect().size());
        let p = self.pal;
        egui::SidePanel::left("sidebar")
            .resizable(false)
            .exact_width(m.sidebar_w)
            .show_separator_line(true)
            .frame(egui::Frame::new().fill(p.sidebar).inner_margin(egui::Margin::symmetric(if m.rail { 12 } else { 22 }, 0)))
            .show(ctx, |ui| self.sidebar(ui, &m));
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(p.bg).inner_margin(egui::Margin {
                left: m.pad_x as i8,
                right: m.pad_x as i8,
                top: m.pad_y as i8,
                bottom: m.pad_y as i8,
            }))
            .show(ctx, |ui| self.main_column(ui, &m));
    }

    // ------------------------------------------------------------ sidebar

    fn sidebar(&mut self, ui: &mut egui::Ui, m: &Metrics) {
        let p = self.pal;
        let downloads = &self.saved.downloads;
        let count = |f: &dyn Fn(&Download) -> bool| downloads.iter().filter(|d| f(d)).count();
        let all = count(&|_| true);
        let per_cat: Vec<usize> = Category::ALL.iter().map(|c| count(&|d| d.category == *c)).collect();
        let unf = count(&|d| d.status != Status::Complete);
        let fin = count(&|d| d.status == Status::Complete);
        let qn = count(&|d| d.in_queue);
        let rail = m.rail;
        let full = ui.available_rect_before_wrap();
        let bottom_h = if m.dense { 108.0 } else if rail { 128.0 } else { 120.0 };

        // Brand.
        let top = Rect::from_min_max(full.min, pos2(full.right(), full.bottom() - bottom_h));
        place(ui, UiBuilder::new().max_rect(top), |ui| {
            egui::ScrollArea::vertical().id_salt("nav_scroll").auto_shrink([false, false]).show(ui, |ui| {
                let dense = m.dense;
                let small_brand = dense || m.sidebar_w < 300.0;
                ui.add_space(if rail || dense { 20.0 } else { 30.0 });
                let logo_side = if rail { 48.0 } else if small_brand { 52.0 } else { 60.0 };
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), logo_side), Sense::hover());
                let logo_rect = if rail {
                    Rect::from_center_size(r.center(), Vec2::splat(logo_side))
                } else {
                    Rect::from_min_size(r.min + vec2(4.0, 0.0), Vec2::splat(logo_side))
                };
                match &self.art.logo {
                    Some(tex) => {
                        theme::paint_contain(ui.painter(), tex, logo_rect.expand(4.0), CornerRadius::ZERO, Align2::CENTER_CENTER, Color32::WHITE);
                    }
                    None => theme::paint_brand_gradient(ui.painter(), logo_rect.shrink(3.0), 16),
                }
                if !rail {
                    let x = logo_rect.right() + 14.0;
                    let (big, small) = if small_brand { (21.0, 14.0) } else { (23.0, 15.0) };
                    ui.painter().text(pos2(x, logo_rect.center().y - big * 0.48), Align2::LEFT_CENTER, "Downloader Pro", theme::bold(big), p.text);
                    ui.painter().text(pos2(x, logo_rect.center().y + small * 0.93), Align2::LEFT_CENTER, t("app.tagline"), regular(small), p.muted);
                }
                ui.add_space(if rail || dense { 20.0 } else { 34.0 });
                ui.spacing_mut().item_spacing.y = if dense { 2.0 } else { 4.0 };
                let h = if dense { 44.0 } else if rail { 48.0 } else { 50.0 };
                let mut nav = |ui: &mut egui::Ui, me: Filter, icon: &str, label: &str, n: usize| {
                    let sel = self.filter == me;
                    if nav_item(ui, &p, sel, icon, label, Some(n), rail, h).clicked() {
                        self.filter = me;
                    }
                };
                nav(ui, Filter::All, "tray-download", t("nav.all"), all);
                for (i, c) in Category::ALL.iter().enumerate() {
                    nav(ui, Filter::Cat(*c), c.nav_icon(), c.label(), per_cat[i]);
                }
                ui.add_space(if dense { 6.0 } else { 10.0 });
                divider(ui, &p, if rail { 6.0 } else { 8.0 });
                ui.add_space(if dense { 6.0 } else { 10.0 });
                nav(ui, Filter::Unfinished, "circle-dashed", t("nav.unfinished"), unf);
                nav(ui, Filter::Finished, "check-circle", t("nav.completed"), fin);
                nav(ui, Filter::Queue, "list", t("nav.queue"), qn);
                ui.add_space(12.0);
            });
        });

        // Bottom: browser link and Settings.
        let bottom = Rect::from_min_max(pos2(full.left(), full.bottom() - bottom_h), full.max);
        place(ui, UiBuilder::new().max_rect(bottom), |ui| {
            divider(ui, &p, if rail { 6.0 } else { 8.0 });
            ui.add_space(12.0);
            ui.spacing_mut().item_spacing.y = 4.0;
            let link = self.browser_link();
            let (dot, label, tip) = match link {
                BrowserLink::Connected => (p.success_fill, t("browser.connected"), t("browser.connected_tip")),
                BrowserLink::Disconnected => (p.faint, t("browser.disconnected"), t("browser.disconnected_tip")),
                BrowserLink::Unavailable => (p.danger, t("browser.unavailable"), t("browser.unavailable_tip")),
            };
            let bh = if m.dense { 42.0 } else { 46.0 };
            if browser_item(ui, &p, dot, label, tip, rail, bh).clicked() {
                self.browser_help = true;
            }
            let settings_open = self.options.is_some();
            if nav_item(ui, &p, settings_open, "settings", t("nav.settings"), None, rail, bh).clicked() {
                self.options = Some((self.settings_for_edit(), OptTab::General));
            }
        });
    }

    // ------------------------------------------------------------ main column

    fn main_column(&mut self, ui: &mut egui::Ui, m: &Metrics) {
        let full = ui.available_rect_before_wrap();
        let status_h = (54.0 * m.k).round();
        let status_rect = Rect::from_min_max(pos2(full.left(), full.bottom() - status_h), full.max);
        let content = Rect::from_min_max(full.min, pos2(full.right(), status_rect.top() - m.gap * 0.8));
        place(ui, UiBuilder::new().max_rect(status_rect), |ui| self.status_bar(ui, m));
        place(ui, UiBuilder::new().max_rect(content), |ui| {
            egui::ScrollArea::vertical().id_salt("main_scroll").auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let top = ui.cursor().top();
                self.header(ui, m);
                ui.add_space(m.gap);
                self.hero_row(ui, m);
                ui.add_space(m.gap);
                self.filter_row(ui, m);
                ui.add_space(m.gap * 0.8);
                let used = ui.cursor().top() - top;
                let room = content.height() - used - m.gap - self.details_h;
                let min_table = (52.0 + 62.0 * 2.0) * m.k + 8.0;
                self.table(ui, m, room.max(min_table));
                ui.add_space(m.gap);
                let before = ui.cursor().top();
                self.details(ui, m);
                self.details_h = (ui.cursor().top() - before).max(60.0);
            });
        });
    }

    fn header(&mut self, ui: &mut egui::Ui, m: &Metrics) {
        let p = self.pal;
        let k = m.k;
        let w = ui.available_width();
        let h = (80.0 * k).round();
        let (row, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
        // Right side: search, theme switch, menu.
        let btn = (50.0 * k).round();
        let search_w = (w * 0.32).clamp(200.0, 430.0);
        let right_w = search_w + 2.0 * (btn + 12.0);
        let compact = w - right_w < 300.0;
        let title_rect = Rect::from_min_max(row.min, pos2(if compact { row.right() - 2.0 * (btn + 12.0) } else { row.right() - right_w - 16.0 }, row.bottom()));
        place(ui, UiBuilder::new().max_rect(title_rect).layout(Layout::top_down(Align::Min)), |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.add(egui::Label::new(RichText::new(t("header.title")).font(medium(48.0 * k)).color(p.text)).truncate());
            ui.add(egui::Label::new(RichText::new(t("header.subtitle")).font(regular(21.0 * k)).color(p.muted)).truncate());
        });
        let mut x = row.right();
        let cy = row.top() + 8.0 * k + btn / 2.0;
        // Menu.
        x -= btn;
        let menu_rect = Rect::from_center_size(pos2(x + btn / 2.0, cy), Vec2::splat(btn));
        let menu_resp = place(ui, UiBuilder::new().max_rect(menu_rect), |ui| icon_button(ui, &p, "menu", t("menu.tooltip"), btn, true, true)).inner;
        let menu_id = ui.make_persistent_id("app_menu");
        if menu_resp.clicked() {
            ui.memory_mut(|mem| mem.toggle_popup(menu_id));
        }
        let mut menu_action = None;
        egui::popup_below_widget(ui, menu_id, &menu_resp, egui::PopupCloseBehavior::CloseOnClick, |ui| {
            ui.set_min_width(260.0);
            let any_paused = self.saved.downloads.iter().any(|d| matches!(d.status, Status::Paused | Status::Queued | Status::Error(_)));
            let any_complete = self.saved.downloads.iter().any(|d| d.status == Status::Complete);
            for (icon, label, act, enabled) in [
                ("plus", t("menu.add_url"), "add", true),
                ("play-outline", t("menu.resume_all"), "resume_all", any_paused),
                ("pause-outline", t("menu.stop_all"), "stop_all", !self.jobs.is_empty()),
                ("check-read", t("menu.clear_completed"), "clear", any_complete),
                ("folder-outline", t("menu.open_downloads_folder"), "open_dir", true),
                ("", "", "-", true),
                ("alarm-clock", t("menu.scheduler"), "scheduler", true),
                ("settings", t("menu.settings"), "settings", true),
                ("", "", "-", true),
                ("globe", t("menu.browser"), "browser", true),
                ("help-circle", t("menu.help"), "help", true),
                ("info-circle", t("menu.about"), "about", true),
                ("refresh", t("update.check"), "check_updates", true),
                ("", "", "-", true),
                ("code", t("links.repo"), "repo", true),
                ("globe", t("links.website"), "website", true),
                ("heart", t("links.donate"), "donate", true),
                ("", "", "-", true),
                ("x", t("menu.exit"), "exit", true),
            ] {
                if act == "-" {
                    ui.add_space(4.0);
                    divider(ui, &p, 6.0);
                    ui.add_space(4.0);
                } else if menu_item(ui, &p, icon, label, enabled) {
                    menu_action = Some(act);
                }
            }
        });
        // Light / dark.
        x -= btn + 12.0;
        let dark = p.dark;
        let (icon, tip) = if dark { ("sun", t("header.to_light")) } else { ("moon", t("header.to_dark")) };
        let theme_rect = Rect::from_center_size(pos2(x + btn / 2.0, cy), Vec2::splat(btn));
        if place(ui, UiBuilder::new().max_rect(theme_rect), |ui| icon_button(ui, &p, icon, tip, btn, true, true)).inner.clicked() {
            self.set_theme(if dark { ThemeMode::Light } else { ThemeMode::Dark });
        }
        // Search (below the title on narrow windows).
        if !compact {
            x -= search_w + 12.0;
            let r = Rect::from_min_size(pos2(x, cy - btn / 2.0), vec2(search_w, btn));
            place(ui, UiBuilder::new().max_rect(r), |ui| self.search_field(ui, search_w, btn, k));
        }
        if compact {
            ui.add_space(8.0);
            let r = ui.allocate_exact_size(vec2(w, btn), Sense::hover()).0;
            place(ui, UiBuilder::new().max_rect(r), |ui| self.search_field(ui, w, btn, k));
        }
        match menu_action {
            Some("add") => self.open_add(),
            Some("resume_all") => self.resume_all(),
            Some("stop_all") => self.stop_all(),
            Some("clear") => self.clear_completed(),
            Some("open_dir") => {
                let dir = PathBuf::from(&self.saved.settings.download_dir);
                let _ = std::fs::create_dir_all(&dir);
                open_path(&dir, false);
            }
            Some("scheduler") => self.scheduler = Some(self.saved.settings.clone()),
            Some("settings") => self.options = Some((self.settings_for_edit(), OptTab::General)),
            Some("browser") => self.browser_help = true,
            Some("help") => self.help = true,
            Some("about") => self.about = true,
            Some("check_updates") => {
                self.check_updates(ui.ctx());
                self.about = true;
            }
            Some("repo") => crate::update::open_url(crate::update::REPO_URL),
            Some("website") => crate::update::open_url(crate::update::WEBSITE_URL),
            Some("donate") => crate::update::open_url(crate::update::DONATE_URL),
            // Exit really quits (closing the window only sends it to the background).
            Some("exit") => {
                self.quitting = true;
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
            _ => {}
        }
    }

    fn search_field(&mut self, ui: &mut egui::Ui, w: f32, h: f32, k: f32) {
        let p = self.pal;
        let (rect, bg) = ui.allocate_exact_size(vec2(w, h), Sense::click());
        let id = egui::Id::new("search_edit");
        let focused = ui.memory(|mem| mem.has_focus(id));
        let hov = anim(ui, bg.id.with("hov"), bg.hovered());
        let stroke = if focused { Stroke::new(2.0_f32, p.focus) } else { Stroke::new(1.0_f32, mix(p.border, p.faint, hov * 0.5)) };
        ui.painter().rect(rect, (h / 2.0) as u8, p.surface_hi, stroke, egui::StrokeKind::Inside);
        let icon_r = Rect::from_center_size(pos2(rect.left() + 26.0, rect.center().y), Vec2::splat(20.0 * k.max(0.9)));
        paint_icon(ui, "search-normal", icon_r, p.muted);
        let clear_w = if self.search.is_empty() { 0.0 } else { 36.0 };
        let edit_rect = Rect::from_min_max(pos2(icon_r.right() + 10.0, rect.top()), pos2(rect.right() - 16.0 - clear_w, rect.bottom()));
        let resp = place(
            ui, UiBuilder::new().max_rect(edit_rect), |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.search)
                        .id(id)
                        .frame(false)
                        .font(regular(16.5 * k))
                        .hint_text(RichText::new(t("header.search_placeholder")).color(p.faint))
                        .vertical_align(Align::Center)
                        .min_size(vec2(edit_rect.width(), edit_rect.height()))
                        .desired_width(edit_rect.width()),
                )
            })
            .inner;
        if bg.clicked() || self.focus_search {
            resp.request_focus();
            self.focus_search = false;
        }
        if !self.search.is_empty() {
            let cr = Rect::from_center_size(pos2(rect.right() - 30.0, rect.center().y), Vec2::splat(30.0));
            let c = ui.interact(cr, egui::Id::new("search_clear"), Sense::click());
            if c.hovered() {
                ui.painter().circle_filled(cr.center(), 15.0, p.hover);
            }
            paint_icon(ui, "x", Rect::from_center_size(cr.center(), Vec2::splat(16.0)), p.muted);
            c.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, t("header.clear_search")));
            if c.on_hover_text(t("header.clear_search")).clicked() {
                self.search.clear();
            }
        }
    }

    // ------------------------------------------------------------ hero + statistics

    fn hero_row(&mut self, ui: &mut egui::Ui, m: &Metrics) {
        let k = m.k;
        let w = ui.available_width();
        let hero_h = if m.tiny { (124.0 * k).round() } else if m.short { (164.0 * k).round() } else { (200.0 * k).round() };
        let total = self.saved.downloads.len() as u64;
        let done = self.saved.downloads.iter().filter(|d| d.status == Status::Complete).count() as u64;
        if m.narrow {
            let (r, _) = ui.allocate_exact_size(vec2(w, hero_h.min(176.0)), Sense::hover());
            self.hero(ui, r, k);
            ui.add_space(m.gap * 0.8);
            let sh = (104.0 * k).round();
            let (row, _) = ui.allocate_exact_size(vec2(w, sh), Sense::hover());
            let half = (w - m.gap) / 2.0;
            self.stat_card(ui, Rect::from_min_size(row.min, vec2(half, sh)), total, t("stats.total"), true, k, true);
            self.stat_card(ui, Rect::from_min_size(row.min + vec2(half + m.gap, 0.0), vec2(half, sh)), done, t("stats.completed"), false, k, true);
        } else {
            let (row, _) = ui.allocate_exact_size(vec2(w, hero_h), Sense::hover());
            let stat_w = (w * 0.18).clamp(150.0, 236.0);
            let hero_w = w - 2.0 * (stat_w + m.gap * 0.8);
            self.hero(ui, Rect::from_min_size(row.min, vec2(hero_w, hero_h)), k);
            let x1 = row.left() + hero_w + m.gap * 0.8;
            self.stat_card(ui, Rect::from_min_size(pos2(x1, row.top()), vec2(stat_w, hero_h)), total, t("stats.total"), true, k, m.tiny);
            let x2 = x1 + stat_w + m.gap * 0.8;
            self.stat_card(ui, Rect::from_min_size(pos2(x2, row.top()), vec2(stat_w, hero_h)), done, t("stats.completed"), false, k, m.tiny);
        }
    }

    fn hero(&mut self, ui: &mut egui::Ui, rect: Rect, k: f32) {
        let p = self.pal;
        let corner = CornerRadius::same(radius::CARD);
        match &self.art.hero {
            Some(tex) => theme::paint_cover(ui.painter(), tex, rect, corner, Align2::RIGHT_CENTER),
            None => theme::paint_brand_gradient(ui.painter(), rect, radius::CARD),
        }
        if p.dark {
            // A thin bright rim, like the glass edges in the artwork.
            ui.painter().rect_stroke(rect, corner, Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(120, 170, 255, 70)), egui::StrokeKind::Inside);
        }
        let pad = (34.0 * k).round();
        // Text sits on the left part; the arrow artwork keeps the right part.
        let text_w = (rect.width() * 0.66).max(220.0);
        let inner = Rect::from_min_size(rect.min + vec2(pad, 0.0), vec2(text_w - pad, rect.height()));
        // Long translations shrink a little before they are shortened.
        let fit = |ui: &egui::Ui, text: &str, size: f32, font: fn(f32) -> FontId| -> f32 {
            let tw = ui.painter().layout_no_wrap(text.to_string(), font(size), Color32::WHITE).size().x;
            let room = inner.width() - 12.0;
            if tw > room { (size * room / tw).max(size * 0.74) } else { size }
        };
        // A slim hero keeps the title and the button only.
        let slim = rect.height() < 140.0;
        let title_size = fit(ui, t("hero.title"), (42.0 * k).min(rect.height() * if slim { 0.26 } else { 0.22 }), medium);
        let sub_size = fit(ui, t("hero.subtitle"), (19.5 * k).max(14.0), regular);
        let btn_h = (50.0 * k).round().max(40.0);
        let gap = if slim { 12.0 * k } else { 22.0 * k };
        let block_h = title_size * 1.25 + if slim { 0.0 } else { 6.0 + sub_size * 1.3 } + gap + btn_h;
        let top = rect.center().y - block_h / 2.0;
        let block = Rect::from_min_size(pos2(inner.left(), top), vec2(inner.width(), block_h + 4.0));
        let mut add = false;
        place(ui, UiBuilder::new().max_rect(block).layout(Layout::top_down(Align::Min)), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add(egui::Label::new(RichText::new(t("hero.title")).font(medium(title_size)).color(Color32::WHITE)).truncate());
            if !slim {
                ui.add_space(6.0);
                ui.add(egui::Label::new(RichText::new(t("hero.subtitle")).font(regular(sub_size)).color(Color32::from_white_alpha(235))).truncate());
            }
            ui.add_space(gap);
            if theme::button_sized(ui, &p, ButtonKind::OnBrand, Some("plus"), t("hero.cta"), true, btn_h, (btn_h / 2.0) as u8).clicked() {
                add = true;
            }
        });
        if add {
            self.open_add();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn stat_card(&self, ui: &mut egui::Ui, rect: Rect, value: u64, label: &str, blue: bool, k: f32, compact: bool) {
        let p = self.pal;
        let corner = CornerRadius::same(radius::CARD);
        ui.painter().rect(rect, corner, p.surface, Stroke::new(1.0_f32, p.border), egui::StrokeKind::Inside);
        // Glass ribbon in the lower-right corner, clipped by the card's corner.
        // Dark cards use solid glass shapes, tinted deeper; light cards the
        // transparent cut-outs.
        let (tex, dark_tint) = match (blue, p.dark) {
            (true, false) => (&self.art.ribbon_blue, Color32::WHITE),
            (false, false) => (&self.art.ribbon_mint, Color32::WHITE),
            (true, true) => (&self.art.ribbon_blue_solid, Color32::from_rgb(150, 176, 255)),
            (false, true) => (&self.art.ribbon_mint_solid, Color32::from_rgb(112, 214, 172)),
        };
        if let Some(tex) = tex {
            let art = if compact {
                Rect::from_min_max(pos2(rect.left() + rect.width() * 0.45, rect.top() + 1.0), rect.max - vec2(1.0, 1.0))
            } else {
                Rect::from_min_max(pos2(rect.left() + rect.width() * 0.08, rect.top() + rect.height() * 0.34), rect.max - vec2(1.0, 1.0))
            };
            let c = CornerRadius { nw: 0, ne: if compact { radius::CARD - 1 } else { 0 }, sw: 0, se: radius::CARD - 1 };
            let tint = if p.high_contrast { Color32::TRANSPARENT } else { dark_tint };
            theme::paint_contain(ui.painter(), tex, art, c, Align2::RIGHT_BOTTOM, tint);
        }
        let pad = if compact { 18.0 * k } else { 24.0 * k };
        let num_size = if compact { 40.0 * k } else { 58.0 * k };
        let num = i18n::fmt_int(value);
        ui.painter().text(rect.min + vec2(pad, pad - 4.0 * k), Align2::LEFT_TOP, &num, medium(num_size), p.text);
        let ly = rect.top() + pad + num_size * 1.12;
        let galley = ui.painter().layout(label.to_string(), regular(if compact { 15.0 } else { 18.0 } * k.max(0.85)), p.text, rect.width() - 2.0 * pad);
        ui.painter().galley(pos2(rect.left() + pad, ly), galley, p.text);
        // Screen readers get the figure and its meaning together.
        let resp = ui.interact(rect, ui.id().with(("stat", blue)), Sense::hover());
        let txt = format!("{label}: {num}");
        resp.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &txt));
    }

    // ------------------------------------------------------------ filters

    fn filter_row(&mut self, ui: &mut egui::Ui, m: &Metrics) {
        let p = self.pal;
        let k = m.k;
        let h = (46.0 * k).round().max(38.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0 * k;
            for (f, label) in [
                (StatusFilter::All, t("filter.all")),
                (StatusFilter::Active, t("filter.active")),
                (StatusFilter::Completed, t("filter.completed")),
                (StatusFilter::Errors, t("filter.errors")),
            ] {
                if pill(ui, &p, self.status_filter == f, label, h).clicked() {
                    self.status_filter = f;
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                // Extra columns the list can show (Remaining, Speed, Description).
                let resp = icon_button(ui, &p, "columns", t("columns.tooltip"), h, true, true);
                let id = ui.make_persistent_id("columns_menu");
                if resp.clicked() {
                    ui.memory_mut(|mem| mem.toggle_popup(id));
                }
                let mut cols = self.saved.settings.columns;
                egui::popup_below_widget(ui, id, &resp, egui::PopupCloseBehavior::CloseOnClickOutside, |ui| {
                    ui.set_min_width(240.0);
                    ui.label(RichText::new(t("columns.title")).font(semibold(14.0)).color(p.muted));
                    ui.add_space(4.0);
                    for (v, label) in [
                        (&mut cols.remaining, t("col.remaining")),
                        (&mut cols.speed, t("col.speed")),
                        (&mut cols.description, t("col.description")),
                    ] {
                        ui.horizontal(|ui| {
                            theme::switch(ui, &p, v, label);
                            ui.label(label);
                        });
                    }
                });
                if cols != self.saved.settings.columns {
                    self.saved.settings.columns = cols;
                    self.dirty = true;
                }
            });
        });
    }

    // ------------------------------------------------------------ list

    fn column_layout(&self, w: f32, k: f32) -> Vec<(Col, f32, f32)> {
        let c = self.saved.settings.columns;
        let mut fixed: Vec<(Col, f32)> = vec![];
        if w > 560.0 {
            fixed.push((Col::Size, 128.0 * k));
        }
        fixed.push((Col::Status, 206.0 * k));
        if c.remaining {
            fixed.push((Col::Remaining, 116.0 * k));
        }
        if c.speed {
            fixed.push((Col::Speed, 116.0 * k));
        }
        if w > 700.0 {
            fixed.push((Col::LastTry, 178.0 * k));
        }
        if c.description {
            fixed.push((Col::Description, (w * 0.18).clamp(140.0, 260.0)));
        }
        fixed.push((Col::Actions, 92.0 * k));
        let used: f32 = fixed.iter().map(|c| c.1).sum();
        let file_w = (w - used).max(180.0);
        let mut out = vec![(Col::File, 0.0, file_w)];
        let mut x = file_w;
        for (col, cw) in fixed {
            out.push((col, x, cw));
            x += cw;
        }
        out
    }

    fn table(&mut self, ui: &mut egui::Ui, m: &Metrics, max_h: f32) {
        let p = self.pal;
        let k = m.k;
        let w = ui.available_width();
        let rows = self.visible();
        if self.saved.downloads.is_empty() || rows.is_empty() {
            self.empty_card(ui, m, self.saved.downloads.is_empty());
            return;
        }
        let row_h = (62.0 * k).round();
        let head_h = (52.0 * k).round();
        let needed = head_h + rows.len() as f32 * row_h + 8.0;
        let card_h = needed.min(max_h).max(head_h + row_h + 8.0);
        let (card, _) = ui.allocate_exact_size(vec2(w, card_h), Sense::hover());
        ui.painter().rect(card, radius::CARD, p.surface, Stroke::new(1.0_f32, p.border), egui::StrokeKind::Inside);
        let pad_x = (22.0 * k).round();
        let inner_left = card.left() + pad_x;
        let inner_w = card.width() - 2.0 * pad_x;
        let cols = self.column_layout(inner_w, k);
        let tile = (36.0 * k).round();
        // Header.
        for (col, x, cw) in &cols {
            let label = col.title();
            if label.is_empty() {
                continue;
            }
            let (ax, px) = if *col == Col::Actions { (Align2::RIGHT_CENTER, inner_left + x + cw - 6.0) } else { (Align2::LEFT_CENTER, inner_left + x) };
            let px = if *col == Col::File { px + tile + 14.0 } else { px };
            ui.painter().text(pos2(px, card.top() + head_h / 2.0 + 2.0), ax, label, regular(16.0 * k), p.muted);
        }
        ui.painter().hline(inner_left..=(inner_left + inner_w), card.top() + head_h, Stroke::new(1.0_f32, p.divider));

        // Rows (only the visible ones are laid out, so long histories stay fast).
        let body = Rect::from_min_max(pos2(card.left() + 2.0, card.top() + head_h + 1.0), pos2(card.right() - 2.0, card.bottom() - 6.0));
        let mut child = ui.new_child(UiBuilder::new().max_rect(body).layout(Layout::top_down(Align::Min)));
        let mut clicked = None;
        let mut double = None;
        let mut action: Option<(u64, &'static str)> = None;
        let n = rows.len();
        let mut scroll = egui::ScrollArea::vertical().id_salt("rows").auto_shrink([false, false]).max_height(body.height());
        if let Some(sel) = self.selected.filter(|_| self.scroll_to_selected) {
            if let Some(i) = rows.iter().position(|&r| self.saved.downloads[r].id == sel) {
                let top = i as f32 * row_h;
                let view = body.height();
                let cur = self.rows_offset;
                let off = if top < cur { top } else if top + row_h > cur + view { top + row_h - view } else { cur };
                scroll = scroll.vertical_scroll_offset(off);
            }
        }
        let out = scroll.show_rows(&mut child, row_h, n, |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for vi in range {
                let d = &self.saved.downloads[rows[vi]];
                let (resp, act) = self.row(ui, d, &cols, inner_left, row_h, tile, k, vi + 1 == n);
                if resp.clicked() {
                    clicked = Some(d.id);
                }
                if resp.double_clicked() {
                    double = Some(d.id);
                }
                if let Some(a) = act {
                    action = Some((d.id, a));
                }
            }
        });
        self.rows_offset = out.state.offset.y;
        self.scroll_to_selected = false;
        if let Some(id) = clicked {
            self.selected = Some(id);
        }
        if let Some(id) = double {
            self.selected = Some(id);
            match self.find(id).map(|d| d.status.clone()) {
                Some(Status::Complete) => action = Some((id, "open")),
                Some(s) if !s.is_active() => action = Some((id, "start")),
                _ => {}
            }
        }
        if let Some((id, what)) = action {
            self.selected = Some(id);
            self.do_action(ui.ctx(), id, what);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn row(
        &self,
        ui: &mut egui::Ui,
        d: &Download,
        cols: &[(Col, f32, f32)],
        left: f32,
        row_h: f32,
        tile: f32,
        k: f32,
        last: bool,
    ) -> (Response, Option<&'static str>) {
        let p = self.pal;
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
        let selected = self.selected == Some(d.id);
        let hov = anim(ui, resp.id.with("hov"), resp.hovered());
        let sel = anim(ui, resp.id.with("sel"), selected);
        let hl = rect.shrink2(vec2(8.0, 3.0));
        let sel_bg = if p.dark { mix(p.surface, p.accent_soft, 0.75) } else { mix(p.surface, p.accent_soft, 0.55) };
        let bg = mix(mix(Color32::TRANSPARENT, p.hover, hov * 0.7), sel_bg, sel);
        if bg.a() > 0 {
            ui.painter().rect_filled(hl, 14, bg);
        }
        if selected && p.high_contrast {
            ui.painter().rect_stroke(hl, 14, Stroke::new(2.0_f32, p.focus), egui::StrokeKind::Inside);
        }
        if !last && !selected {
            let w_total: f32 = cols.last().map(|c| c.1 + c.2).unwrap_or(0.0);
            ui.painter().hline(left..=(left + w_total), rect.bottom() - 0.5, Stroke::new(1.0_f32, p.divider));
        }
        if resp.has_focus() {
            ui.painter().rect_stroke(hl, 14, Stroke::new(2.0_f32, p.focus), egui::StrokeKind::Inside);
        }
        let cy = rect.center().y;
        let rate = self.rate_of(d.id);
        let mut act = None;
        let (tone, _, status_word) = status_badge(d);
        for (col, x, cw) in cols {
            let x0 = left + x;
            match col {
                Col::File => {
                    let tr = Rect::from_min_size(pos2(x0, cy - tile / 2.0), Vec2::splat(tile));
                    paint_file_tile(ui, d.category, tr);
                    let tx = tr.right() + 14.0;
                    let queue_w = if d.in_queue { 24.0 } else { 0.0 };
                    let maxw = (cw - (tx - x0) - 16.0 - queue_w).max(20.0);
                    let g = elided(ui, &d.file_name, regular(17.0 * k), p.text, maxw);
                    let gw = g.size().x;
                    ui.painter().galley(pos2(tx, cy - g.size().y / 2.0), g, p.text);
                    if d.in_queue {
                        paint_icon(ui, "list", Rect::from_center_size(pos2(tx + gw + 14.0, cy), Vec2::splat(16.0)), p.accent_text);
                    }
                }
                Col::Size => {
                    let s = d.size.map(fmt_size).unwrap_or_else(|| "—".into());
                    ui.painter().text(pos2(x0, cy), Align2::LEFT_CENTER, s, regular(16.5 * k), p.text);
                }
                Col::Status => {
                    let mut label = status_word.to_string();
                    let frac = d.progress().filter(|_| matches!(d.status, Status::Downloading | Status::Paused) && d.downloaded > 0);
                    if let Some(f) = frac {
                        label = format!("{label} · {}", i18n::fmt_percent(f as f64, 0));
                    }
                    let br = paint_badge(ui, &p, tone, &label, pos2(x0, cy - if frac.is_some() { 5.0 } else { 0.0 }), k, cw - 8.0);
                    if let Some(f) = frac {
                        let bar = Rect::from_min_size(pos2(x0 + 2.0, br.bottom() + 5.0), vec2(br.width() - 4.0, 3.0));
                        let col = if d.status == Status::Downloading { p.accent } else { p.warning };
                        paint_slim(ui, &p, bar, f, col);
                    }
                }
                Col::Remaining => {
                    let s = match (d.size, d.status.is_active() && rate > 1.0) {
                        (Some(s), true) => fmt_left((s.saturating_sub(d.downloaded) as f64 / rate) as u64),
                        _ => "—".into(),
                    };
                    ui.painter().text(pos2(x0, cy), Align2::LEFT_CENTER, s, regular(16.0 * k), p.muted);
                }
                Col::Speed => {
                    let s = if d.status.is_active() && rate > 0.0 { fmt_rate(rate) } else { "—".into() };
                    ui.painter().text(pos2(x0, cy), Align2::LEFT_CENTER, s, regular(16.0 * k), if d.status.is_active() { p.accent_text } else { p.muted });
                }
                Col::LastTry => {
                    let stamp = if d.last_try.is_empty() { &d.added } else { &d.last_try };
                    ui.painter().text(pos2(x0, cy), Align2::LEFT_CENTER, i18n::fmt_stamp(stamp), regular(16.5 * k), p.text);
                    // The full date when the pointer rests on the cell.
                    let cell = Rect::from_x_y_ranges(x0..=(x0 + cw), rect.y_range());
                    let (over, rest) = ui.ctx().input(|i| {
                        (i.pointer.hover_pos().is_some_and(|q| cell.contains(q)), i.pointer.time_since_last_movement())
                    });
                    if over && resp.hovered() {
                        if rest > 0.5 {
                            egui::show_tooltip_at_pointer(ui.ctx(), ui.layer_id(), resp.id.with("stamp"), |ui| {
                                ui.label(i18n::fmt_stamp_long(stamp));
                            });
                        } else {
                            ui.ctx().request_repaint_after(std::time::Duration::from_millis(520));
                        }
                    }
                }
                Col::Description => {
                    let desc = if d.description.is_empty() {
                        match &d.status {
                            Status::Error(e) => render(e),
                            _ => String::new(),
                        }
                    } else {
                        d.description.clone()
                    };
                    let g = elided(ui, &desc, regular(15.0 * k), p.muted, cw - 12.0);
                    ui.painter().galley(pos2(x0, cy - g.size().y / 2.0), g, p.muted);
                }
                Col::Actions => {
                    let side = (38.0 * k).round();
                    let right = x0 + cw;
                    let more_r = Rect::from_center_size(pos2(right - side / 2.0, cy), Vec2::splat(side));
                    let more = row_icon_button(ui, &p, more_r, egui::Id::new(("more", d.id)), "more-horizontal", t("row.more"));
                    let menu_id = egui::Id::new(("row_menu", d.id));
                    if more.clicked() {
                        ui.memory_mut(|mem| mem.toggle_popup(menu_id));
                    }
                    egui::popup_below_widget(ui, menu_id, &more, egui::PopupCloseBehavior::CloseOnClick, |ui| {
                        ui.set_min_width(240.0);
                        if let Some(a) = self.row_menu(ui, d) {
                            act = Some(a);
                        }
                    });
                    let primary = match &d.status {
                        s if s.is_active() => Some(("pause-outline", t("action.pause"), "stop")),
                        Status::Paused | Status::Queued => Some(("play-outline", t("action.resume"), "start")),
                        Status::Error(_) => Some(("retry", t("action.retry"), "start")),
                        _ => None,
                    };
                    if let Some((icon, tip, what)) = primary {
                        let r = Rect::from_center_size(pos2(right - side * 1.5 - 6.0, cy), Vec2::splat(side));
                        if row_icon_button(ui, &p, r, egui::Id::new(("primary", d.id)), icon, tip).clicked() {
                            act = Some(what);
                        }
                    }
                }
            }
        }
        // Right click: the full menu, as before.
        resp.context_menu(|ui| {
            ui.set_min_width(240.0);
            if let Some(a) = self.row_menu(ui, d) {
                act = Some(a);
            }
        });
        let name = format!("{}, {}", d.file_name, status_word);
        resp.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, &name));
        let tip = if let Status::Error(e) = &d.status { format!("{}\n{}\n{}", d.file_name, d.url, render(e)) } else { format!("{}\n{}", d.file_name, d.url) };
        let resp = resp.on_hover_text(tip);
        (resp, act)
    }

    /// The row's menu (right click or "⋯"); the same items as before.
    fn row_menu(&self, ui: &mut egui::Ui, d: &Download) -> Option<&'static str> {
        let p = self.pal;
        let complete = d.status == Status::Complete;
        let running = d.status.is_active();
        let mut act = None;
        if complete && menu_item(ui, &p, "folder-open", t("action.open"), d.final_path().exists()) {
            act = Some("open");
        }
        if menu_item(ui, &p, "folder-outline", t("action.open_folder"), true) {
            act = Some("folder");
        }
        divider(ui, &p, 6.0);
        if !complete && !running && menu_item(ui, &p, "play-outline", t("action.resume"), true) {
            act = Some("start");
        }
        if running && menu_item(ui, &p, "pause-outline", t("action.pause"), true) {
            act = Some("stop");
        }
        if menu_item(ui, &p, "refresh", t("action.redownload"), true) {
            act = Some("again");
        }
        if !complete && menu_item(ui, &p, "list", if d.in_queue { t("action.remove_from_queue") } else { t("action.add_to_queue") }, true) {
            act = Some("queue");
        }
        if menu_item(ui, &p, "copy", t("action.copy_address"), true) {
            act = Some("copy");
        }
        divider(ui, &p, 6.0);
        if menu_item(ui, &p, "trash", t("action.delete"), true) {
            act = Some("delete");
        }
        if act.is_some() {
            ui.close_menu();
        }
        act
    }

    fn empty_card(&mut self, ui: &mut egui::Ui, m: &Metrics, nothing_at_all: bool) {
        let p = self.pal;
        let k = m.k;
        let w = ui.available_width();
        let h = (210.0 * k).round();
        let (card, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
        ui.painter().rect(card, radius::CARD, p.surface, Stroke::new(1.0_f32, p.border), egui::StrokeKind::Inside);
        let art_w = if nothing_at_all && w > 620.0 { (h * 1.6).min(w * 0.4) } else { 0.0 };
        if art_w > 0.0 {
            let cloud = if p.dark { &self.art.cloud_solid } else { &self.art.cloud };
            if let Some(tex) = cloud {
                let r = Rect::from_min_max(pos2(card.right() - art_w - 8.0, card.top() + 8.0), card.max - vec2(8.0, 8.0));
                theme::paint_contain(ui.painter(), tex, r, CornerRadius::same(radius::CARD - 6), Align2::RIGHT_CENTER, Color32::WHITE);
            }
        }
        let text = Rect::from_min_max(card.min + vec2(30.0 * k, 0.0), pos2(card.right() - art_w - 20.0, card.bottom()));
        let mut add = false;
        let mut reset = false;
        let mut how = false;
        place(ui, UiBuilder::new().max_rect(text).layout(Layout::top_down(Align::Min)), |ui| {
            ui.add_space(h * 0.2);
            let (title, body) = if nothing_at_all { (t("empty.title"), t("empty.body")) } else { (t("empty.filtered_title"), t("empty.filtered_body")) };
            ui.label(RichText::new(title).font(semibold(22.0 * k)).color(p.text));
            ui.add_space(6.0);
            ui.add(egui::Label::new(RichText::new(body).font(regular(16.0 * k)).color(p.muted)).wrap());
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                if nothing_at_all {
                    if theme::button(ui, &p, ButtonKind::Primary, Some("plus"), t("hero.cta"), true).clicked() {
                        add = true;
                    }
                    if theme::button(ui, &p, ButtonKind::Ghost, Some("help-circle"), t("menu.help"), true).clicked() {
                        how = true;
                    }
                } else if theme::button(ui, &p, ButtonKind::Secondary, Some("undo"), t("empty.show_all"), true).clicked() {
                    reset = true;
                }
            });
        });
        if add {
            self.open_add();
        }
        if how {
            self.help = true;
        }
        if reset {
            self.filter = Filter::All;
            self.status_filter = StatusFilter::All;
            self.search.clear();
        }
    }

    // ------------------------------------------------------------ details

    fn details(&mut self, ui: &mut egui::Ui, m: &Metrics) {
        let p = self.pal;
        let k = m.k;
        let Some(d) = self.selected.and_then(|id| self.find(id).cloned()) else {
            if !self.saved.downloads.is_empty() {
                theme::card(&p).inner_margin(egui::Margin::symmetric(24, 18)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.add(icon_image("info-circle", 20.0, p.muted));
                        ui.label(RichText::new(t("details.none")).color(p.muted));
                    });
                });
            }
            return;
        };
        let rate = self.rate_of(d.id);
        let running = self.jobs.contains_key(&d.id);
        let exists = d.status == Status::Complete && d.final_path().exists();
        let conns = self.conns.get(&d.id).cloned().unwrap_or_default();
        let mut what: Option<&'static str> = None;
        let pad_x = (26.0 * k).round() as i8;
        let pad_y = (20.0 * k).round() as i8;
        theme::card(&p).inner_margin(egui::Margin::symmetric(pad_x, pad_y)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            let w = ui.available_width();
            // Header: tile, name and source, actions.
            let head_h = (60.0 * k).round();
            let (head, _) = ui.allocate_exact_size(vec2(w, head_h), Sense::hover());
            let tile = Rect::from_min_size(head.min, Vec2::splat(head_h));
            paint_file_tile(ui, d.category, tile);
            let div_x = tile.right() + 22.0 * k;
            ui.painter().vline(div_x, (head.top() + 8.0)..=(head.bottom() - 8.0), Stroke::new(1.0_f32, p.border));
            // Buttons (right).
            let bh = (46.0 * k).round().max(38.0);
            let mut bx = head.right();
            let folder_label = t("action.open_folder");
            let fw = button_width(ui, folder_label, true, bh);
            bx -= fw;
            let fr = Rect::from_min_size(pos2(bx, head.center().y - bh / 2.0), vec2(fw, bh));
            let saved_in = tf!("details.saved_in", path = d.save_dir);
            let folder = place(ui, UiBuilder::new().max_rect(fr), |ui| theme::button_sized(ui, &p, ButtonKind::Secondary, Some("folder-outline"), folder_label, true, bh, radius::CONTROL + 2)).inner;
            if folder.on_hover_text(&saved_in).clicked() {
                what = Some("folder");
            }
            let (kind, icon, label, act, enabled, tip) = match &d.status {
                Status::Complete => (ButtonKind::Primary, None, t("action.open"), "open", exists, if exists { "" } else { t("details.file_missing") }),
                _ if running => (ButtonKind::Secondary, Some("pause-outline"), t("action.pause"), "stop", true, ""),
                Status::Error(_) => (ButtonKind::Primary, Some("retry"), t("action.retry"), "start", true, ""),
                _ => (ButtonKind::Primary, Some("play-outline"), t("action.resume"), "start", true, ""),
            };
            let pw = button_width(ui, label, icon.is_some(), bh).max(120.0 * k);
            bx -= pw + 12.0;
            let primary_x = bx;
            if m.dense {
                // Compact card: the connections switch moves up here.
                bx -= bh + 10.0;
                let cr = Rect::from_min_size(pos2(bx, head.center().y - bh / 2.0), Vec2::splat(bh));
                let tip = if self.show_conns { t("details.hide_connections").to_string() } else { tf!("details.show_connections", max = d.connections) };
                if place(ui, UiBuilder::new().max_rect(cr), |ui| icon_button(ui, &p, "layers", &tip, bh, true, true)).inner.clicked() {
                    self.show_conns = !self.show_conns;
                }
            }
            let pr = Rect::from_min_size(pos2(primary_x, head.center().y - bh / 2.0), vec2(pw, bh));
            let presp = place(
                ui, UiBuilder::new().max_rect(pr).layout(Layout::centered_and_justified(egui::Direction::LeftToRight)), |ui| {
                    theme::button_sized(ui, &p, kind, icon, label, enabled, bh, radius::CONTROL + 2)
                })
                .inner;
            let presp = if tip.is_empty() { presp } else { presp.on_disabled_hover_text(tip) };
            if presp.clicked() {
                what = Some(act);
            }
            // Name and source (middle).
            let name_rect = Rect::from_min_max(pos2(div_x + 22.0 * k, head.top()), pos2(bx - 16.0, head.bottom()));
            place(ui, UiBuilder::new().max_rect(name_rect).layout(Layout::top_down(Align::Min)), |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.add_space(2.0);
                let name = ui.add(egui::Label::new(RichText::new(&d.file_name).font(semibold(23.0 * k)).color(p.text)).truncate());
                if !d.description.is_empty() {
                    name.on_hover_text(tf!("details.description", text = d.description));
                }
                ui.horizontal(|ui| {
                    ui.add(icon_image("link-outline", 17.0 * k, p.muted));
                    ui.add(egui::Label::new(RichText::new(source_of(&d.url)).font(regular(17.0 * k)).color(p.muted)).truncate()).on_hover_text(&d.url);
                });
            });
            ui.add_space(16.0 * k);

            // Progress.
            let (bar_row, _) = ui.allocate_exact_size(vec2(w, 24.0 * k), Sense::hover());
            let frac = if d.status == Status::Complete { Some(1.0) } else { d.progress() };
            let pct = frac.map(|f| i18n::fmt_percent(f as f64, 0)).unwrap_or_else(|| fmt_size(d.downloaded));
            let pct_g = ui.painter().layout_no_wrap(pct, medium(18.0 * k), p.text);
            let bar = Rect::from_min_max(pos2(bar_row.left(), bar_row.center().y - 5.0), pos2(bar_row.right() - pct_g.size().x - 18.0, bar_row.center().y + 5.0));
            paint_progress(ui, &p, bar, &d, false);
            ui.painter().galley(pos2(bar_row.right() - pct_g.size().x, bar_row.center().y - pct_g.size().y / 2.0), pct_g, p.text);
            ui.add_space(16.0 * k);

            // Figures with dividers.
            let downloaded = match (d.size, d.status == Status::Complete) {
                (Some(s), false) if s > 0 => tf!("details.of", done = fmt_size(d.downloaded), total = fmt_size(s)),
                (Some(s), true) => fmt_size(s),
                _ => fmt_size(d.downloaded),
            };
            let resumable = match d.resumable {
                Some(true) => t("common.yes"),
                Some(false) => t("common.no"),
                None => t("details.unchecked"),
            };
            let mut items: Vec<(&str, Fig)> = vec![
                (t("details.downloaded"), Fig::Text(downloaded)),
                (t("details.status"), Fig::Badge),
                (t("details.resumable"), Fig::Text(resumable.into())),
            ];
            if d.status.is_active() {
                items.push((t("col.speed"), Fig::Text(if rate > 0.0 { fmt_rate(rate) } else { "—".into() })));
                let left = match (d.size, rate > 1.0) {
                    (Some(s), true) => fmt_left((s.saturating_sub(d.downloaded) as f64 / rate) as u64),
                    _ => "—".into(),
                };
                items.push((t("col.remaining"), Fig::Text(left)));
            }
            if w < 640.0 {
                items.truncate(3);
            }
            let fig_h = (54.0 * k).round();
            let (figs, _) = ui.allocate_exact_size(vec2(w, fig_h), Sense::hover());
            let cw = w / items.len() as f32;
            let (tone, _, word) = status_badge(&d);
            for (i, (label, fig)) in items.iter().enumerate() {
                let x = figs.left() + i as f32 * cw + if i > 0 { 28.0 * k } else { 0.0 };
                if i > 0 {
                    let lx = figs.left() + i as f32 * cw;
                    ui.painter().vline(lx, (figs.top() + 4.0)..=(figs.bottom() - 4.0), Stroke::new(1.0_f32, p.border));
                }
                ui.painter().text(pos2(x, figs.top() + 2.0), Align2::LEFT_TOP, *label, regular(16.0 * k), p.muted);
                let vy = figs.top() + 26.0 * k;
                match fig {
                    Fig::Text(v) => {
                        let g = elided(ui, v, semibold(19.5 * k), p.text, cw - 36.0 * k);
                        ui.painter().galley(pos2(x, vy), g, p.text);
                    }
                    Fig::Badge => {
                        paint_badge(ui, &p, tone, word, pos2(x, vy + 14.0 * k), k, cw - 36.0);
                    }
                }
            }
            // Accessible summary of the figures.
            let summary = items
                .iter()
                .map(|(l, f)| match f {
                    Fig::Text(v) => format!("{l}: {v}"),
                    Fig::Badge => format!("{l}: {word}"),
                })
                .collect::<Vec<_>>()
                .join(", ");
            ui.interact(figs, egui::Id::new("details_figs"), Sense::hover()).widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &summary));

            // Error, folder, description and connections.
            if let Status::Error(e) = &d.status {
                ui.add_space(14.0 * k);
                egui::Frame::new().fill(p.danger_bg).corner_radius(12).inner_margin(egui::Margin::symmetric(14, 10)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.add(icon_image("alert-triangle", 16.0, p.danger));
                        ui.add(egui::Label::new(RichText::new(render(e)).color(p.danger)).wrap());
                    });
                });
            }
            if !m.dense {
                ui.add_space(10.0 * k);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.add(icon_image("folder-outline", 16.0, p.muted));
                    ui.add(egui::Label::new(RichText::new(&saved_in).small().color(p.muted)).truncate());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let label = if self.show_conns { t("details.hide_connections").to_string() } else { tf!("details.show_connections", max = d.connections) };
                        if theme::button_sized(ui, &p, ButtonKind::Ghost, Some("layers"), &label, true, 34.0, 10).clicked() {
                            self.show_conns = !self.show_conns;
                        }
                    });
                });
            }
            if self.show_conns {
                if !d.segments.is_empty() && d.status != Status::Complete {
                    // Which parts of the file have arrived, connection by connection.
                    ui.add_space(10.0);
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
                    paint_progress(ui, &p, r, &d, true);
                }
                ui.add_space(10.0);
                if conns.is_empty() {
                    ui.label(RichText::new(t("details.no_connections")).color(p.muted));
                } else {
                    egui::Grid::new("conns_grid").num_columns(3).spacing([28.0, 6.0]).show(ui, |ui| {
                        for h in [t("details.conn_number"), t("details.conn_downloaded"), t("details.conn_info")] {
                            ui.label(RichText::new(h).font(medium(13.0)).color(p.muted));
                        }
                        ui.end_row();
                        for (i, c) in conns.iter().enumerate() {
                            ui.label(i18n::fmt_int(i as u64 + 1));
                            ui.label(fmt_size(c.received));
                            ui.label(RichText::new(render(&c.state)).color(p.muted));
                            ui.end_row();
                        }
                    });
                }
            }
        });
        if let Some(w) = what {
            self.do_action(ui.ctx(), d.id, w);
        }
    }

    // ------------------------------------------------------------ status bar

    fn status_bar(&mut self, ui: &mut egui::Ui, m: &Metrics) {
        let p = self.pal;
        let k = m.k;
        let rect = ui.available_rect_before_wrap();
        ui.painter().rect(rect, (rect.height() / 2.6) as u8, p.surface, Stroke::new(1.0_f32, p.border), egui::StrokeKind::Inside);
        let inner = rect.shrink2(vec2(22.0 * k, 0.0));
        let total: f64 = self.jobs.keys().map(|id| self.rate_of(*id)).sum();
        place(ui, UiBuilder::new().max_rect(inner).layout(Layout::left_to_right(Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.add(icon_image("arrow-down", 19.0 * k.max(0.9), p.text));
            let speed = if total > 0.0 { fmt_rate(total) } else { format!("{} KB/s", i18n::fmt_int(0)) };
            ui.label(RichText::new(speed).font(semibold(16.5 * k))).on_hover_text(t("status.total_speed"));
            vsep(ui, &p, 22.0);
            // Queue: shows its state; click to start or stop it.
            let (icon, word, tip) = if self.queue_running {
                ("pause-outline", t("status.queue_running"), t("status.stop_queue"))
            } else {
                ("play-outline", t("status.queue_stopped"), t("status.start_queue"))
            };
            if theme::button_sized(ui, &p, ButtonKind::Ghost, Some(icon), word, true, (38.0 * k).max(32.0), 12).on_hover_text(tip).clicked() {
                if self.queue_running {
                    self.stop_queue();
                } else {
                    self.start_queue();
                }
            }
            if self.saved.settings.sched_on && ui.available_width() > 420.0 {
                vsep(ui, &p, 22.0);
                ui.add(icon_image("alarm-clock", 17.0, p.muted));
                ui.label(RichText::new(tf!("status.starts_at", time = self.saved.settings.sched_start)).font(regular(15.0 * k)).color(p.muted));
            }
            if icon_button(ui, &p, "alarm-clock", t("menu.scheduler"), (38.0 * k).max(32.0), false, true).clicked() {
                self.scheduler = Some(self.saved.settings.clone());
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                let s = &mut self.saved.settings;
                let before = (s.limiter_on, s.limit_kbps);
                theme::switch(ui, &p, &mut s.limiter_on, t("status.limit_speed"));
                if ui.available_width() > 140.0 {
                    ui.label(RichText::new(t("status.limit_speed")).font(regular(16.0 * k)));
                }
                if s.limiter_on {
                    ui.add(egui::DragValue::new(&mut s.limit_kbps).range(1..=1_000_000).suffix(" KB/s").speed(16.0))
                        .on_hover_text(t("status.limit_value_tip"));
                }
                if before != (s.limiter_on, s.limit_kbps) {
                    self.limiter.set(s.limiter_on, s.limit_kbps);
                    self.dirty = true;
                }
            });
        });
    }
}

// ---------------------------------------------------------------- pieces

struct Placed<R> {
    inner: R,
}

/// Runs `f` in a child area at a fixed place without moving the parent's
/// cursor (the caller has already reserved the space).
fn place<R>(ui: &mut egui::Ui, builder: UiBuilder, f: impl FnOnce(&mut egui::Ui) -> R) -> Placed<R> {
    let mut child = ui.new_child(builder);
    Placed { inner: f(&mut child) }
}

#[derive(Clone, Copy, PartialEq)]
enum Col {
    File,
    Size,
    Status,
    Remaining,
    Speed,
    LastTry,
    Description,
    Actions,
}

impl Col {
    fn title(self) -> &'static str {
        match self {
            Col::File => t("col.file"),
            Col::Size => t("col.size"),
            Col::Status => t("col.status"),
            Col::Remaining => t("col.remaining"),
            Col::Speed => t("col.speed"),
            Col::LastTry => t("col.last_try"),
            Col::Description => t("col.description"),
            Col::Actions => t("col.actions"),
        }
    }
}

enum Fig {
    Text(String),
    Badge,
}

/// "tekeye.uk" from "https://www.tekeye.uk/html/…".
fn source_of(url: &str) -> String {
    let after = url.split_once("://").map(|x| x.1).unwrap_or(url);
    let host = after.split(['/', '?', '#']).next().unwrap_or(after);
    let host = host.rsplit_once('@').map(|x| x.1).unwrap_or(host);
    host.trim_start_matches("www.").to_string()
}

fn elided(ui: &egui::Ui, text: &str, font: FontId, color: Color32, max_w: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::single_section(text.to_string(), egui::TextFormat::simple(font, color));
    job.wrap = egui::text::TextWrapping { max_width: max_w.max(10.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    ui.fonts(|f| f.layout_job(job))
}

fn button_width(ui: &egui::Ui, label: &str, icon: bool, h: f32) -> f32 {
    let font = medium(if h >= 44.0 { 16.0 } else { 15.0 });
    let g = ui.painter().layout_no_wrap(label.to_string(), font, Color32::PLACEHOLDER);
    let pad = if h >= 44.0 { 20.0 } else { 16.0 };
    let icon_w = if icon { (if h >= 44.0 { 20.0 } else { 18.0 }) + 8.0 } else { 0.0 };
    (pad * 2.0 + icon_w + g.size().x).max(h)
}

/// The file-type tile: the category's colour with a white icon.
fn paint_file_tile(ui: &egui::Ui, c: Category, rect: Rect) {
    let col = c.color();
    let corner = (rect.width() * 0.26) as u8;
    ui.painter().rect_filled(rect, corner, col);
    // Soft top light for a glassy feel.
    let top = Rect::from_min_max(rect.min, pos2(rect.right(), rect.center().y));
    ui.painter().rect_filled(top, CornerRadius { nw: corner, ne: corner, sw: 0, se: 0 }, Color32::from_white_alpha(22));
    paint_icon(ui, c.icon_name(), Rect::from_center_size(rect.center(), Vec2::splat(rect.width() * 0.46)), Color32::WHITE);
}

pub(super) fn file_tile(ui: &mut egui::Ui, c: Category, side: f32) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
    paint_file_tile(ui, c, r);
}

/// A status badge painted at a position (left-centre); returns its rectangle.
fn paint_badge(ui: &egui::Ui, p: &Palette, tone: Tone, text: &str, left_center: egui::Pos2, k: f32, max_w: f32) -> Rect {
    let (fg, bg) = p.tone(tone);
    let g = elided(ui, text, medium(15.0 * k), fg, (max_w - 30.0).max(30.0));
    let h = (32.0 * k).round();
    let r = Rect::from_min_size(pos2(left_center.x, left_center.y - h / 2.0), vec2(g.size().x + 30.0 * k, h));
    ui.painter().rect(r, (h / 2.0) as u8, bg, if p.high_contrast { Stroke::new(1.0_f32, fg) } else { Stroke::NONE }, egui::StrokeKind::Inside);
    ui.painter().galley(pos2(r.left() + 15.0 * k, r.center().y - g.size().y / 2.0), g, fg);
    r
}

fn paint_slim(ui: &egui::Ui, p: &Palette, rect: Rect, frac: f32, color: Color32) {
    let r = rect.height() / 2.0;
    ui.painter().rect_filled(rect, r as u8, p.track);
    let mut fill = rect;
    fill.set_width((rect.width() * frac.clamp(0.0, 1.0)).max(rect.height()));
    ui.painter().rect_filled(fill, r as u8, color);
}

/// A slim rounded bar that takes its own space (used in dialogs).
pub(super) fn slim_bar(ui: &mut egui::Ui, p: &Palette, frac: f32, color: Color32, h: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    paint_slim(ui, p, rect, frac, color);
}

/// The details progress bar in the state's colour; with `parts`, the map of
/// which parts of the file have arrived.
fn paint_progress(ui: &egui::Ui, p: &Palette, rect: Rect, d: &Download, parts: bool) {
    let r = (rect.height() / 2.0) as u8;
    ui.painter().rect_filled(rect, r, p.track);
    let color = match &d.status {
        Status::Complete => p.success_fill,
        Status::Error(_) => p.danger,
        Status::Paused | Status::Queued => p.warning,
        _ => p.accent,
    };
    if d.status == Status::Complete {
        ui.painter().rect_filled(rect, r, color);
        return;
    }
    let Some(size) = d.size.filter(|s| *s > 0) else { return };
    if !parts || d.segments.is_empty() {
        let mut f = rect;
        f.set_width(rect.width() * d.progress().unwrap_or(0.0));
        if f.width() > 0.5 {
            ui.painter().rect_filled(f, r, color);
        }
        return;
    }
    let x = |b: u64| rect.left() + rect.width() * (b as f32 / size as f32);
    let clip = ui.painter().with_clip_rect(rect);
    for s in &d.segments {
        if s.pos > s.start {
            let seg = Rect::from_min_max(pos2(x(s.start), rect.top()), pos2(x(s.pos), rect.bottom()));
            clip.rect_filled(seg, r, color);
        }
    }
}

fn divider(ui: &mut egui::Ui, p: &Palette, inset: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline((r.left() + inset)..=(r.right() - inset), r.center().y, Stroke::new(1.0_f32, p.divider));
}

fn vsep(ui: &mut egui::Ui, p: &Palette, h: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(1.0, h), Sense::hover());
    ui.painter().rect_filled(r, 0, p.border);
}

pub(super) fn field_label(ui: &mut egui::Ui, p: &Palette, text: &str) {
    ui.label(RichText::new(text).font(medium(14.0)).color(p.muted));
    ui.add_space(4.0);
}

pub(super) fn section_label(ui: &mut egui::Ui, p: &Palette, text: &str) {
    ui.label(RichText::new(text).font(semibold(15.0)).color(p.text));
    ui.add_space(6.0);
}

fn menu_item(ui: &mut egui::Ui, p: &Palette, icon: &str, label: &str, enabled: bool) -> bool {
    let w = ui.available_width().max(220.0);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 38.0), sense);
    let hov = anim(ui, resp.id.with("hov"), enabled && resp.hovered());
    ui.painter().rect_filled(rect, 10, mix(Color32::TRANSPARENT, p.hover, hov));
    let col = if enabled { p.text } else { p.faint.gamma_multiply(0.7) };
    if !icon.is_empty() {
        paint_icon(ui, icon, Rect::from_center_size(pos2(rect.left() + 22.0, rect.center().y), Vec2::splat(18.0)), if enabled { p.muted } else { col });
    }
    ui.painter().text(pos2(rect.left() + 44.0, rect.center().y), Align2::LEFT_CENTER, label, regular(15.0), col);
    focus_ring(ui, p, &resp, 10);
    let l = label.to_string();
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, &l));
    enabled && resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn row_icon_button(ui: &egui::Ui, p: &Palette, rect: Rect, id: egui::Id, icon: &str, tip: &str) -> Response {
    let resp = ui.interact(rect, id, Sense::click());
    let hov = anim(ui, id.with("hov"), resp.hovered());
    ui.painter().circle_filled(rect.center(), rect.width() / 2.0, mix(Color32::TRANSPARENT, p.pressed, hov));
    paint_icon(ui, icon, Rect::from_center_size(rect.center(), Vec2::splat(rect.width() * 0.55)), p.text);
    focus_ring(ui, p, &resp, (rect.width() / 2.0) as u8);
    let tip_s = tip.to_string();
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &tip_s));
    resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[allow(clippy::too_many_arguments)]
fn nav_item(ui: &mut egui::Ui, p: &Palette, selected: bool, icon: &str, label: &str, count: Option<usize>, rail: bool, h: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
    let hov = anim(ui, resp.id.with("hov"), resp.hovered());
    let sel = anim(ui, resp.id.with("sel"), selected);
    let bg = mix(mix(Color32::TRANSPARENT, p.hover, hov), p.accent_soft, sel);
    if bg.a() > 0 {
        ui.painter().rect_filled(rect, 16, bg);
    }
    if selected && p.high_contrast {
        ui.painter().rect_stroke(rect, 16, Stroke::new(2.0_f32, p.focus), egui::StrokeKind::Inside);
    }
    let icon_col = mix(p.text.gamma_multiply(0.85), p.accent_text, sel);
    let ix = if rail { rect.center().x } else { rect.left() + 28.0 };
    paint_icon(ui, icon, Rect::from_center_size(pos2(ix, rect.center().y), Vec2::splat(23.0)), icon_col);
    if !rail {
        let font = if selected { medium(17.0) } else { regular(17.0) };
        let room = rect.width() - 60.0;
        let full_w = ui.painter().layout_no_wrap(label.to_string(), font.clone(), p.text).size().x;
        // The count is extra: it hides when the label needs the room.
        let count = count.filter(|n| *n > 0 && full_w + 40.0 <= room);
        let g = elided(ui, label, font, p.text, room);
        ui.painter().galley(pos2(rect.left() + 56.0, rect.center().y - g.size().y / 2.0), g, p.text);
        if let Some(n) = count {
            ui.painter().text(pos2(rect.right() - 16.0, rect.center().y), Align2::RIGHT_CENTER, i18n::fmt_int(n as u64), regular(14.0), p.faint);
        }
    }
    focus_ring(ui, p, &resp, 16);
    let name = match count {
        Some(n) => format!("{label} ({n})"),
        None => label.to_string(),
    };
    resp.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, &name));
    let resp = if rail { resp.on_hover_text(label) } else { resp };
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn browser_item(ui: &mut egui::Ui, p: &Palette, dot: Color32, label: &str, tip: &str, rail: bool, h: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
    let hov = anim(ui, resp.id.with("hov"), resp.hovered());
    if hov > 0.0 {
        ui.painter().rect_filled(rect, 16, mix(Color32::TRANSPARENT, p.hover, hov));
    }
    let cx = if rail { rect.center().x } else { rect.left() + 28.0 };
    ui.painter().circle_filled(pos2(cx, rect.center().y), 7.0, dot);
    if !rail {
        let g = elided(ui, label, regular(16.5), p.text, rect.width() - 54.0);
        ui.painter().galley(pos2(rect.left() + 48.0, rect.center().y - g.size().y / 2.0), g, p.text);
    }
    focus_ring(ui, p, &resp, 16);
    let name = label.to_string();
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &name));
    let resp = resp.on_hover_text(if rail { format!("{label}\n{tip}") } else { tip.to_string() });
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}
