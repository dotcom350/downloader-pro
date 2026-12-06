//! What installing and uninstalling actually do, step by step, with real
//! progress, cancellation and rollback. The UI and the silent command line
//! both drive these functions.

use crate::sys::{self, Folder, RegValue};
use crate::text::Lang;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub static PAYLOAD: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/payload.bin"));
pub const APP_EXE: &str = "downloader-pro.exe";
pub const UNINSTALL_EXE: &str = "uninstall.exe";
pub const LINK_NAME: &str = "Downloader Pro.lnk";
const BACKUP_SUFFIX: &str = ".setup-old";

/// Where everything goes. The defaults are the real per-user places; the
/// environment variables exist so the installer can be tested in a sandbox
/// without touching the real Start menu, desktop or registry entries.
#[derive(Clone, Debug)]
pub struct Places {
    pub data_dir: PathBuf,
    pub start_menu_dir: PathBuf,
    pub desktop_dir: PathBuf,
    /// HKCU\…\Uninstall\DownloaderPro (Apps & features entry).
    pub reg_uninstall: String,
    /// HKCU\Software\DownloaderPro (install folder, version, setup language).
    pub reg_app: String,
    /// HKCU\…\Run, where starting with Windows is set (value [`RUN_VALUE`]).
    pub reg_run: String,
    /// The browser extension's folder (the app writes it; removed with the data).
    pub extension_dir: PathBuf,
}

/// The value in the Run key (the app's Settings uses the same name).
pub const RUN_VALUE: &str = "Downloader Pro";

impl Places {
    pub fn detect() -> Places {
        let data_dir = std::env::var_os("DESCARGADOR_DATA_DIR")
            .filter(|d| !d.is_empty())
            .map(PathBuf::from)
            .or_else(|| sys::known_folder(Folder::RoamingAppData).map(|p| p.join("DescargadorModerno")))
            .or_else(|| std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("DescargadorModerno")))
            .unwrap_or_else(|| PathBuf::from("DescargadorModerno"));
        let (start_menu_dir, desktop_dir) = match std::env::var_os("DESCARGADOR_SETUP_SHORTCUTS_DIR") {
            Some(root) => (PathBuf::from(&root).join("StartMenu"), PathBuf::from(&root).join("Desktop")),
            None => (
                sys::known_folder(Folder::Programs).unwrap_or_default(),
                sys::known_folder(Folder::Desktop).unwrap_or_default(),
            ),
        };
        let (reg_uninstall, reg_app, reg_run) = match std::env::var("DESCARGADOR_SETUP_REG_ROOT") {
            Ok(root) if !root.is_empty() => (format!(r"{root}\Uninstall"), format!(r"{root}\App"), format!(r"{root}\Run")),
            _ => (
                r"Software\Microsoft\Windows\CurrentVersion\Uninstall\DownloaderPro".into(),
                r"Software\DownloaderPro".into(),
                r"Software\Microsoft\Windows\CurrentVersion\Run".into(),
            ),
        };
        // Same rule as the app's server::extension_dir().
        let extension_dir = if std::env::var_os("DESCARGADOR_DATA_DIR").is_some_and(|d| !d.is_empty()) {
            data_dir.join("Downloader Pro Extension")
        } else {
            sys::known_folder(Folder::RoamingAppData)
                .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
                .map(|p| p.join("Downloader Pro").join("Extension"))
                .unwrap_or_else(|| data_dir.join("Downloader Pro Extension"))
        };
        Places { data_dir, start_menu_dir, desktop_dir, reg_uninstall, reg_app, reg_run, extension_dir }
    }

    pub fn default_install_dir() -> PathBuf {
        sys::known_folder(Folder::LocalAppData)
            .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from(r"C:\Downloader Pro"))
            .join("Programs")
            .join("Downloader Pro")
    }

    pub fn settings_file(&self) -> PathBuf {
        self.data_dir.join("datos.json")
    }
}

/// What is installed already, if anything.
#[derive(Clone, Debug, Default)]
pub struct Existing {
    pub dir: Option<PathBuf>,
    pub version: Option<String>,
    /// The language already chosen in the app (kept on upgrade).
    pub app_language: Option<Lang>,
    /// The language picked in a previous setup.
    pub setup_language: Option<Lang>,
}

pub fn existing(places: &Places) -> Existing {
    let dir = sys::reg_read_str(&places.reg_app, "InstallDir")
        .or_else(|| sys::reg_read_str(&places.reg_uninstall, "InstallLocation"))
        .map(PathBuf::from)
        .filter(|d| d.join(APP_EXE).exists());
    let version = dir
        .as_ref()
        .and(sys::reg_read_str(&places.reg_app, "Version").or_else(|| sys::reg_read_str(&places.reg_uninstall, "DisplayVersion")));
    Existing {
        dir,
        version,
        app_language: read_app_language(&places.settings_file()),
        setup_language: sys::reg_read_str(&places.reg_app, "Language").and_then(|s| Lang::from_code(&s)),
    }
}

fn read_app_language(file: &Path) -> Option<Lang> {
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    Lang::from_code(v.get("settings")?.get("language")?.as_str()?)
}

#[derive(Clone, Debug)]
pub struct Options {
    pub lang: Lang,
    pub dir: PathBuf,
    pub desktop: bool,
    pub start_menu: bool,
    pub launch: bool,
    pub browser: bool,
    /// Start with Windows, in the background (so it always receives the browser's links).
    pub autostart: bool,
}

pub fn valid_dir(dir: &Path) -> bool {
    dir.is_absolute() && dir.components().count() >= 2 && !dir.as_os_str().is_empty()
}

// ---------------------------------------------------------------- progress

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Done { extension_dir: Option<PathBuf> },
    Failed { message: String, rolled_back: bool },
    Cancelled,
}

#[derive(Default)]
pub struct Progress {
    /// Text key of the current step.
    pub step: Mutex<&'static str>,
    pub fraction: Mutex<f32>,
    pub cancel: AtomicBool,
    pub outcome: Mutex<Option<Outcome>>,
    /// The app was open (maybe in the background) and was asked to quit for the update.
    pub app_was_running: AtomicBool,
}

impl Progress {
    fn set(&self, step: &'static str, fraction: f32) {
        *self.step.lock().unwrap() = step;
        *self.fraction.lock().unwrap() = fraction.clamp(0.0, 1.0);
    }
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

/// Things to put back if the installation doesn't finish.
enum Undo {
    /// `path` was created or replaced; put `backup` back (or just delete).
    File { path: PathBuf, backup: Option<PathBuf> },
    /// Folders that didn't exist before (removed if still empty).
    Dirs(Vec<PathBuf>),
    /// The settings file's previous content (None: it didn't exist).
    Settings { path: PathBuf, before: Option<Vec<u8>> },
    /// Registry keys and the values they had before.
    Registry { key: String, before: Option<Vec<(String, Option<String>)>> },
    /// One registry value and what it was before (None: it didn't exist).
    Value { key: String, name: String, before: Option<String> },
}

fn rollback(undo: Vec<Undo>) {
    for u in undo.into_iter().rev() {
        match u {
            Undo::File { path, backup } => {
                let _ = std::fs::remove_file(&path);
                if let Some(b) = backup {
                    let _ = std::fs::rename(&b, &path);
                }
            }
            Undo::Dirs(dirs) => {
                for d in dirs.iter().rev() {
                    let _ = std::fs::remove_dir(d);
                }
            }
            Undo::Settings { path, before } => match before {
                Some(bytes) => {
                    let _ = std::fs::write(&path, bytes);
                }
                None => {
                    let _ = std::fs::remove_file(&path);
                }
            },
            Undo::Value { key, name, before } => match before {
                Some(v) => {
                    let _ = sys::reg_write(&key, &[(name.as_str(), RegValue::Str(v))]);
                }
                None => sys::reg_delete_value(&key, &name),
            },
            Undo::Registry { key, before } => match before {
                None => sys::reg_delete_tree(&key),
                Some(values) => {
                    for (name, value) in values {
                        if let Some(v) = value {
                            let _ = sys::reg_write(&key, &[(name.as_str(), RegValue::Str(v))]);
                        }
                    }
                }
            },
        }
    }
}

fn create_dirs(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut missing = vec![];
    let mut d = Some(dir);
    while let Some(p) = d {
        if p.exists() {
            break;
        }
        missing.push(p.to_path_buf());
        d = p.parent();
    }
    std::fs::create_dir_all(dir)?;
    missing.reverse();
    Ok(missing)
}

/// Moves an existing file aside so it can be restored.
fn set_aside(path: &Path) -> std::io::Result<Option<PathBuf>> {
    if !path.exists() {
        return Ok(None);
    }
    let backup = PathBuf::from(format!("{}{BACKUP_SUFFIX}", path.display()));
    let _ = std::fs::remove_file(&backup);
    std::fs::rename(path, &backup)?;
    Ok(Some(backup))
}

fn io_message(lang: Lang, e: &std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::PermissionDenied {
        format!("{} ({e})", crate::text::t(lang, "error.permission"))
    } else {
        e.to_string()
    }
}

// ---------------------------------------------------------------- install

pub fn install(opts: &Options, places: &Places, progress: &Progress) -> Outcome {
    let mut undo: Vec<Undo> = vec![];
    let result = install_steps(opts, places, progress, &mut undo);
    let outcome = match result {
        Ok(ext) => {
            // Success: the set-aside copies are no longer needed.
            for u in &undo {
                if let Undo::File { backup: Some(b), .. } = u {
                    let _ = std::fs::remove_file(b);
                }
            }
            progress.set("progress.cleanup", 1.0);
            Outcome::Done { extension_dir: ext }
        }
        Err(e) => {
            // Read the fraction first: the guard must be gone before set() locks it again.
            let fraction = *progress.fraction.lock().unwrap();
            progress.set("progress.rollback", fraction);
            rollback(undo);
            // The old version is back in place: start it again if it was open.
            let old = opts.dir.join(APP_EXE);
            if progress.app_was_running.load(Ordering::Relaxed) && old.exists() {
                let _ = sys::spawn_detached(&old, &["--background"]);
            }
            if e == "cancelled" {
                Outcome::Cancelled
            } else {
                Outcome::Failed { message: e, rolled_back: true }
            }
        }
    };
    *progress.outcome.lock().unwrap() = Some(outcome.clone());
    outcome
}

fn install_steps(opts: &Options, places: &Places, progress: &Progress, undo: &mut Vec<Undo>) -> Result<Option<PathBuf>, String> {
    let lang = opts.lang;
    let check = |p: &Progress| if p.cancelled() { Err("cancelled".to_string()) } else { Ok(()) };

    progress.set("progress.check", 0.01);
    if PAYLOAD.is_empty() {
        return Err(crate::text::t(lang, "error.no_payload").into());
    }
    check(progress)?;
    // An open copy (often waiting in the background) is asked to quit.
    match sys::quit_app() {
        Ok(was) => progress.app_was_running.store(was, Ordering::Relaxed),
        Err(()) => return Err(crate::text::t(lang, "error.running").into()),
    }
    check(progress)?;

    // The program (most of the work, so most of the bar).
    progress.set("progress.copy", 0.03);
    let created = create_dirs(&opts.dir).map_err(|e| io_message(lang, &e))?;
    undo.push(Undo::Dirs(created));
    let exe = opts.dir.join(APP_EXE);
    let backup = set_aside(&exe).map_err(|e| io_message(lang, &e))?;
    undo.push(Undo::File { path: exe.clone(), backup });
    {
        let mut f = std::fs::File::create(&exe).map_err(|e| io_message(lang, &e))?;
        let total = PAYLOAD.len().max(1);
        for (i, chunk) in PAYLOAD.chunks(256 * 1024).enumerate() {
            check(progress)?;
            f.write_all(chunk).map_err(|e| io_message(lang, &e))?;
            let done = ((i + 1) * 256 * 1024).min(total);
            progress.set("progress.copy", 0.03 + 0.72 * done as f32 / total as f32);
        }
        f.sync_all().map_err(|e| io_message(lang, &e))?;
    }

    // The uninstaller is a copy of this program.
    check(progress)?;
    progress.set("progress.uninstaller", 0.78);
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let uninstaller = opts.dir.join(UNINSTALL_EXE);
    if me.canonicalize().ok() != uninstaller.canonicalize().ok() {
        let backup = set_aside(&uninstaller).map_err(|e| io_message(lang, &e))?;
        undo.push(Undo::File { path: uninstaller.clone(), backup });
        std::fs::copy(&me, &uninstaller).map_err(|e| io_message(lang, &e))?;
    }

    // The language: only if the app doesn't have one yet (upgrades keep theirs).
    check(progress)?;
    progress.set("progress.settings", 0.82);
    let file = places.settings_file();
    let before = std::fs::read(&file).ok();
    let mut json: serde_json::Value = match &before {
        Some(bytes) => serde_json::from_slice(bytes).unwrap_or(serde_json::Value::Null),
        None => serde_json::json!({}),
    };
    if json.is_object() {
        let settings = json.as_object_mut().unwrap().entry("settings").or_insert_with(|| serde_json::json!({}));
        if let Some(obj) = settings.as_object_mut() {
            let has = obj.get("language").and_then(|v| v.as_str()).and_then(Lang::from_code).is_some();
            if !has {
                obj.insert("language".into(), serde_json::Value::String(lang.code().into()));
                let created = create_dirs(&places.data_dir).map_err(|e| io_message(lang, &e))?;
                undo.push(Undo::Dirs(created));
                undo.push(Undo::Settings { path: file.clone(), before: before.clone() });
                let tmp = file.with_extension("json.tmp");
                std::fs::write(&tmp, serde_json::to_vec_pretty(&json).unwrap()).map_err(|e| io_message(lang, &e))?;
                std::fs::rename(&tmp, &file).map_err(|e| io_message(lang, &e))?;
            }
        }
    }
    // (A settings file that can't be read is left alone; the app keeps it.)

    // Shortcuts.
    check(progress)?;
    progress.set("progress.shortcuts", 0.86);
    let description = crate::text::t(lang, "shortcut.description");
    for (wanted, dir) in [(opts.start_menu, &places.start_menu_dir), (opts.desktop, &places.desktop_dir)] {
        if !wanted || dir.as_os_str().is_empty() {
            continue;
        }
        let created = create_dirs(dir).map_err(|e| io_message(lang, &e))?;
        undo.push(Undo::Dirs(created));
        let link = dir.join(LINK_NAME);
        let backup = set_aside(&link).map_err(|e| io_message(lang, &e))?;
        undo.push(Undo::File { path: link.clone(), backup });
        sys::create_shortcut(&link, &exe, "", description)?;
    }

    // Apps & features entry and the setup's own key.
    check(progress)?;
    progress.set("progress.register", 0.9);
    let uninstall_cmd = format!("\"{}\" --uninstall", uninstaller.display());
    let size_kb = ((PAYLOAD.len() as u64 + std::fs::metadata(&uninstaller).map(|m| m.len()).unwrap_or(0)) / 1024) as u32;
    let today = today_yyyymmdd();
    let strings: Vec<(&str, String)> = vec![
        ("DisplayName", "Downloader Pro".into()),
        ("DisplayVersion", VERSION.into()),
        ("DisplayIcon", format!("{},0", exe.display())),
        ("InstallLocation", opts.dir.display().to_string()),
        ("UninstallString", uninstall_cmd.clone()),
        ("QuietUninstallString", format!("{uninstall_cmd} --silent")),
        ("InstallDate", today),
    ];
    let before = sys::reg_read_str(&places.reg_uninstall, "DisplayName")
        .map(|_| strings.iter().map(|(n, _)| (n.to_string(), sys::reg_read_str(&places.reg_uninstall, n))).collect());
    undo.push(Undo::Registry { key: places.reg_uninstall.clone(), before });
    let mut values: Vec<(&str, RegValue)> = strings.into_iter().map(|(n, v)| (n, RegValue::Str(v))).collect();
    values.push(("EstimatedSize", RegValue::Dword(size_kb)));
    values.push(("NoModify", RegValue::Dword(1)));
    values.push(("NoRepair", RegValue::Dword(1)));
    sys::reg_write(&places.reg_uninstall, &values)?;
    let app_values = [
        ("InstallDir", opts.dir.display().to_string()),
        ("Version", VERSION.to_string()),
        ("Language", lang.code().to_string()),
    ];
    let before = sys::reg_read_str(&places.reg_app, "InstallDir")
        .map(|_| app_values.iter().map(|(n, _)| (n.to_string(), sys::reg_read_str(&places.reg_app, n))).collect());
    undo.push(Undo::Registry { key: places.reg_app.clone(), before });
    sys::reg_write(&places.reg_app, &app_values.iter().map(|(n, v)| (*n, RegValue::Str(v.clone()))).collect::<Vec<_>>())?;

    // Starting with Windows (in the background), or not.
    check(progress)?;
    progress.set("progress.autostart", 0.93);
    let before = sys::reg_read_str(&places.reg_run, RUN_VALUE);
    undo.push(Undo::Value { key: places.reg_run.clone(), name: RUN_VALUE.into(), before });
    if opts.autostart {
        let cmd = format!("\"{}\" --background", exe.display());
        sys::reg_write(&places.reg_run, &[(RUN_VALUE, RegValue::Str(cmd))])?;
    } else {
        sys::reg_delete_value(&places.reg_run, RUN_VALUE);
    }

    // The browser extension's folder (the person adds it to the browser).
    let mut extension_dir = None;
    if opts.browser {
        check(progress)?;
        progress.set("progress.extension", 0.95);
        // Not fatal: the app also writes this folder every time it starts.
        if let Ok(out) = sys::run_and_wait(&exe, &["--write-extension"]) {
            let p = PathBuf::from(out.lines().last().unwrap_or("").trim());
            if p.is_dir() {
                extension_dir = Some(p);
            }
        }
    }
    check(progress)?;
    Ok(extension_dir)
}

fn today_yyyymmdd() -> String {
    // Days since 1970 → civil date (no extra dependencies).
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let z = (secs / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}{m:02}{d:02}")
}

// ---------------------------------------------------------------- uninstall

/// Removes the program. Files the person downloaded are never touched; the
/// settings folder only when asked.
pub fn uninstall(dir: &Path, remove_data: bool, places: &Places, lang: Lang, progress: &Progress) -> Outcome {
    let mut problems: Vec<String> = vec![];
    progress.set("progress.check", 0.05);
    if sys::quit_app().is_err() {
        let o = Outcome::Failed { message: crate::text::t(lang, "error.running").into(), rolled_back: false };
        *progress.outcome.lock().unwrap() = Some(o.clone());
        return o;
    }
    progress.set("progress.remove_files", 0.2);
    for name in [APP_EXE, UNINSTALL_EXE] {
        let p = dir.join(name);
        // The uninstaller that started us may still be closing: try a few times.
        let mut ok = !p.exists();
        for _ in 0..20 {
            if ok {
                break;
            }
            ok = std::fs::remove_file(&p).is_ok();
            if !ok {
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
        }
        if !ok {
            problems.push(p.display().to_string());
        }
        let _ = std::fs::remove_file(format!("{}{BACKUP_SUFFIX}", p.display()));
    }
    let _ = std::fs::remove_dir(dir);
    progress.set("progress.remove_shortcuts", 0.5);
    for d in [&places.start_menu_dir, &places.desktop_dir] {
        let link = d.join(LINK_NAME);
        if link.exists() && std::fs::remove_file(&link).is_err() {
            problems.push(link.display().to_string());
        }
    }
    progress.set("progress.remove_registry", 0.7);
    sys::reg_delete_tree(&places.reg_uninstall);
    sys::reg_delete_tree(&places.reg_app);
    // Starting with Windows, if it points at this copy.
    if sys::reg_read_str(&places.reg_run, RUN_VALUE).is_some_and(|v| v.to_lowercase().contains(&dir.join(APP_EXE).display().to_string().to_lowercase())) {
        sys::reg_delete_value(&places.reg_run, RUN_VALUE);
    }
    if remove_data {
        progress.set("progress.remove_data", 0.85);
        // The parts of unfinished downloads, next to where they were going.
        for f in leftovers(&places.data_dir) {
            if std::fs::remove_file(&f).is_err() && f.exists() {
                problems.push(f.display().to_string());
            }
        }
        if places.data_dir.exists() && std::fs::remove_dir_all(&places.data_dir).is_err() {
            problems.push(places.data_dir.display().to_string());
        }
        if places.extension_dir.exists() && std::fs::remove_dir_all(&places.extension_dir).is_err() {
            problems.push(places.extension_dir.display().to_string());
        }
        // Its "Downloader Pro" folder, if nothing else is in it.
        if let Some(parent) = places.extension_dir.parent() {
            let _ = std::fs::remove_dir(parent);
        }
    }
    progress.set("progress.cleanup", 1.0);
    let o = if problems.is_empty() {
        Outcome::Done { extension_dir: None }
    } else {
        Outcome::Failed { message: problems.join("\n"), rolled_back: false }
    };
    *progress.outcome.lock().unwrap() = Some(o.clone());
    o
}

/// Files the unfinished downloads in the app's list left behind: `name.part`,
/// and the pieces the YouTube helper writes next to the file
/// (`name.f137.mp4.part`, `name.mp4.ytdl`, `name.temp.mp4`...). The same rule
/// as the app's `Download::leftovers`; finished files are never included.
pub fn leftovers(data_dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(text) = std::fs::read_to_string(data_dir.join("datos.json")) else { return out };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { return out };
    let Some(list) = v.get("downloads").and_then(|d| d.as_array()) else { return out };
    for d in list {
        if d.get("status").and_then(|s| s.as_str()) == Some("Complete") {
            continue;
        }
        let text = |k: &str| d.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
        let (dir, name) = (text("save_dir"), text("file_name"));
        if dir.trim().is_empty() || name.trim().is_empty() {
            continue;
        }
        let dir = PathBuf::from(dir);
        let part = dir.join(format!("{name}.part"));
        if part.is_file() {
            out.push(part);
        }
        let stem = match name.rsplit_once('.') {
            Some((s, e)) if !s.is_empty() && e.len() <= 5 => s,
            _ => name.as_str(),
        };
        let youtube = d.get("yt_format").is_some_and(|f| !f.is_null());
        if youtube && !stem.contains("%(") && !stem.trim().is_empty() {
            let prefix = format!("{}.", sanitize(stem));
            for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let n = e.file_name().to_string_lossy().into_owned();
                let temp = n.ends_with(".part") || n.contains(".part-Frag") || n.ends_with(".ytdl") || n.contains(".temp.");
                if temp && n.starts_with(&prefix) && e.path().is_file() {
                    out.push(e.path());
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// The app's rule for file names (see `model::sanitize`).
fn sanitize(name: &str) -> String {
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

/// After a successful install: open the app if asked; otherwise start it in
/// the background if it was open before the update or now starts with Windows
/// (so it receives the browser's links right away, not only after a restart).
pub fn start_app(opts: &Options, was_running: bool) {
    let exe = opts.dir.join(APP_EXE);
    if opts.launch {
        let _ = sys::spawn_detached(&exe, &[]);
    } else if was_running || opts.autostart {
        let _ = sys::spawn_detached(&exe, &["--background"]);
    }
}

/// The uninstaller can't delete itself while it runs, so it hands over to a
/// copy in the temporary folder (which is cleaned up after it exits).
pub fn relaunch_from_temp(args: &[String]) -> std::io::Result<()> {
    let me = std::env::current_exe()?;
    let tmp = std::env::temp_dir().join(format!("downloader-pro-uninstall-{}.exe", std::process::id()));
    std::fs::copy(&me, &tmp)?;
    let mut a: Vec<String> = args.to_vec();
    a.push("--from-temp".into());
    if !a.iter().any(|x| x == "--dir") {
        if let Some(d) = me.parent() {
            a.push("--dir".into());
            a.push(d.display().to_string());
        }
    }
    let refs: Vec<&str> = a.iter().map(String::as_str).collect();
    sys::spawn_detached(&tmp, &refs)
}

/// Deletes the temporary uninstaller copy a moment after it exits.
pub fn schedule_self_delete() {
    let Ok(me) = std::env::current_exe() else { return };
    let cmd = format!("ping 127.0.0.1 -n 3 > nul & del /f /q \"{}\"", me.display());
    let mut c = std::process::Command::new("cmd");
    c.args(["/c", &cmd]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    let _ = c.spawn();
}

/// Runs `f` on a worker thread with a fresh progress record.
pub fn start<F>(f: F) -> Arc<Progress>
where
    F: FnOnce(&Progress) + Send + 'static,
{
    let p = Arc::new(Progress::default());
    let p2 = p.clone();
    std::thread::spawn(move || f(&p2));
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_dirs() {
        let d = today_yyyymmdd();
        assert_eq!(d.len(), 8);
        assert!(d.starts_with("20"));
        assert!(valid_dir(Path::new(r"C:\Users\x\AppData\Local\Programs\Downloader Pro")));
        assert!(!valid_dir(Path::new("relative\\folder")));
    }

    #[test]
    fn language_is_read_from_the_settings_file() {
        let dir = std::env::temp_dir().join(format!("desc-setup-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("datos.json");
        std::fs::write(&f, r#"{"settings":{"language":"es","connections":8},"downloads":[]}"#).unwrap();
        assert_eq!(read_app_language(&f), Some(Lang::Es));
        std::fs::write(&f, r#"{"settings":{"connections":8}}"#).unwrap();
        assert_eq!(read_app_language(&f), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The failure/cancel path must finish (it once deadlocked on the
    /// progress lock) and must leave nothing behind.
    #[test]
    fn a_cancelled_install_finishes_and_changes_nothing() {
        let root = std::env::temp_dir().join(format!("desc-setup-cancel-{}", std::process::id()));
        let places = Places {
            data_dir: root.join("data"),
            start_menu_dir: root.join("StartMenu"),
            desktop_dir: root.join("Desktop"),
            reg_uninstall: r"Software\DescargadorSetupUnitTest\Uninstall".into(),
            reg_app: r"Software\DescargadorSetupUnitTest\App".into(),
            reg_run: r"Software\DescargadorSetupUnitTest\Run".into(),
            extension_dir: root.join("data").join("Downloader Pro Extension"),
        };
        let opts = Options { lang: Lang::En, dir: root.join("install"), desktop: true, start_menu: true, launch: false, browser: false, autostart: true };
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let progress = Progress::default();
            progress.cancel.store(true, Ordering::Relaxed);
            let o = install(&opts, &places, &progress);
            let recorded = progress.outcome.lock().unwrap().is_some();
            let _ = tx.send((o, recorded));
        });
        let (o, recorded) = rx.recv_timeout(std::time::Duration::from_secs(20)).expect("install() did not finish");
        assert!(!matches!(o, Outcome::Done { .. }), "{o:?}");
        assert!(recorded);
        assert!(!root.exists(), "a cancelled install left files behind");
    }
}

#[cfg(test)]
mod leftover_tests {
    use super::*;

    #[test]
    fn uninstall_finds_the_parts_of_unfinished_downloads_only() {
        let base = std::env::temp_dir().join(format!("dp-setup-leftovers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (data, files) = (base.join("data"), base.join("files"));
        std::fs::create_dir_all(&data).unwrap();
        std::fs::create_dir_all(&files).unwrap();
        for f in ["a.zip.part", "done.zip", "done.zip.part", "Clip.mp4", "Clip.f137.mp4.part", "Clip.mp4.ytdl", "Other.mp4.part"] {
            std::fs::write(files.join(f), b"x").unwrap();
        }
        let dir = files.display().to_string();
        let list = serde_json::json!({ "downloads": [
            { "file_name": "a.zip", "save_dir": dir, "status": "Paused", "yt_format": null },
            { "file_name": "done.zip", "save_dir": dir, "status": "Complete", "yt_format": null },
            { "file_name": "Clip.mp4", "save_dir": dir, "status": { "Error": "x" }, "yt_format": "bv*+ba" },
        ]});
        std::fs::write(data.join("datos.json"), list.to_string()).unwrap();
        let names: Vec<String> = leftovers(&data).iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["Clip.f137.mp4.part", "Clip.mp4.ytdl", "a.zip.part"]);
        let _ = std::fs::remove_dir_all(&base);
    }
}
