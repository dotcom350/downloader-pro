#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod backdrop;
mod desktop;
mod engine;
mod hls;
mod i18n;
mod model;
mod player;
mod server;
mod theme;
mod update;
mod viewer;
mod ytdlp;

use std::path::PathBuf;

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let screenshot = args
        .iter()
        .position(|a| a == "--screenshot")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from);

    if args.iter().any(|a| a == "--write-extension") {
        // Writes the browser extension's files (the installer uses this) and
        // prints the folder.
        match server::write_extension() {
            Ok(dir) => {
                println!("{}", dir.display());
                std::process::exit(0);
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
    }
    if let Some(i) = args.iter().position(|a| a == "--qualities") {
        // Lists the qualities a YouTube video offers (as the download window shows them).
        match ytdlp::info(args.get(i + 1).map(String::as_str).unwrap_or("")) {
            Ok(v) => {
                println!("{}", v.title);
                for q in v.qualities {
                    println!("  {}  [{}]", q.label, q.selector);
                }
                std::process::exit(0);
            }
            Err(e) => {
                println!("ERROR {e}");
                std::process::exit(1);
            }
        }
    }
    if let Some(i) = args.iter().position(|a| a == "--download") {
        let url = args.get(i + 1).cloned().unwrap_or_default();
        let dir = args.get(i + 2).cloned();
        std::process::exit(cli_download(&url, dir));
    }

    // Started with Windows (or by the installer): wait in the background.
    let background = args.iter().any(|a| a == "--background") && screenshot.is_none();
    // Only one copy runs: a second start brings the running one forward.
    if screenshot.is_none() && desktop::hand_over_to_running(!background) {
        std::process::exit(0);
    }

    // The language is needed before the window exists (for its title).
    let saved_lang = model::load().settings.language;
    i18n::set_lang(saved_lang.unwrap_or_else(i18n::detect_system));
    // Screenshots can ask for an exact window size: DESCARGADOR_PREVIEW_SIZE=1536x960.
    let size = std::env::var("DESCARGADOR_PREVIEW_SIZE")
        .ok()
        .and_then(|s| {
            let (w, h) = s.split_once('x')?;
            Some([w.trim().parse::<f32>().ok()?, h.trim().parse::<f32>().ok()?])
        })
        .unwrap_or([1440.0, 900.0]);
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title(i18n::t("app.window_title"))
        .with_inner_size(size)
        .with_min_inner_size([780.0, 560.0]);
    if let Some(icon) = theme::window_icon() {
        viewport = viewport.with_icon(icon);
    }
    if background {
        // Created off-screen and not focused; the first frame minimizes it and
        // takes it off the taskbar, so nothing flashes at start-up.
        viewport = viewport.with_position([-32000.0, -32000.0]).with_active(false).with_taskbar(false);
    }
    if screenshot.is_some() {
        viewport = viewport.with_active(false);
        #[cfg(target_os = "windows")]
        {
            viewport = viewport.with_window_level(eframe::egui::WindowLevel::AlwaysOnBottom);
        }
    }

    #[allow(unused_mut)]
    let mut options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    #[cfg(target_os = "macos")]
    if screenshot.is_some() {
        options.event_loop_builder = Some(Box::new(|b| {
            use eframe::egui_winit::winit::platform::macos::EventLoopBuilderExtMacOS;
            b.with_activate_ignoring_other_apps(false);
        }));
    }

    eframe::run_native(
        "Downloader Pro",
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, screenshot, background)))),
    )
}

/// `descargador --download <url> [folder]`: downloads one file without the window.
fn cli_download(url: &str, dir: Option<String>) -> i32 {
    use model::*;
    use std::sync::atomic::Ordering;
    let settings = Settings::default();
    let base = dir.clone().unwrap_or(settings.download_dir.clone());
    let name = if ytdlp::is_youtube(url) { "%(title)s.mp4".to_string() } else { name_from_url(url) };
    let d = Download {
        id: 0,
        url: url.to_string(),
        file_name: name.clone(),
        name_fixed: false,
        save_dir: base.clone(),
        auto_dir: dir.is_none(),
        category: Category::for_file(&name),
        size: None,
        downloaded: 0,
        status: Status::Paused,
        resumable: None,
        segments: Vec::new(),
        connections: settings.connections,
        in_queue: false,
        added: now_text(),
        last_try: now_text(),
        description: String::new(),
        referer: String::new(),
        yt_format: None,
    };
    let cfg = engine::EngineCfg {
        base_dir_for: Box::new(move |c| {
            if let Some(b) = &dir {
                b.clone()
            } else {
                Settings::default().dir_for(c)
            }
        }),
        retries: settings.retries,
        timeout: std::time::Duration::from_secs(settings.timeout_secs),
        limit_kbps: 0,
    };
    let limiter = std::sync::Arc::new(engine::Limiter::new());
    let job = engine::start(&d, cfg, limiter);
    let t0 = std::time::Instant::now();
    while !job.finished.load(Ordering::Acquire) {
        std::thread::sleep(std::time::Duration::from_millis(500));
        let info = job.info.lock().unwrap().clone();
        let conns = job.conns.lock().unwrap().len();
        println!(
            "{:?} {} / {} conexiones={} partes={}",
            info.status,
            fmt_size(job.downloaded()),
            info.size.map(fmt_size).unwrap_or("?".into()),
            conns,
            job.segments().len()
        );
    }
    let info = job.info.lock().unwrap().clone();
    let secs = t0.elapsed().as_secs_f64();
    println!(
        "FIN {:?} archivo={} carpeta={} reanudable={:?} tiempo={:.1}s",
        info.status, info.file_name, info.save_dir, info.resumable, secs
    );
    if info.status == Status::Complete {
        0
    } else {
        1
    }
}
