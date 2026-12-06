//! A tiny listener on this computer only (127.0.0.1) that receives the links
//! the browser extension sends. Web pages can't use it: requests must carry the
//! `X-Descargador` header and come from an extension (or no) origin.

use eframe::egui;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const PORT: u16 = 47321;

/// The port in use: `PORT`, or `DESCARGADOR_PORT` for tests (so a test copy
/// never meets the copy the person has open).
pub fn port() -> u16 {
    std::env::var("DESCARGADOR_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(PORT)
}

#[derive(Clone, Debug)]
pub struct Incoming {
    pub url: String,
    pub title: String,
    pub page: String,
    pub kind: String,
}

/// What the window and the listener share: when the extension last got in
/// touch (for the "browser connected" indicator) and the app's language and
/// theme (sent to the extension so it can follow them). Also the requests
/// from another copy of the app or the installer: show the window, or quit.
#[derive(Default)]
pub struct Bridge {
    last_contact: Mutex<Option<Instant>>,
    prefs: Mutex<(String, String)>,
    show: AtomicBool,
    quit: AtomicBool,
    /// The downloads in progress and the ones that ended during this run,
    /// as JSON for the extension (`GET /status`).
    status: Mutex<String>,
}

impl Bridge {
    pub fn new() -> Arc<Bridge> {
        Arc::new(Bridge::default())
    }
    pub fn set_prefs(&self, lang: &str, theme: &str) {
        *self.prefs.lock().unwrap() = (lang.to_string(), theme.to_string());
    }
    pub fn last_contact(&self) -> Option<Instant> {
        *self.last_contact.lock().unwrap()
    }
    /// Was the window asked to come forward since the last call?
    pub fn take_show(&self) -> bool {
        self.show.swap(false, Ordering::AcqRel)
    }
    /// Was the app asked to quit (by the installer) since the last call?
    pub fn take_quit(&self) -> bool {
        self.quit.swap(false, Ordering::AcqRel)
    }
    pub fn set_status(&self, json: String) {
        *self.status.lock().unwrap() = json;
    }
    fn touch(&self) {
        *self.last_contact.lock().unwrap() = Some(Instant::now());
    }
}

/// How long after its last message the extension still counts as connected.
/// It checks in whenever the browser is used (at most once a minute).
pub const CONTACT_WINDOW: Duration = Duration::from_secs(15 * 60);

pub fn start(ctx: egui::Context, bridge: Arc<Bridge>) -> Option<Receiver<Incoming>> {
    let listener = TcpListener::bind(("127.0.0.1", port())).ok()?;
    Some(serve(listener, ctx, bridge))
}

fn serve(listener: TcpListener, ctx: egui::Context, bridge: Arc<Bridge>) -> Receiver<Incoming> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let tx = tx.clone();
            let ctx = ctx.clone();
            let bridge = bridge.clone();
            std::thread::spawn(move || handle(stream, &tx, &ctx, &bridge));
        }
    });
    rx
}

fn respond(s: &mut TcpStream, code: u16, body: &str) {
    let reason = match code {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        _ => "Not Found",
    };
    let _ = write!(
        s,
        "HTTP/1.1 {code} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}

fn handle(mut s: TcpStream, tx: &Sender<Incoming>, ctx: &egui::Context, bridge: &Bridge) {
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        match s.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        if buf.len() > 64 * 1024 {
            return respond(&mut s, 400, "{}");
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let mut lines = head.lines();
    let first = lines.next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("");
    let mut len = 0usize;
    let mut marked = false;
    let mut origin = String::new();
    for l in lines {
        if let Some((k, v)) = l.split_once(':') {
            match k.trim().to_ascii_lowercase().as_str() {
                "content-length" => len = v.trim().parse().unwrap_or(0),
                "x-descargador" => marked = true,
                "origin" => origin = v.trim().to_ascii_lowercase(),
                _ => {}
            }
        }
    }
    let from_extension = origin.is_empty()
        || origin.starts_with("chrome-extension://")
        || origin.starts_with("moz-extension://")
        || origin.starts_with("extension://");
    match (method, path) {
        ("GET", "/ping") => {
            // The extension marks its check-ins; a bare ping (old extension,
            // other tools) is answered but doesn't count as a connection.
            if marked && from_extension {
                let first = bridge.last_contact().is_none();
                bridge.touch();
                if first {
                    ctx.request_repaint();
                }
            }
            let (lang, theme) = bridge.prefs.lock().unwrap().clone();
            let body = serde_json::json!({
                "app": "Descargador",
                "ok": true,
                "version": env!("CARGO_PKG_VERSION"),
                "lang": lang,
                "theme": theme,
            });
            respond(&mut s, 200, &body.to_string())
        }
        ("POST", "/add") => {
            if !marked || !from_extension || len > 64 * 1024 {
                return respond(&mut s, 403, r#"{"ok":false}"#);
            }
            let mut body = buf[head_end..].to_vec();
            while body.len() < len {
                match s.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => body.extend_from_slice(&chunk[..n]),
                }
            }
            let v: serde_json::Value = match serde_json::from_slice(&body) {
                Ok(v) => v,
                Err(_) => return respond(&mut s, 400, r#"{"ok":false}"#),
            };
            let text = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
            let url = text("url");
            if !(url.starts_with("http://") || url.starts_with("https://")) {
                return respond(&mut s, 400, r#"{"ok":false}"#);
            }
            bridge.touch();
            let _ = tx.send(Incoming { url, title: text("title"), page: text("page"), kind: text("type") });
            ctx.request_repaint();
            respond(&mut s, 200, r#"{"ok":true}"#);
        }
        // The extension shows how far the downloads have got. Same rules as
        // /add, so a web page can't read the list.
        ("GET", "/status") => {
            if !marked || !from_extension {
                return respond(&mut s, 403, r#"{"ok":false}"#);
            }
            let body = bridge.status.lock().unwrap().clone();
            respond(&mut s, 200, if body.is_empty() { r#"{"downloads":[]}"# } else { &body })
        }
        // Another copy of the app (started a second time) or the installer.
        // Same rules as /add: marked, and not from a web page.
        ("GET", "/show") | ("GET", "/quit") => {
            if !marked || !from_extension {
                return respond(&mut s, 403, r#"{"ok":false}"#);
            }
            let flag = if path == "/show" { &bridge.show } else { &bridge.quit };
            flag.store(true, Ordering::Release);
            ctx.request_repaint();
            respond(&mut s, 200, r#"{"ok":true}"#);
        }
        _ => respond(&mut s, 404, r#"{"ok":false}"#),
    }
}

/// The extension's files, kept inside the program and written to a folder the
/// person can load in the browser ("Load unpacked").
const FILES: [(&str, &[u8]); 21] = [
    ("manifest.json", include_bytes!("../extension/manifest.json")),
    ("background.js", include_bytes!("../extension/background.js")),
    ("content.js", include_bytes!("../extension/content.js")),
    ("i18n.js", include_bytes!("../extension/i18n.js")),
    ("icons.js", include_bytes!("../extension/icons.js")),
    ("ui.css", include_bytes!("../extension/ui.css")),
    ("popup.html", include_bytes!("../extension/popup.html")),
    ("popup.js", include_bytes!("../extension/popup.js")),
    ("options.html", include_bytes!("../extension/options.html")),
    ("options.js", include_bytes!("../extension/options.js")),
    ("README.txt", include_bytes!("../extension/README.txt")),
    ("_locales/en/messages.json", include_bytes!("../extension/_locales/en/messages.json")),
    ("_locales/es/messages.json", include_bytes!("../extension/_locales/es/messages.json")),
    ("icons/logo16.png", include_bytes!("../extension/icons/logo16.png")),
    ("icons/logo32.png", include_bytes!("../extension/icons/logo32.png")),
    ("icons/logo48.png", include_bytes!("../extension/icons/logo48.png")),
    ("icons/logo128.png", include_bytes!("../extension/icons/logo128.png")),
    ("fonts/Inter-Regular.ttf", crate::theme::INTER_REGULAR),
    ("fonts/Inter-SemiBold.ttf", crate::theme::INTER_SEMIBOLD),
    ("fonts/LICENSE-Inter-OFL.txt", include_bytes!("../assets/fonts/LICENSE-Inter-OFL.txt")),
    ("LICENSE-reicon.txt", include_bytes!("../assets/icons/LICENSE-reicon.txt")),
];

/// Files older versions wrote that are no longer part of the extension.
const OBSOLETE: [&str; 2] = ["LEEME.txt", "LICENCIA-iconos-reicon.txt"];

/// `%APPDATA%\Downloader Pro\Extension`: the folder the person loads in the
/// browser, named after the app. (With a test data folder, inside it.)
pub fn extension_dir() -> PathBuf {
    if std::env::var_os("DESCARGADOR_DATA_DIR").is_some_and(|d| !d.is_empty()) {
        return crate::model::data_dir().join("Downloader Pro Extension");
    }
    match std::env::var_os("APPDATA") {
        Some(a) => PathBuf::from(a).join("Downloader Pro").join("Extension"),
        None => crate::model::data_dir().join("Downloader Pro Extension"),
    }
}

/// Where versions before 1.3 put it. A browser may still have it loaded from
/// there, so it is kept up to date while it exists (never created again).
fn legacy_extension_dir() -> PathBuf {
    crate::model::data_dir().join("extension-navegador")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(port: u16, req: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.write_all(req.as_bytes()).unwrap();
        let mut out = String::new();
        let _ = s.read_to_string(&mut out);
        out
    }

    fn post(origin: &str, marked: bool, body: &str) -> String {
        format!(
            "POST /add HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\n{}{}Content-Length: {}\r\n\r\n{}",
            if origin.is_empty() { String::new() } else { format!("Origin: {origin}\r\n") },
            if marked { "X-Descargador: 1\r\n" } else { "" },
            body.len(),
            body
        )
    }

    #[test]
    fn receives_links_only_from_the_extension() {
        let l = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = l.local_addr().unwrap().port();
        let bridge = Bridge::new();
        bridge.set_prefs("es", "dark");
        let rx = serve(l, egui::Context::default(), bridge.clone());
        let pong = ask(port, "GET /ping HTTP/1.1\r\n\r\n");
        assert!(pong.starts_with("HTTP/1.1 200"));
        // The ping tells the extension the app's language and theme…
        assert!(pong.contains(r#""lang":"es""#) && pong.contains(r#""theme":"dark""#), "{pong}");
        // …but a bare ping is not the extension checking in.
        assert!(bridge.last_contact().is_none());
        let marked = "GET /ping HTTP/1.1\r\nOrigin: chrome-extension://abc\r\nX-Descargador: 1\r\n\r\n";
        assert!(ask(port, marked).starts_with("HTTP/1.1 200"));
        assert!(bridge.last_contact().is_some());
        let body = r#"{"url":"https://x.org/v.mp4","title":"Mi vídeo","page":"https://x.org/","type":"video/mp4"}"#;
        assert!(ask(port, &post("chrome-extension://abc", true, body)).starts_with("HTTP/1.1 200"));
        let got = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(got.url, "https://x.org/v.mp4");
        assert_eq!(got.title, "Mi vídeo");
        // A web page can't send links, nor a request without the mark.
        assert!(ask(port, &post("https://malicioso.example", true, body)).starts_with("HTTP/1.1 403"));
        assert!(ask(port, &post("chrome-extension://abc", false, body)).starts_with("HTTP/1.1 403"));
        assert!(ask(port, &post("", true, r#"{"url":"file:///c:/x"}"#)).starts_with("HTTP/1.1 400"));
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
        // A page can't pretend to be the extension checking in.
        let b2 = Bridge::new();
        let l2 = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let p2 = l2.local_addr().unwrap().port();
        let _rx2 = serve(l2, egui::Context::default(), b2.clone());
        ask(p2, "GET /ping HTTP/1.1\r\nOrigin: https://malicioso.example\r\nX-Descargador: 1\r\n\r\n");
        assert!(b2.last_contact().is_none());
        // Show and quit: only with the mark and never from a web page.
        assert!(ask(port, "GET /show HTTP/1.1\r\nOrigin: https://malicioso.example\r\nX-Descargador: 1\r\n\r\n").starts_with("HTTP/1.1 403"));
        assert!(ask(port, "GET /quit HTTP/1.1\r\n\r\n").starts_with("HTTP/1.1 403"));
        assert!(!bridge.take_show() && !bridge.take_quit());
        assert!(ask(port, "GET /show HTTP/1.1\r\nX-Descargador: 1\r\n\r\n").starts_with("HTTP/1.1 200"));
        assert!(bridge.take_show() && !bridge.take_show());
        assert!(ask(port, "GET /quit HTTP/1.1\r\nX-Descargador: 1\r\n\r\n").starts_with("HTTP/1.1 200"));
        assert!(bridge.take_quit());
    }

    #[test]
    fn extension_files_are_complete() {
        let names: Vec<&str> = FILES.iter().map(|f| f.0).collect();
        let manifest: serde_json::Value = serde_json::from_slice(FILES[0].1).unwrap();
        assert_eq!(manifest["default_locale"], "en");
        // Everything the manifest and pages refer to is shipped.
        for needed in ["popup.html", "options.html", "background.js", "content.js", "i18n.js", "icons.js", "ui.css"] {
            assert!(names.contains(&needed), "{needed}");
        }
        for (_, bytes) in FILES.iter().filter(|f| f.0.ends_with(".json")) {
            serde_json::from_slice::<serde_json::Value>(bytes).unwrap();
        }
    }
}

pub fn write_extension() -> std::io::Result<PathBuf> {
    let legacy = legacy_extension_dir();
    if legacy.join("manifest.json").exists() {
        let _ = write_extension_to(&legacy);
    }
    let dir = extension_dir();
    write_extension_to(&dir)?;
    Ok(dir)
}

fn write_extension_to(dir: &std::path::Path) -> std::io::Result<()> {
    for (name, bytes) in FILES {
        let p = dir.join(name);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if std::fs::read(&p).ok().as_deref() != Some(bytes) {
            std::fs::write(&p, bytes)?;
        }
    }
    for name in OBSOLETE {
        let _ = std::fs::remove_file(dir.join(name));
    }
    Ok(())
}
