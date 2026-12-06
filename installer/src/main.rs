//! Downloader Pro's installer and uninstaller (one program).
//!
//! downloader-pro-setup.exe                   the setup window
//! downloader-pro-setup.exe --silent [options] installs without a window
//!     --lang en|es  --dir <folder>  --no-desktop  --no-start-menu
//!     --no-browser  --no-autostart  --launch  --log <file>
//!     --update      (used by the app's updater) keep the current shortcuts
//!                   and start-with-Windows choice instead of the defaults
//! uninstall.exe --uninstall [--silent] [--remove-data]
//!
//! Exit codes for --silent: 0 done, 1 failed (rolled back), 2 cancelled.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ops;
mod sys;
mod text;
mod ui;

use ops::{Options, Outcome, Places};
use std::path::PathBuf;
use text::Lang;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |f: &str| args.iter().any(|a| a == f);
    let value = |f: &str| args.iter().position(|a| a == f).and_then(|i| args.get(i + 1)).cloned();
    let log = |line: &str| {
        if let Some(p) = value("--log") {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
                let _ = writeln!(f, "{line}");
            }
        }
    };

    let places = Places::detect();
    let existing = ops::existing(&places);
    let lang = value("--lang")
        .and_then(|l| Lang::from_code(&l))
        .or(existing.app_language)
        .or(existing.setup_language)
        .unwrap_or(if sys::system_lang_is_spanish() { Lang::Es } else { Lang::En });

    if has("--uninstall") {
        if !has("--from-temp") {
            // Hand over to a temporary copy so this file can be deleted.
            let code = match ops::relaunch_from_temp(&args) {
                Ok(()) => 0,
                Err(e) => {
                    log(&format!("relaunch failed: {e}"));
                    1
                }
            };
            std::process::exit(code);
        }
        let dir = value("--dir").map(PathBuf::from).or(existing.dir.clone()).unwrap_or_else(Places::default_install_dir);
        let code = if has("--silent") {
            let progress = ops::Progress::default();
            let o = ops::uninstall(&dir, has("--remove-data"), &places, lang, &progress);
            log(&format!("uninstall: {o:?}"));
            matches!(o, Outcome::Done { .. }).then_some(0).unwrap_or(1)
        } else {
            run_window(places, existing, lang, dir, true);
            0
        };
        delete_temp_copy();
        std::process::exit(code);
    }

    let dir = value("--dir").map(PathBuf::from).or(existing.dir.clone()).unwrap_or_else(Places::default_install_dir);
    if has("--silent") {
        let update = has("--update") && existing.dir.is_some();
        let link_there = |d: &PathBuf| d.join(ops::LINK_NAME).exists();
        let opts = Options {
            lang,
            dir,
            desktop: if update { link_there(&places.desktop_dir) } else { !has("--no-desktop") },
            start_menu: if update { link_there(&places.start_menu_dir) } else { !has("--no-start-menu") },
            launch: has("--launch"),
            browser: !has("--no-browser"),
            autostart: if update { sys::reg_read_str(&places.reg_run, ops::RUN_VALUE).is_some() } else { !has("--no-autostart") },
        };
        let progress = ops::Progress::default();
        let o = ops::install(&opts, &places, &progress);
        log(&format!("install: {o:?}"));
        let code = match o {
            Outcome::Done { .. } => {
                ops::start_app(&opts, progress.app_was_running.load(std::sync::atomic::Ordering::Relaxed));
                0
            }
            Outcome::Failed { .. } => 1,
            Outcome::Cancelled => 2,
        };
        std::process::exit(code);
    }
    run_window(places, existing, lang, dir, false);
}

/// Only the temporary uninstaller copy deletes itself.
fn delete_temp_copy() {
    let Ok(me) = std::env::current_exe() else { return };
    let in_temp = me.parent().map(|p| p == std::env::temp_dir().as_path()).unwrap_or(false)
        || me.parent().and_then(|p| p.canonicalize().ok()) == std::env::temp_dir().canonicalize().ok();
    let named = me.file_name().and_then(|n| n.to_str()).map(|n| n.starts_with("downloader-pro-uninstall-")).unwrap_or(false);
    if in_temp && named {
        ops::schedule_self_delete();
    }
}

fn run_window(places: Places, existing: ops::Existing, lang: Lang, dir: PathBuf, uninstall: bool) {
    let screenshot = std::env::args().skip_while(|a| a != "--screenshot").nth(1).map(PathBuf::from);
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_inner_size([860.0, 580.0])
        .with_min_inner_size([760.0, 540.0])
        .with_resizable(false)
        .with_maximize_button(false)
        .with_title(if uninstall { text::t(lang, "window.uninstall") } else { text::t(lang, "window.setup") });
    if let Ok(img) = image::load_from_memory(include_bytes!("../../assets/brand/logo-256.png")) {
        let rgba = img.to_rgba8();
        viewport = viewport.with_icon(eframe::egui::IconData { width: rgba.width(), height: rgba.height(), rgba: rgba.into_raw() });
    }
    if screenshot.is_some() {
        viewport = viewport.with_active(false).with_window_level(eframe::egui::WindowLevel::AlwaysOnBottom);
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    let _ = eframe::run_native(
        "Downloader Pro Setup",
        options,
        Box::new(move |cc| {
            let mut s = if uninstall {
                ui::Setup::new_uninstall(cc, places, existing, lang, dir)
            } else {
                ui::Setup::new_install(cc, places, existing, lang, dir)
            };
            if let Ok(page) = std::env::var("DESCARGADOR_SETUP_PREVIEW") {
                ui::preview_page(&mut s, &page);
            }
            if let Ok(theme) = std::env::var("DESCARGADOR_SETUP_THEME") {
                ui::set_dark(&mut s, theme == "dark");
            }
            Ok(Box::new(Shot { inner: s, path: screenshot, frame: 0 }))
        }),
    );
}

/// Wraps the window to save a screenshot when asked (for documentation).
struct Shot {
    inner: ui::Setup,
    path: Option<PathBuf>,
    frame: u32,
}

impl eframe::App for Shot {
    fn clear_color(&self, v: &eframe::egui::Visuals) -> [f32; 4] {
        self.inner.clear_color(v)
    }
    fn update(&mut self, ctx: &eframe::egui::Context, frame: &mut eframe::Frame) {
        self.inner.update(ctx, frame);
        let Some(path) = self.path.clone() else { return };
        self.frame += 1;
        if self.frame == 30 {
            ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Screenshot(Default::default()));
        }
        let shot = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                eframe::egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(img) = shot {
            let [w, h] = img.size;
            let raw: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
            if let Some(buf) = image::RgbaImage::from_raw(w as u32, h as u32, raw) {
                let _ = buf.save(&path);
            }
            // Exit directly: a preview of the progress page would otherwise
            // treat closing as "cancel the work" and stay open.
            std::process::exit(0);
        }
        ctx.request_repaint();
    }
}
