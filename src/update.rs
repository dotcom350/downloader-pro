//! Updates from the public repository's releases on GitHub: checks for a newer
//! version, downloads its installer in the background, checks its SHA-256
//! against the one GitHub publishes, and runs it silently. The installer asks
//! this app to quit, updates it and opens it again.

use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The public repository (source code and releases).
pub const REPO: &str = "dotcom350/downloader-pro";
pub const REPO_URL: &str = "https://github.com/dotcom350/downloader-pro";
pub const RELEASES_URL: &str = "https://github.com/dotcom350/downloader-pro/releases";
pub const WEBSITE_URL: &str = "https://1link.fit/portfolio";
pub const DONATE_URL: &str = "https://1link.fit/donate";

/// How often a running app looks again.
pub const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub notes: String,
    pub page: String,
    pub asset_url: String,
    pub asset_name: String,
    pub size: u64,
    /// Lower-case hex SHA-256 of the installer, as published with the release.
    pub sha256: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub enum State {
    #[default]
    Idle,
    Checking,
    UpToDate,
    /// A newer version; its installer is being downloaded.
    Downloading { release: Release, got: u64 },
    /// Downloaded and verified: ready to install.
    Ready { release: Release, installer: PathBuf },
    /// A newer version that can't be installed from here (not installed with
    /// the installer, or no checksum published): offer the release page.
    Manual { release: Release },
    Failed(String),
}

pub type Shared = Arc<Mutex<State>>;

fn api_url() -> String {
    // Tests point this at a local server.
    std::env::var("DESCARGADOR_UPDATE_URL")
        .ok()
        .filter(|u| !u.is_empty())
        .unwrap_or_else(|| format!("https://api.github.com/repos/{REPO}/releases/latest"))
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(20))
        .timeout_read(Duration::from_secs(60))
        .redirects(10)
        .user_agent(concat!("DownloaderPro-Updater/", env!("CARGO_PKG_VERSION")))
        .build()
}

/// `1.10.0` > `1.9.3`; a leading `v` is ignored.
pub fn newer(candidate: &str, current: &str) -> bool {
    let parse = |v: &str| -> Vec<u64> {
        v.trim().trim_start_matches(['v', 'V']).split(['.', '-', '+']).take(3).map(|p| p.parse().unwrap_or(0)).collect()
    };
    let (mut a, mut b) = (parse(candidate), parse(current));
    a.resize(3, 0);
    b.resize(3, 0);
    a > b
}

/// Reads GitHub's "latest release" answer.
pub fn parse_release(json: &serde_json::Value) -> Option<Release> {
    let tag = json.get("tag_name")?.as_str()?;
    let assets = json.get("assets")?.as_array()?;
    let installer = assets.iter().find(|a| {
        let n = a.get("name").and_then(|n| n.as_str()).unwrap_or("");
        n.starts_with("Downloader-Pro-Setup-") && n.to_ascii_lowercase().ends_with(".exe")
    })?;
    let name = installer.get("name")?.as_str()?.to_string();
    let sha256 = installer
        .get("digest")
        .and_then(|d| d.as_str())
        .and_then(|d| d.strip_prefix("sha256:"))
        .map(|h| h.to_ascii_lowercase())
        .filter(|h| h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit()));
    Some(Release {
        version: tag.trim_start_matches(['v', 'V']).to_string(),
        notes: json.get("body").and_then(|b| b.as_str()).unwrap_or("").trim().to_string(),
        page: json.get("html_url").and_then(|b| b.as_str()).unwrap_or(RELEASES_URL).to_string(),
        asset_url: installer.get("browser_download_url")?.as_str()?.to_string(),
        asset_name: name,
        size: installer.get("size").and_then(|s| s.as_u64()).unwrap_or(0),
        sha256,
    })
}

/// When the release has no digest, its `SHA256SUMS.txt` (if any) gives it.
fn sum_from_file(json: &serde_json::Value, name: &str) -> Option<String> {
    let sums = json.get("assets")?.as_array()?.iter().find(|a| a.get("name").and_then(|n| n.as_str()) == Some("SHA256SUMS.txt"))?;
    let url = sums.get("browser_download_url")?.as_str()?;
    let text = agent().get(url).call().ok()?.into_string().ok()?;
    text.lines().find_map(|l| {
        let mut parts = l.split_whitespace();
        let hash = parts.next()?;
        let file = parts.next()?.trim_start_matches('*');
        (file == name && hash.len() == 64).then(|| hash.to_ascii_lowercase())
    })
}

/// Asks GitHub for the latest release. `Ok(None)`: this version is current.
pub fn check() -> Result<Option<Release>, String> {
    let r = agent()
        .get(&api_url())
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| crate::engine::http_error(&e))?;
    let body = r.into_string().map_err(|e| e.to_string())?;
    let json: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let Some(mut rel) = parse_release(&json) else { return Ok(None) };
    if !newer(&rel.version, env!("CARGO_PKG_VERSION")) {
        return Ok(None);
    }
    if rel.sha256.is_none() {
        rel.sha256 = sum_from_file(&json, &rel.asset_name);
    }
    Ok(Some(rel))
}

pub fn updates_dir() -> PathBuf {
    crate::model::data_dir().join("updates")
}

fn marker() -> PathBuf {
    updates_dir().join("updating.txt")
}

/// The folder the installer put this program in, if this copy is that one
/// (a copy run from elsewhere can't update itself).
pub fn installed_here() -> bool {
    let Some(dir) = crate::desktop::installed_dir() else { return false };
    let Ok(me) = std::env::current_exe() else { return false };
    let same = |a: &Path, b: &Path| match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    };
    me.parent().is_some_and(|p| same(p, &dir))
}

/// Checks, and if there is a newer version downloads and verifies its
/// installer. Runs on its own thread; `state` shows how it goes.
pub fn check_and_download(state: Shared, ctx: eframe::egui::Context) {
    *state.lock().unwrap() = State::Checking;
    ctx.request_repaint();
    std::thread::spawn(move || {
        let set = |s: State| {
            *state.lock().unwrap() = s;
            ctx.request_repaint();
        };
        let rel = match check() {
            Ok(None) => return set(State::UpToDate),
            Ok(Some(r)) => r,
            Err(e) => return set(State::Failed(e)),
        };
        if !installed_here() || rel.sha256.is_none() {
            return set(State::Manual { release: rel });
        }
        let dir = updates_dir();
        let dest = dir.join(&rel.asset_name);
        // Already downloaded earlier (and still intact)?
        if sha256_of(&dest).as_deref() == rel.sha256.as_deref() {
            return set(State::Ready { release: rel, installer: dest });
        }
        set(State::Downloading { release: rel.clone(), got: 0 });
        let res = (|| -> Result<(), String> {
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            // Older installers left behind.
            for e in std::fs::read_dir(&dir).map_err(|e| e.to_string())?.flatten() {
                if e.file_name().to_string_lossy().starts_with("Downloader-Pro-Setup-") {
                    let _ = std::fs::remove_file(e.path());
                }
            }
            let r = agent().get(&rel.asset_url).call().map_err(|e| crate::engine::http_error(&e))?;
            let tmp = dest.with_extension("part");
            let mut f = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
            let mut reader = r.into_reader();
            let mut hasher = Sha256::new();
            let mut buf = vec![0u8; 64 * 1024];
            let mut got = 0u64;
            loop {
                let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                hasher.update(&buf[..n]);
                f.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                got += n as u64;
                if let State::Downloading { got: g, .. } = &mut *state.lock().unwrap() {
                    *g = got;
                }
                ctx.request_repaint();
            }
            f.sync_all().map_err(|e| e.to_string())?;
            drop(f);
            let hex = hex(&hasher.finalize());
            if Some(hex.as_str()) != rel.sha256.as_deref() {
                let _ = std::fs::remove_file(&tmp);
                return Err(crate::i18n::t("update.bad_checksum").to_string());
            }
            std::fs::rename(&tmp, &dest).map_err(|e| e.to_string())
        })();
        match res {
            Ok(()) => set(State::Ready { release: rel, installer: dest }),
            Err(e) => set(State::Failed(e)),
        }
    });
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn sha256_of(path: &Path) -> Option<String> {
    let mut f = std::fs::File::open(path).ok()?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Some(hex(&h.finalize()))
}

/// Runs the downloaded installer silently. It keeps the current options,
/// asks this app to quit, updates it and opens it again (with its window if
/// `show` is set, otherwise in the background).
pub fn install(installer: &Path, version: &str, show: bool) -> Result<(), String> {
    let _ = std::fs::write(marker(), version);
    let log = updates_dir().join("update.log");
    let mut cmd = std::process::Command::new(installer);
    cmd.arg("--silent").arg("--update").arg("--log").arg(&log);
    if show {
        cmd.arg("--launch");
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    cmd.spawn().map(|_| ()).map_err(|e| {
        let _ = std::fs::remove_file(marker());
        e.to_string()
    })
}

/// After an update the app starts again: did it work? `Some(Ok(v))` updated
/// to `v`; `Some(Err(v))` the update to `v` didn't install. Cleans up.
pub fn finished_update() -> Option<Result<String, String>> {
    let target = std::fs::read_to_string(marker()).ok()?.trim().to_string();
    let _ = std::fs::remove_file(marker());
    let current = env!("CARGO_PKG_VERSION");
    if !newer(&target, current) {
        // Installed: the installer is no longer needed.
        if let Ok(entries) = std::fs::read_dir(updates_dir()) {
            for e in entries.flatten() {
                if e.file_name().to_string_lossy().starts_with("Downloader-Pro-Setup-") {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        Some(Ok(current.to_string()))
    } else {
        Some(Err(target))
    }
}

/// Opens a web page in the default browser.
pub fn open_url(url: &str) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer").arg(url).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(url).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

/// The language a notes heading names ("## Español", "## English", "### ES"...).
fn heading_lang(line: &str) -> Option<crate::i18n::Lang> {
    use crate::i18n::Lang;
    let t = line.trim();
    if !t.starts_with('#') {
        return None;
    }
    let name = t.trim_start_matches('#').trim().trim_end_matches(':').to_lowercase();
    match name.as_str() {
        "español" | "espanol" | "spanish" | "es" => Some(Lang::Es),
        "english" | "inglés" | "ingles" | "en" => Some(Lang::En),
        _ => None,
    }
}

/// The part of the release notes written in `lang`. Notes are split by
/// headings such as "## Español" and "## English"; notes without them (or
/// without that language) are shown whole.
pub fn notes_for(notes: &str, lang: crate::i18n::Lang) -> String {
    let mut sections: Vec<(crate::i18n::Lang, Vec<&str>)> = Vec::new();
    let mut before: Vec<&str> = Vec::new();
    for line in notes.lines() {
        if let Some(l) = heading_lang(line) {
            sections.push((l, Vec::new()));
        } else if let Some(last) = sections.last_mut() {
            last.1.push(line);
        } else {
            before.push(line);
        }
    }
    let pick = sections
        .iter()
        .find(|(l, _)| *l == lang)
        .or_else(|| sections.iter().find(|(l, _)| *l == crate::i18n::Lang::En))
        .or(sections.first());
    match pick {
        Some((_, lines)) => {
            let mut all: Vec<&str> = before;
            all.extend(lines.iter().copied());
            all.join("\n").trim().to_string()
        }
        None => notes.trim().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number() {
        assert!(newer("1.10.0", "1.9.3"));
        assert!(newer("v1.3.0", "1.2.0"));
        assert!(!newer("1.2.0", "1.2.0"));
        assert!(!newer("1.1.9", "1.2.0"));
        assert!(newer("2", "1.9.9"));
    }

    #[test]
    fn notes_follow_the_language() {
        use crate::i18n::Lang;
        let body = "## Español\r\n- Nuevo: algo\r\n- Corregido: otra cosa\r\n\r\n## English\r\n- New: something\r\n- Fixed: another thing";
        assert_eq!(notes_for(body, Lang::Es), "- Nuevo: algo\n- Corregido: otra cosa");
        assert_eq!(notes_for(body, Lang::En), "- New: something\n- Fixed: another thing");
        // Without language headings the notes are shown as they are.
        assert_eq!(notes_for("- Fixes\n- More", Lang::Es), "- Fixes\n- More");
        // Only one language written: that one, whatever the app's language.
        assert_eq!(notes_for("### English\n- New", Lang::Es), "- New");
    }

    #[test]
    fn reads_githubs_release_answer() {
        let json = serde_json::json!({
            "tag_name": "v1.4.0",
            "html_url": "https://github.com/dotcom350/downloader-pro/releases/tag/v1.4.0",
            "body": "Fixes",
            "assets": [
                {"name": "SHA256SUMS.txt", "browser_download_url": "https://x/s", "size": 10},
                {"name": "Downloader-Pro-Setup-1.4.0.exe", "browser_download_url": "https://x/setup.exe", "size": 2000,
                 "digest": "sha256:ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef0123456789"}
            ]
        });
        let r = parse_release(&json).unwrap();
        assert_eq!(r.version, "1.4.0");
        assert_eq!(r.asset_url, "https://x/setup.exe");
        assert_eq!(r.sha256.as_deref(), Some("abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789"));
        // No installer in the release: nothing to offer.
        assert!(parse_release(&serde_json::json!({"tag_name": "v9", "assets": []})).is_none());
    }
}
