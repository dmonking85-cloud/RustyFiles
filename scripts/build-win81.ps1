$ErrorActionPreference = "Stop"

Write-Host "Building RustyFiles for Windows 8.1 (x86_64-pc-windows-msvc)..." -ForegroundColor Cyan

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    throw "Rust/Cargo not found. Install rustup from https://rustup.rs/ first."
}

if (-not (Get-Command 7z -ErrorAction SilentlyContinue)) {
    $sevenZip = "C:\Program Files\7-Zip"
    if (Test-Path $sevenZip) {
        $env:Path += ";$sevenZip"
    } else {
        Write-Warning "7z.exe not found in PATH. thunk-rs needs 7z and curl to download YY-Thunks & VC-LTL5."
    }
}

cargo test --target x86_64-pc-windows-msvc
cargo build --release --target x86_64-pc-windows-msvc

$outExe = Join-Path $PSScriptRoot "..\target\x86_64-pc-windows-msvc\release\rustyfiles-win81.exe"
if (Test-Path $outExe) {
    Write-Host "Build succeeded: $outExe" -ForegroundColor Green
}
