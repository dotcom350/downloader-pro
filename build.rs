// Puts the icon, the manifest (per-monitor DPI, no elevation) and the
// version information into downloader-pro.exe.
include!("resources/winres.rs");

fn main() {
    embed_windows_resources(
        std::path::Path::new("assets/brand/app.ico"),
        std::path::Path::new("resources/app.manifest"),
        "Downloader Pro",
        "downloader-pro.exe",
    );
}
