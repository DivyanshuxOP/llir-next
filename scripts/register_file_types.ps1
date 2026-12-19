param(
    [string]$LlircPath = (Get-Command llirc -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source)
)

if (-not $LlircPath) {
    $LlircPath = "C:\Users\$env:USERNAME\.local\bin\llirc.exe"
}

$classes = "HKCU:\Software\Classes"

$types = @(
    @{ Ext = ".llir"; ProgId = "LLIR.Source"; Desc = "LLIR Source File" },
    @{ Ext = ".llh";  ProgId = "LLIR.HumanSource"; Desc = "LLIR Human-Readable Source File" }
)

foreach ($t in $types) {
    $extKey = Join-Path $classes $t.Ext
    New-Item -Path $extKey -Force | Out-Null
    Set-ItemProperty -Path $extKey -Name "(Default)" -Value $t.ProgId
    Set-ItemProperty -Path $extKey -Name "PerceivedType" -Value "text"
    Set-ItemProperty -Path $extKey -Name "Content Type" -Value "text/plain"

    $progKey = Join-Path $classes $t.ProgId
    New-Item -Path $progKey -Force | Out-Null
    Set-ItemProperty -Path $progKey -Name "(Default)" -Value $t.Desc

    $runCmdKey = Join-Path $progKey "shell\Run with LLIR\command"
    New-Item -Path $runCmdKey -Force | Out-Null
    Set-ItemProperty -Path $runCmdKey -Name "(Default)" -Value "`"$LlircPath`" run `"%1`""

    $checkCmdKey = Join-Path $progKey "shell\Check with LLIR\command"
    New-Item -Path $checkCmdKey -Force | Out-Null
    Set-ItemProperty -Path $checkCmdKey -Name "(Default)" -Value "`"$LlircPath`" check `"%1`""
}

Write-Output "Registered .llir and .llh under $classes using $LlircPath"
