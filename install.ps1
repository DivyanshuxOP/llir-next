[CmdletBinding()]
param([switch]$Uninstall)
$ErrorActionPreference = "Stop"

$RootDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$InstallDir = if ($env:LLIR_INSTALL_DIR) { $env:LLIR_INSTALL_DIR } else { Join-Path $env:USERPROFILE ".local\bin" }
$InstallDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($InstallDir)
$Target = Join-Path $InstallDir "llirc.exe"

$Prebuilt = Join-Path $RootDir "llirc.exe"
$CargoManifest = Join-Path $RootDir "Cargo.toml"
if ((Test-Path -LiteralPath $Prebuilt -PathType Leaf) -and -not (Test-Path -LiteralPath $CargoManifest)) {
    $SourceBinary = $Prebuilt
} else {
    $SourceBinary = Join-Path $RootDir "target\release\llirc.exe"
    if (-not $Uninstall) {
        Push-Location -LiteralPath $RootDir
        try {
            cargo build --locked --release --bin llirc --target-dir target
            if ($LASTEXITCODE -ne 0) { throw "Compiler build failed" }
        } finally {
            Pop-Location
        }
    }
}

if ($Uninstall) {
    if (-not (Test-Path -LiteralPath $Target)) { return }
    function Get-LlirInstallDigest([string]$Path) {
        $Hasher = [Security.Cryptography.SHA256]::Create()
        try {
            $Stream = [IO.File]::OpenRead($Path)
            try { return [Convert]::ToBase64String($Hasher.ComputeHash($Stream)) }
            finally { $Stream.Dispose() }
        } finally { $Hasher.Dispose() }
    }
    $Installed = Get-Item -LiteralPath $Target
    if ($Installed.PSIsContainer -or ($Installed.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        (Get-LlirInstallDigest $Target) -cne (Get-LlirInstallDigest $SourceBinary)) {
        throw "Refusing removal. Use the matching build or archive."
    }
    Remove-Item -LiteralPath $Target
    return
}

[IO.Directory]::CreateDirectory($InstallDir) | Out-Null
$Stage = Join-Path $InstallDir (".llirc-" + [guid]::NewGuid() + ".exe")
[IO.File]::Copy($SourceBinary, $Stage)
try {
    & $Stage --version
    if ($LASTEXITCODE -ne 0) { throw "Candidate compiler failed validation" }
    if ([IO.File]::Exists($Target)) {
        if ([IO.File]::GetAttributes($Target) -band [IO.FileAttributes]::ReparsePoint) {
            throw "Refusing to replace a reparse point."
        }
        # Ordinary $null binds as an empty backup path in PowerShell.
        [IO.File]::Replace($Stage, $Target, [System.Management.Automation.Language.NullString]::Value)
    } else {
        [IO.File]::Move($Stage, $Target)
    }
} finally {
    if ([IO.File]::Exists($Stage)) { [IO.File]::Delete($Stage) }
}
Write-Host "Installed llirc.exe -> $Target"
