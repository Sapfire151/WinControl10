<#
.SYNOPSIS
    One-command install and launch for WinControl.
.DESCRIPTION
    From anywhere (no clone, no Rust needed):
        irm https://raw.githubusercontent.com/Sapfire151/WinControl10/master/install.ps1 | iex
    Downloads the latest release binary, copies it to %LOCALAPPDATA%\WinControl,
    registers it to run at Windows startup, and launches it.
    The installed app re-runs this script by itself when a newer release appears.
    Run from a local clone (.\install.ps1) it builds from source with cargo instead.
#>

$ErrorActionPreference = "Stop"
# Kept ASCII-only on purpose: Windows PowerShell 5.1 misreads UTF-8 without a BOM, and iex chokes on a BOM.

# -- Paths ---------------------------------------------------------------------
$InstallDir  = Join-Path $env:LOCALAPPDATA "WinControl"
$ExeName     = "WinControl.exe"
$InstallPath = Join-Path $InstallDir $ExeName
$DownloadUrl = "https://github.com/Sapfire151/WinControl10/releases/latest/download/WinControl.exe"
# Empty when piped through iex, so this is only true when run from a clone.
$FromSource  = $PSScriptRoot -and (Test-Path (Join-Path $PSScriptRoot "Cargo.toml"))

Write-Host ""
Write-Host "  WinControl - Snap Layouts for Windows 10 - Installer" -ForegroundColor Cyan
Write-Host ""

# -- 1. Get binary -------------------------------------------------------------
if (-not (Test-Path $InstallDir)) {
    New-Item -ItemType Directory -Path $InstallDir | Out-Null
}
# Fetch into a temp file first: if the build/download fails, the running copy is left alone.
$NewPath = "$InstallPath.new"

if ($FromSource) {
    Write-Host "[ 1/3 ]  Building release binary from source..." -ForegroundColor Yellow
    Push-Location $PSScriptRoot
    try { cargo build --release } finally { Pop-Location }
    if ($LASTEXITCODE -ne 0) { throw "Build failed. See errors above." }
    Copy-Item -Path (Join-Path $PSScriptRoot "target\release\wincontrol.exe") -Destination $NewPath -Force
} else {
    Write-Host "[ 1/3 ]  Downloading latest release..." -ForegroundColor Yellow
    # Older Windows 10 builds default to TLS 1.0, which GitHub rejects.
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
    $oldProgress = $ProgressPreference
    $ProgressPreference = "SilentlyContinue"   # the progress bar makes iwr very slow on PS 5.1
    try {
        Invoke-WebRequest -Uri $DownloadUrl -OutFile $NewPath -UseBasicParsing
    } catch {
        throw "Download failed from $DownloadUrl - is there a published GitHub release with WinControl.exe? ($_)"
    } finally {
        $ProgressPreference = $oldProgress
    }
}
# An already-running copy locks the exe; stop it so reinstall/update works.
Get-Process -Name "wincontrol" -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 300
Move-Item -Path $NewPath -Destination $InstallPath -Force
Write-Host "  OK  Installed -> $InstallPath" -ForegroundColor Green
Write-Host ""

# -- 2. Register startup -------------------------------------------------------
Write-Host "[ 2/3 ]  Registering startup entry..." -ForegroundColor Yellow
& $InstallPath --install
Write-Host ""

# -- 3. Launch -----------------------------------------------------------------
Write-Host "[ 3/3 ]  Launching WinControl..." -ForegroundColor Yellow
Start-Process -FilePath $InstallPath
Write-Host "  OK  WinControl is running in the system tray." -ForegroundColor Green
Write-Host ""
Write-Host "  To uninstall, run:" -ForegroundColor DarkGray
Write-Host "  powershell -c `"irm https://raw.githubusercontent.com/Sapfire151/WinControl10/master/uninstall.ps1 | iex`"" -ForegroundColor DarkGray
Write-Host ""
