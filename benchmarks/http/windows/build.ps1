$ErrorActionPreference = 'Stop'

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..\..\..')).Path
$fixtureDir = Join-Path $PSScriptRoot 'fixtures'
$buildDir = Join-Path $repoRoot 'target\benchmarks\windows'
$null = New-Item -ItemType Directory -Path $buildDir -Force

Push-Location $repoRoot
try {
    cargo build --release --locked -p llirc
    if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }

    $llirc = Join-Path $repoRoot 'target\release\llirc.exe'
    & $llirc (Join-Path $fixtureDir 'server.llir') '-o' (Join-Path $buildDir 'llir.exe')
    if ($LASTEXITCODE -ne 0) { throw 'LLIR fixture compilation failed' }

    rustc --edition=2021 -O (Join-Path $fixtureDir 'server.rs') '-o' (Join-Path $buildDir 'rust.exe')
    if ($LASTEXITCODE -ne 0) { throw 'Rust fixture compilation failed' }

    $go = Get-Command go -ErrorAction SilentlyContinue
    if ($go) {
        go build -o (Join-Path $buildDir 'go.exe') (Join-Path $fixtureDir 'server.go')
        if ($LASTEXITCODE -ne 0) { throw 'Go fixture compilation failed' }
        go build -o (Join-Path $buildDir 'loadgen.exe') (Join-Path $fixtureDir 'loadgen.go')
        if ($LASTEXITCODE -ne 0) { throw 'Go open-loop load generator compilation failed' }
    } else {
        $wsl = Get-Command wsl.exe -ErrorAction SilentlyContinue
        if (-not $wsl) { throw 'Go is not on PATH and wsl.exe is unavailable' }
        $fixtureUnix = (& wsl.exe wslpath -u (Join-Path $fixtureDir 'server.go')).Trim()
        if ($LASTEXITCODE -ne 0) { throw 'Could not convert Go fixture path through wslpath' }
        $outputUnix = (& wsl.exe wslpath -u (Join-Path $buildDir 'go.exe')).Trim()
        if ($LASTEXITCODE -ne 0) { throw 'Could not convert Go output path through wslpath' }
        $loadGenSourceUnix = (& wsl.exe wslpath -u (Join-Path $fixtureDir 'loadgen.go')).Trim()
        if ($LASTEXITCODE -ne 0) { throw 'Could not convert Go load generator path through wslpath' }
        $loadGenOutputUnix = (& wsl.exe wslpath -u (Join-Path $buildDir 'loadgen.exe')).Trim()
        if ($LASTEXITCODE -ne 0) { throw 'Could not convert Go load generator output path through wslpath' }
        $quotedFixture = "'" + $fixtureUnix.Replace("'", "'\''") + "'"
        $quotedOutput = "'" + $outputUnix.Replace("'", "'\''") + "'"
        $quotedLoadGenSource = "'" + $loadGenSourceUnix.Replace("'", "'\''") + "'"
        $quotedLoadGenOutput = "'" + $loadGenOutputUnix.Replace("'", "'\''") + "'"
        $bashCommand = "GOOS=windows GOARCH=amd64 go build -o $quotedOutput $quotedFixture && GOOS=windows GOARCH=amd64 go build -o $quotedLoadGenOutput $quotedLoadGenSource"
        & wsl.exe -e bash -lc $bashCommand
        if ($LASTEXITCODE -ne 0) { throw 'Go fixture or open-loop load generator cross-build failed in WSL' }
    }

    Write-Host "Bench binaries written to $buildDir"
    & $llirc '--version'
    rustc --version
    if ($go) { go version } else { wsl.exe -e bash -lc 'go version' }
    node --version
    python --version
} finally {
    Pop-Location
}
