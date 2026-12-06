//! English and Spanish text.
//!
//! All words shown by the app live in `locales/en.json` and `locales/es.json`
//! under stable keys. Keys name the *context*, not the English word, so one
//! English word can map to different Spanish forms (for example
//! `nav.completed` → "Terminadas", `filter.completed` → "Completadas" and
//! `status.completed` → "Completada").
//!
//! Text made far from the window (download errors, connection states) is
//! stored as a *message* ([`msg`]) — a key plus arguments — and turned into
//! words only when drawn ([`render`]), so it follows a language change.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt::Display;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Lang {
    #[serde(rename = "en")]
    En,
    #[serde(rename = "es")]
    Es,
}

impl Lang {
    pub const ALL: [Lang; 2] = [Lang::En, Lang::Es];

    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Es => "es",
        }
    }

    /// The language's own name, shown in pickers in every language.
    pub fn native_name(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::Es => "Español",
        }
    }

    /// Accepts "en", "es", "es-ES", "en_US"…; anything else is unsupported.
    pub fn from_code(code: &str) -> Option<Lang> {
        let c = code.trim().to_ascii_lowercase();
        if c == "en" || c.starts_with("en-") || c.starts_with("en_") {
            Some(Lang::En)
        } else if c == "es" || c.starts_with("es-") || c.starts_with("es_") {
            Some(Lang::Es)
        } else {
            None
        }
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn set_lang(l: Lang) {
    CURRENT.store(l as u8, Ordering::Relaxed);
}

pub fn lang() -> Lang {
    if CURRENT.load(Ordering::Relaxed) == Lang::Es as u8 {
        Lang::Es
    } else {
        Lang::En
    }
}

pub const EN_JSON: &str = include_str!("../locales/en.json");
pub const ES_JSON: &str = include_str!("../locales/es.json");

fn tables() -> &'static [HashMap<String, String>; 2] {
    static T: OnceLock<[HashMap<String, String>; 2]> = OnceLock::new();
    T.get_or_init(|| {
        let parse = |s: &str| -> HashMap<String, String> { serde_json::from_str(s).expect("locale file is valid JSON") };
        [parse(EN_JSON), parse(ES_JSON)]
    })
}

/// The text for `key` in the current language (English if missing).
pub fn t(key: &str) -> &'static str {
    t_in(lang(), key)
}

pub fn t_in(l: Lang, key: &str) -> &'static str {
    let tabs = tables();
    tabs[l as usize]
        .get(key)
        .or_else(|| tabs[Lang::En as usize].get(key))
        .map(|s| s.as_str())
        .unwrap_or("")
}

/// Fills `{name}` placeholders.
pub fn fill(template: &str, args: &[(&str, &dyn Display)]) -> String {
    let mut out = template.to_string();
    for (name, value) in args {
        out = out.replace(&format!("{{{name}}}"), &value.to_string());
    }
    out
}

/// `tf!("key", name = value, …)`: text with placeholders filled in.
macro_rules! tf {
    ($key:literal $(, $name:ident = $val:expr)* $(,)?) => {
        $crate::i18n::fill($crate::i18n::t($key), &[$((stringify!($name), &$val as &dyn std::fmt::Display)),*])
    };
}
pub(crate) use tf;

/// Plural text: uses `key.one` for 1 and `key.other` otherwise, with `{n}`.
pub fn tn(key: &str, n: u64) -> String {
    let form = if n == 1 { format!("{key}.one") } else { format!("{key}.other") };
    fill(t(&form), &[("n", &fmt_int(n))])
}

const MSG: char = '\u{1}';
const SEP: char = '\u{1f}';

/// A message to be put into words later: `key` plus positional arguments
/// `{0}`, `{1}`… Raw technical details (server errors, codes) go in as
/// arguments untouched.
pub fn msg(key: &str, args: &[&str]) -> String {
    let mut s = String::with_capacity(key.len() + 2);
    s.push(MSG);
    s.push_str(key);
    for a in args {
        s.push(SEP);
        // A message may carry another message as an argument (one level).
        s.push_str(&a.replace(MSG, "\u{1d}").replace(SEP, "\u{1e}"));
    }
    s
}

/// Words for a stored message, in the current language. Text that isn't a
/// message (for example saved by an older version) is shown as it is.
pub fn render(s: &str) -> String {
    let Some(rest) = s.strip_prefix(MSG) else { return s.to_string() };
    let mut parts = rest.split(SEP);
    let key = parts.next().unwrap_or("");
    let mut out = t(key).to_string();
    if out.is_empty() {
        out = key.to_string();
    }
    for (i, a) in parts.enumerate() {
        let inner = a.replace('\u{1d}', &MSG.to_string()).replace('\u{1e}', &SEP.to_string());
        out = out.replace(&format!("{{{i}}}"), &render(&inner));
    }
    out
}

// ---------------------------------------------------------------- numbers

fn group(int_part: &str, sep: char, min_digits: usize) -> String {
    let neg = int_part.starts_with('-');
    let digits = int_part.trim_start_matches('-');
    if digits.len() < min_digits {
        return int_part.to_string();
    }
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(sep);
        }
        out.push(ch);
    }
    if neg {
        format!("-{out}")
    } else {
        out
    }
}

/// A number with `decimals` places, using the language's separators:
/// 1,234.5 in English, 1234,5 / 12.345,5 in Spanish.
pub fn fmt_num(v: f64, decimals: usize) -> String {
    let s = format!("{v:.decimals$}");
    let (int_part, frac) = s.split_once('.').map(|(a, b)| (a.to_string(), Some(b.to_string()))).unwrap_or((s.clone(), None));
    let (dec, grp, min) = match lang() {
        Lang::En => ('.', ',', 4),
        Lang::Es => (',', '.', 5),
    };
    let mut out = group(&int_part, grp, min);
    if let Some(f) = frac {
        out.push(dec);
        out.push_str(&f);
    }
    out
}

pub fn fmt_int(n: u64) -> String {
    fmt_num(n as f64, 0)
}

pub fn fmt_percent(frac: f64, decimals: usize) -> String {
    fill(t("fmt.percent"), &[("n", &fmt_num(frac * 100.0, decimals))])
}

// ---------------------------------------------------------------- dates

/// The way the app has always stored times ("dd/mm/yyyy hh:mm").
pub const STORED_FORMAT: &str = "%d/%m/%Y %H:%M";

fn month_short(m: u32) -> &'static str {
    const EN: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    const ES: [&str; 12] = ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic"];
    let i = (m.clamp(1, 12) - 1) as usize;
    match lang() {
        Lang::En => EN[i],
        Lang::Es => ES[i],
    }
}

fn month_long(m: u32) -> &'static str {
    const EN: [&str; 12] =
        ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    const ES: [&str; 12] =
        ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"];
    let i = (m.clamp(1, 12) - 1) as usize;
    match lang() {
        Lang::En => EN[i],
        Lang::Es => ES[i],
    }
}

/// Short date and time for lists: "Dec 4 · 10:28" / "04 dic · 10:28"; the
/// year is added when it isn't the current one.
pub fn fmt_stamp(stored: &str) -> String {
    use chrono::Datelike;
    let Ok(dt) = chrono::NaiveDateTime::parse_from_str(stored.trim(), STORED_FORMAT) else { return stored.to_string() };
    let this_year = chrono::Local::now().year();
    let time = dt.format("%H:%M").to_string();
    let (d, m, y) = (dt.day(), dt.month(), dt.year());
    match (lang(), y == this_year) {
        (Lang::En, true) => format!("{} {d} · {time}", month_short(m)),
        (Lang::En, false) => format!("{} {d}, {y} · {time}", month_short(m)),
        (Lang::Es, true) => format!("{d:02} {} · {time}", month_short(m)),
        (Lang::Es, false) => format!("{d:02} {} {y} · {time}", month_short(m)),
    }
}

/// Full date and time: "December 4, 2026, 10:28" / "4 de diciembre de 2026, 10:28".
pub fn fmt_stamp_long(stored: &str) -> String {
    use chrono::Datelike;
    let Ok(dt) = chrono::NaiveDateTime::parse_from_str(stored.trim(), STORED_FORMAT) else { return stored.to_string() };
    let time = dt.format("%H:%M").to_string();
    match lang() {
        Lang::En => format!("{} {}, {}, {time}", month_long(dt.month()), dt.day(), dt.year()),
        Lang::Es => format!("{} de {} de {}, {time}", dt.day(), month_long(dt.month()), dt.year()),
    }
}

// ---------------------------------------------------------------- system language

/// Windows' display language if it is one we have, else English.
pub fn detect_system() -> Lang {
    if let Ok(v) = std::env::var("DESCARGADOR_LANG") {
        if let Some(l) = Lang::from_code(&v) {
            return l;
        }
    }
    #[cfg(windows)]
    {
        extern "system" {
            fn GetUserDefaultUILanguage() -> u16;
        }
        // SAFETY: no arguments, returns a LANGID.
        let id = unsafe { GetUserDefaultUILanguage() };
        const LANG_SPANISH: u16 = 0x0A;
        if id & 0x3FF == LANG_SPANISH {
            return Lang::Es;
        }
        Lang::En
    }
    #[cfg(not(windows))]
    {
        std::env::var("LANG").ok().and_then(|v| Lang::from_code(&v[..2.min(v.len())])).unwrap_or(Lang::En)
    }
}

/// Tests that switch the language take this first (tests run in parallel).
#[cfg(test)]
pub fn test_lock() -> std::sync::MutexGuard<'static, ()> {
    static L: std::sync::Mutex<()> = std::sync::Mutex::new(());
    L.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn keys(json: &str) -> BTreeSet<String> {
        let m: HashMap<String, String> = serde_json::from_str(json).unwrap();
        m.into_keys().collect()
    }

    fn placeholders(s: &str) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let mut rest = s;
        while let Some(i) = rest.find('{') {
            if let Some(j) = rest[i..].find('}') {
                out.insert(rest[i..i + j + 1].to_string());
                rest = &rest[i + j + 1..];
            } else {
                break;
            }
        }
        out
    }

    #[test]
    fn both_languages_have_the_same_keys_and_placeholders() {
        let en: HashMap<String, String> = serde_json::from_str(EN_JSON).unwrap();
        let es: HashMap<String, String> = serde_json::from_str(ES_JSON).unwrap();
        let (ke, ks) = (keys(EN_JSON), keys(ES_JSON));
        let only_en: Vec<_> = ke.difference(&ks).collect();
        let only_es: Vec<_> = ks.difference(&ke).collect();
        assert!(only_en.is_empty(), "missing in es.json: {only_en:?}");
        assert!(only_es.is_empty(), "missing in en.json: {only_es:?}");
        for (k, v) in &en {
            assert!(!v.trim().is_empty(), "empty English text for {k}");
            assert!(!es[k].trim().is_empty(), "empty Spanish text for {k}");
            assert_eq!(placeholders(v), placeholders(&es[k]), "placeholders differ for {k}");
        }
    }

    /// Every key the code asks for exists (scans the sources for t("…"),
    /// tf!("…"), tn("…") and msg("…")).
    #[test]
    fn every_key_used_in_the_code_exists() {
        let en = keys(EN_JSON);
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut missing = vec![];
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            let src = std::fs::read_to_string(&path).unwrap();
            for pat in ["t(\"", "tf!(\"", "tn(\"", "msg(\"", "t_in(l, \""] {
                let mut rest = src.as_str();
                while let Some(i) = rest.find(pat) {
                    let after = &rest[i + pat.len()..];
                    let end = after.find('"').unwrap();
                    let key = &after[..end];
                    let plural = pat == "tn(\"";
                    let ok = if plural {
                        en.contains(&format!("{key}.one")) && en.contains(&format!("{key}.other"))
                    } else {
                        en.contains(key)
                    };
                    let looks_like_key = key.contains('.') && key.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '.');
                    if looks_like_key && !ok {
                        missing.push(format!("{}: {key}", path.file_name().unwrap().to_string_lossy()));
                    }
                    rest = &after[end..];
                }
            }
        }
        assert!(missing.is_empty(), "keys missing from locales: {missing:#?}");
    }

    #[test]
    fn numbers_and_plurals_follow_the_language() {
        let _g = test_lock();
        set_lang(Lang::Es);
        assert_eq!(fmt_num(2.99, 2), "2,99");
        assert_eq!(fmt_num(12345.5, 1), "12.345,5");
        assert_eq!(fmt_num(1234.0, 0), "1234");
        assert_eq!(tn("stats.files", 1), "1 archivo");
        assert_eq!(tn("stats.files", 3), "3 archivos");
        set_lang(Lang::En);
        assert_eq!(fmt_num(2.99, 2), "2.99");
        assert_eq!(fmt_num(1234.0, 0), "1,234");
        assert_eq!(tn("stats.files", 1), "1 file");
        assert_eq!(tn("stats.files", 0), "0 files");
    }

    #[test]
    fn messages_render_in_the_current_language() {
        let _g = test_lock();
        let m = msg("err.http_status", &["404"]);
        set_lang(Lang::En);
        assert!(render(&m).contains("404"));
        let en = render(&m);
        set_lang(Lang::Es);
        assert!(render(&m).contains("404"));
        assert_ne!(render(&m), en);
        assert_eq!(render("texto antiguo"), "texto antiguo");
        // A message inside a message.
        let outer = msg("err.playlist_read", &[&msg("err.http_status", &["403"])]);
        set_lang(Lang::En);
        let r = render(&outer);
        assert!(r.contains("403") && !r.contains('\u{1}') && !r.contains('\u{1f}'), "{r}");
        set_lang(Lang::En);
    }

    #[test]
    fn dates_are_localised() {
        let _g = test_lock();
        set_lang(Lang::Es);
        let y = chrono::Local::now().format("%Y").to_string();
        assert_eq!(fmt_stamp(&format!("04/12/{y} 10:28")), "04 dic · 10:28");
        set_lang(Lang::En);
        assert_eq!(fmt_stamp(&format!("04/12/{y} 10:28")), "Dec 4 · 10:28");
        assert_eq!(fmt_stamp("04/12/2001 10:28"), "Dec 4, 2001 · 10:28");
        assert_eq!(fmt_stamp("not a date"), "not a date");
    }

    #[test]
    fn language_codes() {
        assert_eq!(Lang::from_code("es-ES"), Some(Lang::Es));
        assert_eq!(Lang::from_code("en_US"), Some(Lang::En));
        assert_eq!(Lang::from_code("fr"), None);
    }
}
