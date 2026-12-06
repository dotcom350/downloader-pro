// Shared by the app's and the installer's build scripts (included with
// `include!`): writes a Windows resource script with the icon, the manifest
// and the version information, and compiles it into the executable.

#[allow(dead_code)]
fn embed_windows_resources(icon: &std::path::Path, manifest: &std::path::Path, description: &str, original_name: &str) {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    println!("cargo:rerun-if-changed={}", icon.display());
    println!("cargo:rerun-if-changed={}", manifest.display());
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    let mut parts: Vec<u16> = version.split(['.', '-']).filter_map(|p| p.parse().ok()).collect();
    parts.resize(4, 0);
    let comma = parts.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(",");
    // Absolute path without the \\?\ prefix, with backslashes doubled for the .rc file.
    let path = |p: &std::path::Path| {
        let s = p.canonicalize().unwrap().display().to_string();
        let s = s.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(s);
        s.replace('\\', r"\\")
    };
    let rc = format!(
        r#"#pragma code_page(65001)
1 ICON "{icon}"
1 24 "{manifest}"
1 VERSIONINFO
FILEVERSION {comma}
PRODUCTVERSION {comma}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "FileDescription", "{description}"
      VALUE "FileVersion", "{version}"
      VALUE "ProductName", "Downloader Pro"
      VALUE "ProductVersion", "{version}"
      VALUE "OriginalFilename", "{original_name}"
      VALUE "InternalName", "{original_name}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#,
        icon = path(icon),
        manifest = path(manifest),
    );
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("resources.rc");
    std::fs::write(&out, rc).unwrap();
    embed_resource::compile(&out, embed_resource::NONE).manifest_required().unwrap();
}
