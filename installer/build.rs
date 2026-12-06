// Embeds the application (the release build of downloader-pro.exe) as the
// installer's payload, plus the icon, manifest and version information.
//
// Build the app first:  cargo build --release -p descargador
// then the installer:   cargo build --release -p descargador-setup
// (build-installer.ps1 does both). DESCARGADOR_PAYLOAD can point elsewhere.
include!("../resources/winres.rs");

fn main() {
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let payload = std::env::var("DESCARGADOR_PAYLOAD")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::path::PathBuf::from("../target/release/downloader-pro.exe"));
    println!("cargo:rerun-if-env-changed=DESCARGADOR_PAYLOAD");
    println!("cargo:rerun-if-changed={}", payload.display());
    let bytes = std::fs::read(&payload).unwrap_or_else(|_| {
        println!(
            "cargo:warning=No payload at {}: this installer can't install anything. Build the app in release mode first.",
            payload.display()
        );
        Vec::new()
    });
    std::fs::write(out.join("payload.bin"), bytes).unwrap();

    embed_windows_resources(
        std::path::Path::new("../assets/brand/app.ico"),
        std::path::Path::new("../resources/setup.manifest"),
        "Downloader Pro Setup",
        "downloader-pro-setup.exe",
    );
}
