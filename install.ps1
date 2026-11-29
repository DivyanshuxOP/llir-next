$ErrorActionPreference = "Stop"

$RootDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$InstallDir = if ($env:LLIR_INSTALL_DIR) { $env:LLIR_INSTALL_DIR } else { Join-Path $env:USERPROFILE ".local\bin" }
New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null

$Prebuilt = Join-Path $RootDir "llirc.exe"
$CargoManifest = Join-Path $RootDir "Cargo.toml"
if ((Test-Path $Prebuilt) -and -not (Test-Path $CargoManifest)) {
    Copy-Item -Force $Prebuilt (Join-Path $InstallDir "llirc.exe")
} else {
    Set-Location $RootDir
    cargo build --release --bin llirc
    Copy-Item -Force (Join-Path $RootDir "target\release\llirc.exe") (Join-Path $InstallDir "llirc.exe")
}

Write-Host "Installed llirc.exe -> $InstallDir\llirc.exe"
& (Join-Path $InstallDir "llirc.exe") --version
