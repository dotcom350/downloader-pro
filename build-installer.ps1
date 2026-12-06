# Builds Downloader Pro and its installer in release mode and puts both in .\dist
#
#   powershell -ExecutionPolicy Bypass -File .\build-installer.ps1
#
# The installer embeds target\release\downloader-pro.exe, so the app is built
# first. The result is NOT digitally signed: sign dist\*.exe with your own
# certificate (signtool) before distributing if you need to avoid the
# SmartScreen warning.

$ErrorActionPreference = 'Stop'
Set-Location -Path $PSScriptRoot

# Keep this computer's folders out of the executables: without this, panic
# locations and debug info carry absolute paths (project folder, user profile,
# Cargo's download cache). Later --remap-path-prefix entries win, so the most
# specific come last. /PDBALTPATH stores only the .pdb file name.
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
# CARGO_ENCODED_RUSTFLAGS (0x1F-separated) keeps paths with spaces intact.
Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue
$env:CARGO_ENCODED_RUSTFLAGS = @(
    "--remap-path-prefix=$env:USERPROFILE=~",
    "--remap-path-prefix=$cargoHome=cargo",
    "--remap-path-prefix=$PSScriptRoot=downloader-pro",
    '-C', 'link-arg=/PDBALTPATH:%_PDB%'
) -join [char]0x1f

function Invoke-Step([string]$Title, [scriptblock]$Command) {
    Write-Host "==> $Title" -ForegroundColor Cyan
    & $Command
    if ($LASTEXITCODE -ne 0) { throw "$Title failed (exit code $LASTEXITCODE)" }
}

Invoke-Step 'App (release)' { cargo build --release -p descargador }
Invoke-Step 'Tests' { cargo test --workspace --release }
# Always rebuilt: Cargo can reuse an older app build without changing the file's date,
# and the installer would then keep embedding a stale copy of the app.
Invoke-Step 'Installer (release, embeds the app)' { cargo clean --release -p descargador-setup; cargo build --release -p descargador-setup }

$version = (Get-Item 'target\release\downloader-pro.exe').VersionInfo.ProductVersion
New-Item -ItemType Directory -Force -Path 'dist' | Out-Null
Copy-Item 'target\release\downloader-pro.exe' 'dist\downloader-pro.exe' -Force
Copy-Item 'target\release\downloader-pro-setup.exe' "dist\Downloader-Pro-Setup-$version.exe" -Force

Write-Host ''
Get-ChildItem 'dist' -Filter '*.exe' | ForEach-Object {
    $hash = (Get-FileHash $_.FullName -Algorithm SHA256).Hash
    '{0,-34} {1,8:N1} MB  SHA256 {2}' -f $_.Name, ($_.Length / 1MB), $hash
}

# Checksums for the release (the app's updater checks the installer against these).
$setup = Get-Item "dist\Downloader-Pro-Setup-$version.exe"
$sum = (Get-FileHash $setup.FullName -Algorithm SHA256).Hash.ToLower()
[System.IO.File]::WriteAllText((Join-Path $PSScriptRoot 'dist\SHA256SUMS.txt'), "$sum  $($setup.Name)`n")
Write-Host "dist\SHA256SUMS.txt written"
